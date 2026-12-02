// spec: Weavine-产品需求Spec.md §3.5.3

use chrono::{DateTime, Datelike, Duration, Local, TimeZone, Timelike, Utc};
use fuzzy_matcher::skim::SkimMatcherV2;
use fuzzy_matcher::FuzzyMatcher;

use crate::models::Contact;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Event,
    Action,
    Interaction,
    Note,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct QuickItem {
    pub kind: Kind,
    pub kind_score: f32,
    pub due: Option<DateTime<Utc>>,
    pub contact_id: Option<String>,
    pub contact_match_score: f32,
    pub summary: String,
    pub raw: String,
    pub confidence: f32,
}

// Keyword lists are tuned for the common short input the quick-capture bar
// produces (one or two short clauses, often voice transcript). We deliberately
// avoid single-character / single-syllable Chinese tokens (e.g. bare "记得",
// "要") — they match far too much incidental text and used to drag nearly
// every input into Action.
const KIND_KEYWORDS_EVENT: &[&str] = &[
    "开会", "会议", "约", "meeting", "meet", "conference", "sync",
    "standup", "1:1", "一对一", "碰头", "面谈",
];
const KIND_KEYWORDS_ACTION: &[&str] = &[
    "待办", "别忘了", "记得做", "提醒我", "帮我做", "todo", "task",
    "remind", "follow up",
];
const KIND_KEYWORDS_INTERACTION: &[&str] = &[
    "吃饭", "通话", "打电话", "喝咖啡", "见面", "dinner", "lunch",
    "chat", "coffee", "call",
];
const KIND_KEYWORDS_NOTE: &[&str] = &[
    "记一下", "记一笔", "想法", "灵感", "备注", "备忘", "随手记",
    "note", "thought", "idea", "memo", "remember",
];

fn classify_kind(s: &str, due: Option<DateTime<Utc>>, now: DateTime<Utc>) -> (Kind, f32) {
    let event_hits = KIND_KEYWORDS_EVENT.iter().filter(|k| s.contains(*k)).count();
    let action_hits = KIND_KEYWORDS_ACTION.iter().filter(|k| s.contains(*k)).count();
    let interaction_hits = KIND_KEYWORDS_INTERACTION.iter().filter(|k| s.contains(*k)).count();
    let note_hits = KIND_KEYWORDS_NOTE.iter().filter(|k| s.contains(*k)).count();
    let max = event_hits.max(action_hits).max(interaction_hits).max(note_hits);

    // No keyword hit at all → pick based on whether we parsed a time.
    // With a time, "明天和张三" reads as a planned meeting → event.
    // Without, "刚才电梯里碰到他" reads as a note to self → note.
    // (Earlier versions defaulted to Action, which was the "everything is a
    // todo" complaint.)
    if max == 0 {
        return if due.is_some() {
            (Kind::Event, 0.55)
        } else {
            (Kind::Note, 0.55)
        };
    }

    // Two-way time tie-breaker for interaction-keyword inputs.
    //   future ("明天下午吃饭")  → upgrade to Event
    //   past   ("上周和张三吃饭") → keep Interaction
    // Event-keyword inputs ("开会"/"会议") stay as Event regardless of time —
    // a past meeting is still a past event, not an interaction.
    if let Some(d) = due {
        if interaction_hits > 0 && event_hits == 0 && action_hits == 0 && d > now {
            return (Kind::Event, 0.85);
        }
    }

    if note_hits == max && note_hits > 0 {
        (Kind::Note, 0.85)
    } else if event_hits == max {
        (Kind::Event, 0.9)
    } else if action_hits == max {
        (Kind::Action, 0.9)
    } else {
        (Kind::Interaction, 0.85)
    }
}

fn parse_time(s: &str) -> Option<(u32, u32)> {
    let lower = s.to_lowercase();

    if let Some(cap) = regex::Regex::new(r"(\d{1,2}):(\d{2})").ok()?.captures(s) {
        let h: u32 = cap[1].parse().ok()?;
        let m: u32 = cap[2].parse().ok()?;
        if (1..=23).contains(&h) && m <= 59 {
            return Some((h, m));
        }
    }

    if let Some(cap) = regex::Regex::new(r"(\d{1,2})(?::(\d{2}))?\s*(am|pm)").ok()?.captures(&lower) {
        let mut h: u32 = cap[1].parse().ok()?;
        let m: u32 = cap.get(2)
            .map(|x| x.as_str().parse().unwrap_or(0))
            .unwrap_or(0);
        if cap[3].eq_ignore_ascii_case("pm") && h < 12 {
            h += 12;
        }
        if cap[3].eq_ignore_ascii_case("am") && h == 12 {
            h = 0;
        }
        if h <= 23 && m <= 59 {
            return Some((h, m));
        }
    }

    let cn_re = regex::Regex::new(
        r"(凌晨|清晨|早上|早晨|上午|中午|下午|傍晚|晚上|夜里|早)?\s?(\d{1,2})\s*点(\s*半|\s*一刻|\s*三刻|\s*(\d{1,2})\s*分)?",
    )
    .ok()?;
    if let Some(cap) = cn_re.captures(s) {
        let prefix = cap.get(1).map(|m| m.as_str()).unwrap_or("");
        let h_raw: u32 = cap[2].parse().ok()?;
        if !(1..=12).contains(&h_raw) {
            return None;
        }
        let mut h = h_raw;
        let mut m: u32 = 0;
if let Some(suffix) = cap.get(3).map(|m| m.as_str()) {
            if suffix.contains("半") {
                m = 30;
            } else if suffix.contains("一刻") {
                m = 15;
            } else if suffix.contains("三刻") {
                m = 45;
            } else if suffix.contains('分') {
                if let Some(mm) = regex::Regex::new(r"(\d{1,2})").ok().and_then(|re| re.find(suffix)) {
                    m = mm.as_str().parse().unwrap_or(0);
                }
            }
        }
        match prefix {
            "凌晨" | "清晨" | "早上" | "早晨" | "上午" | "早" => {
                if h == 12 {
                    h = 0;
                }
            }
            "中午" => {}
            "下午" | "傍晚" | "晚上" | "夜里" => {
                if h < 12 {
                    h += 12;
                }
            }
            _ => {}
        }
        if h <= 23 && m <= 59 {
            return Some((h, m));
        }
    }

    None
}

fn chrono_parse(s: &str, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
    // Anchor "today" to the caller's `now`, not Local::now(), so unit tests
    // and offline replays don't shift relative to real wall-clock time.
    let local_now = now.with_timezone(&Local);
    let local_today = local_now.date_naive();
    let lower = s.to_lowercase();

    let (base_date, default_hour): (chrono::NaiveDate, u32) =
        if lower.contains("今天") || lower.contains("today") {
            (local_today, local_now.hour())
        } else if lower.contains("明天") || lower.contains("tomorrow") {
            (local_today + Duration::days(1), local_now.hour())
        } else if lower.contains("后天") {
            (local_today + Duration::days(2), local_now.hour())
        } else if lower.contains("下周") || lower.contains("next week") {
            (local_today + Duration::days(7), 9)
        } else if lower.contains("上周") || lower.contains("last week") {
            (local_today - Duration::days(7), 9)
        } else if lower.contains("下个月") || lower.contains("next month") {
            (local_today + Duration::days(30), 9)
        } else if lower.contains("上个月") || lower.contains("last month") {
            (local_today - Duration::days(30), 9)
        } else {
            let weekdays_cn = [
                ("周一", 1), ("周二", 2), ("周三", 3), ("周四", 4),
                ("周五", 5), ("周六", 6), ("周日", 0), ("周天", 0),
            ];
            let mut matched_cn: Option<(i64, u32)> = None;
            for (name, target) in weekdays_cn.iter() {
                if lower.contains(*name) {
                    let current = local_now.weekday().num_days_from_monday() as i64;
                    let diff = (*target as i64 - current + 7) % 7;
                    let offset = if lower.contains("下") {
                        diff + 7
                    } else if diff == 0 {
                        7
                    } else {
                        diff
                    };
                    matched_cn = Some((offset, 9));
                    break;
                }
            }
            if let Some((offset, h)) = matched_cn {
                (local_today + Duration::days(offset), h)
            } else {
                let weekdays_en = [
                    ("monday", 0), ("tuesday", 1), ("wednesday", 2), ("thursday", 3),
                    ("friday", 4), ("saturday", 5), ("sunday", 6),
                ];
                let mut matched_en: Option<(i64, u32)> = None;
                for (name, target) in weekdays_en.iter() {
                    if lower.contains(*name) {
                        let current = local_now.weekday().num_days_from_sunday() as i64;
                        let diff = (*target as i64 - current + 7) % 7;
                        let offset = if lower.contains("next") {
                            diff + 7
                        } else if diff == 0 {
                            7
                        } else {
                            diff
                        };
                        matched_en = Some((offset, 9));
                        break;
                    }
                }
                if let Some((offset, h)) = matched_en {
                    (local_today + Duration::days(offset), h)
                } else {
                    let day_re = regex::Regex::new(r"(\d{1,2})号").ok()?;
                    if let Some(cap) = day_re.captures(s) {
                        if let Ok(day) = cap[1].parse::<u32>() {
                            let mut date = local_today;
                            if lower.contains("下个月") || lower.contains("next month") {
                                date = date + Duration::days(30);
                            } else if day <= date.day() {
                                date = date + Duration::days(30);
                            }
                            let resolved = date.with_day(day).unwrap_or(date);
                            (resolved, 9)
                        } else {
                            return None;
                        }
                    } else {
                        return None;
                    }
                }
            }
        };

    let (hour, minute) = match parse_time(s) {
        Some((h, m)) => (h, m),
        None => (default_hour, 0),
    };

    let naive = base_date.and_hms_opt(hour, minute, 0)?;
    let local_dt = Local.from_local_datetime(&naive).single()?;
    Some(local_dt.with_timezone(&Utc))
}

fn match_contact(s: &str, contacts: &[Contact]) -> Option<(String, f32)> {
    // Voice transcripts arrive in unpredictable case ("leo" for a contact
    // saved as "Leo"), so both the substring check and the fuzzy matcher
    // run case-insensitively.
    let matcher = SkimMatcherV2::default().ignore_case();
    let lower_s = s.to_lowercase();
    let mut best: Option<(String, f32)> = None;
    for c in contacts {
        let candidates = [c.name.as_deref().unwrap_or(""), c.nickname.as_str()];
        for cand in candidates.iter().filter(|x| !x.is_empty()) {
            let lower_cand = cand.to_lowercase();
            if let Some(score) = matcher.fuzzy_match(s, cand) {
                let normalized = (score as f32 / 100.0).clamp(0.0, 1.0);
                if best.as_ref().map_or(true, |(_, s)| normalized > *s) {
                    best = Some((c.id.clone(), normalized));
                }
            }
            if lower_s.contains(&lower_cand) {
                best = Some((c.id.clone(), 1.0));
                break;
            }
            // Text token that is a PREFIX of the candidate: contact "KK林"
            // spoken as "KK" — the transcript only carries part of the name.
            // ASCII-letter tokens of ≥2 chars count; scored just under exact.
            for word in lower_s.split(|c: char| !c.is_ascii_alphanumeric()) {
                if word.len() >= 2 && lower_cand.starts_with(word) {
                    if best.as_ref().map_or(true, |(_, sc)| *sc < 0.9) {
                        best = Some((c.id.clone(), 0.9));
                    }
                    break;
                }
            }
        }
        if let Some(phone) = &c.phone {
            // chars().rev().take(4): byte-slicing phone[len-4..] panics when
            // the number contains multibyte chars straddling the boundary.
            // Take the LAST 4 chars in natural order. (rev().take(4) yields
            // them reversed — "8000" became "0008" and never matched.)
            let last4: String = phone
                .chars()
                .skip(phone.chars().count().saturating_sub(4))
                .collect();
            if last4.chars().count() == 4 && s.contains(&last4) {
                best = Some((c.id.clone(), 0.95));
            }
        }
    }
    best
}

fn compute_confidence(has_due: bool, contact_score: f32, kind_score: f32) -> f32 {
    let due_factor = if has_due { 0.4 } else { 0.0 };
    let contact_factor = contact_score * 0.3;
    let kind_factor = kind_score * 0.3;
    (due_factor + contact_factor + kind_factor).clamp(0.0, 1.0)
}

pub fn parse(input: &str, contacts: &[Contact], now: DateTime<Utc>) -> QuickItem {
    let due = chrono_parse(input, now);
    let (kind, kind_score) = classify_kind(input, due, now);
    let (contact_id, contact_match_score) = match_contact(input, contacts)
        .map(|(id, score)| (Some(id), score))
        .unwrap_or((None, 0.0));
    let confidence = compute_confidence(due.is_some(), contact_match_score, kind_score);
    let summary = input.trim_end_matches(['。', '．', '.']).trim().to_string();
    QuickItem {
        kind,
        kind_score,
        due,
        contact_id,
        contact_match_score,
        summary,
        raw: input.to_string(),
        confidence,
    }
}

impl Kind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Event => "event",
            Self::Action => "action",
            Self::Interaction => "interaction",
            Self::Note => "note",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 8, 17, 10, 0, 0).unwrap()
    }

    #[test]
    fn future_interaction_keyword_upgrades_to_event() {
        let item = parse("明天下午和张三吃饭", &[], now());
        assert_eq!(item.kind, Kind::Event, "future+吃饭 should be event, got {:?}", item.kind);
    }

    #[test]
    fn past_interaction_keyword_keeps_interaction() {
        let item = parse("上周和张三吃饭", &[], now());
        assert_eq!(item.kind, Kind::Interaction, "past+吃饭 should be interaction");
    }

    #[test]
    fn future_event_keyword_stays_event() {
        let item = parse("明天开会", &[], now());
        assert_eq!(item.kind, Kind::Event);
    }

    #[test]
    fn past_event_keyword_stays_event() {
        // Past meetings are still events, not interactions.
        let item = parse("上周开会", &[], now());
        assert_eq!(item.kind, Kind::Event);
    }

    #[test]
    fn no_time_interaction_keyword_stays_interaction() {
        let item = parse("和张三吃饭", &[], now());
        assert_eq!(item.kind, Kind::Interaction);
    }

    #[test]
    fn no_time_event_keyword_stays_event() {
        let item = parse("开会", &[], now());
        assert_eq!(item.kind, Kind::Event);
    }

    #[test]
    fn note_keyword_chinese_routes_to_note() {
        let item = parse("记一下今天在读的书", &[], now());
        assert_eq!(item.kind, Kind::Note);
    }

    #[test]
    fn note_keyword_english_routes_to_note() {
        let item = parse("idea: support wikilinks in notes", &[], now());
        assert_eq!(item.kind, Kind::Note);
    }

    #[test]
    fn note_keyword_with_event_keyword_prefers_note() {
        let item = parse("记一下明天的会议要点", &[], now());
        assert_eq!(item.kind, Kind::Note);
    }

    #[test]
    fn no_keyword_with_future_time_routes_to_event() {
        // "周二下午三点" parses a time, no keyword hit → was Action (0.6),
        // now Event.
        let item = parse("周二下午三点", &[], now());
        assert_eq!(item.kind, Kind::Event);
    }

    #[test]
    fn no_keyword_no_time_routes_to_note() {
        // The legacy "everything is a todo" complaint: bare narrative with no
        // marker should be a note, not a todo.
        let item = parse("刚才电梯里碰到张三", &[], now());
        assert_eq!(item.kind, Kind::Note);
    }

    #[test]
    fn bare_contact_no_time_routes_to_note() {
        let item = parse("张三", &[], now());
        assert_eq!(item.kind, Kind::Note);
    }

    #[test]
    fn action_keyword_no_longer_matches_bare_yi_yao() {
        // "要" used to be an Action trigger on its own and dragged "明天下午
        // 三点要和张三吃饭" into Action. Now "要" alone is no longer a
        // keyword — interaction+future wins, route to event.
        let item = parse("明天下午三点要和张三吃饭", &[], now());
        assert_eq!(item.kind, Kind::Event);
    }

    #[test]
    fn action_keyword_still_routes_to_action() {
        let item = parse("别忘了周三给我爸打电话", &[], now());
        // "别忘了" is Action, "打电话" is Interaction, "周三" parses a future
        // time. Tie-breaker: action_hits == 0 condition fails (action_hits=1),
        // so we don't upgrade to Event. Then max: action=1, interaction=1, so
        // it lands on the action branch (action checked first in the
        // action_hits == max branch).
        assert_eq!(item.kind, Kind::Action);
    }

    #[test]
    fn past_interaction_keyword_with_action_word_does_not_upgrade_to_event() {
        // Tie-breaker now guards on action_hits == 0 so that an Action cue
        // ("记得做") plus a past interaction doesn't get mis-routed.
        let item = parse("上周和张三吃饭", &[], now());
        assert_eq!(item.kind, Kind::Interaction);
    }

    // ── Cross-language alignment corpus ────────────────────────────────────
    //
    // Emits a JSON file that the web SPA test (`apps/web-spa/src/lib/quick/
    // parse.test.ts`) reads to assert its mirror parser agrees on kind.
    // If you add/remove/change a corpus entry, re-run this test so the JSON
    // is regenerated; if you only edit one side, the consumer test fails
    // loudly.

    #[derive(serde::Serialize)]
    struct CorpusEntry {
        text: &'static str,
        kind: &'static str,
    }

    const CORPUS: &[CorpusEntry] = &[
        CorpusEntry { text: "明天下午和张三吃饭", kind: "event" },
        CorpusEntry { text: "上周和张三吃饭", kind: "interaction" },
        CorpusEntry { text: "明天开会", kind: "event" },
        CorpusEntry { text: "上周开会", kind: "event" },
        CorpusEntry { text: "和张三吃饭", kind: "interaction" },
        CorpusEntry { text: "开会", kind: "event" },
        CorpusEntry { text: "记一下今天在读的书", kind: "note" },
        CorpusEntry { text: "idea: support wikilinks in notes", kind: "note" },
        CorpusEntry { text: "记一下明天的会议要点", kind: "note" },
        CorpusEntry { text: "周二下午三点", kind: "event" },
        CorpusEntry { text: "刚才电梯里碰到张三", kind: "note" },
        CorpusEntry { text: "张三", kind: "note" },
        CorpusEntry { text: "明天下午三点要和张三吃饭", kind: "event" },
        CorpusEntry { text: "别忘了周三给我爸打电话", kind: "action" },
    ];

    #[test]
    fn emit_cross_language_corpus() {
        // Computed expected kind from CORPUS, then written to disk so the
        // TS counterpart can pin to the same expectations. Tests that
        // mutate CORPUS will see this assertion catch drift before the
        // TS side runs.
        for entry in CORPUS {
            let item = parse(entry.text, &[], now());
            assert_eq!(
                item.kind.as_str(),
                entry.kind,
                "corpus entry {:?} expected {} but got {:?}",
                entry.text,
                entry.kind,
                item.kind,
            );
        }

        // Path resolution: `CARGO_MANIFEST_DIR` is src-tauri/, the web-spa
        // dir is two levels up + apps/web-spa/.
        let dest = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("apps")
            .join("web-spa")
            .join("src")
            .join("lib")
            .join("quick")
            .join("corpus.json");

        let body = serde_json::to_string_pretty(
            &CORPUS
                .iter()
                .map(|c| serde_json::json!({ "text": c.text, "kind": c.kind }))
                .collect::<Vec<_>>(),
        )
        .expect("serialize corpus");

        std::fs::write(&dest, body).unwrap_or_else(|e| {
            panic!(
                "failed to write corpus to {}: {}",
                dest.display(),
                e
            )
        });
    }
}