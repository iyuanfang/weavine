use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

pub const SUPPORTED_ENTITY_TYPES: &[&str] = &["contact", "project", "event", "action", "note", "interaction", "tag"];

#[derive(Debug, Serialize)]
pub struct EntityGraphNode {
    pub id: String,
    pub entity_type: &'static str,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<String>,
    #[serde(default)]
    pub is_center: bool,
}

#[derive(Debug, Serialize)]
pub struct EntityGraphEdge {
    pub from_type: String,
    pub from_id: String,
    pub to_type: String,
    pub to_id: String,
    pub relation: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct EntityGraphResponse {
    pub center_type: String,
    pub center_id: String,
    pub depth: i32,
    pub nodes: Vec<EntityGraphNode>,
    pub edges: Vec<EntityGraphEdge>,
}

fn label_or(s: Option<String>, fallback: &str) -> String {
    s.and_then(|v| {
        let t = v.trim().to_string();
        if t.is_empty() { None } else { Some(t) }
    })
    .unwrap_or_else(|| fallback.to_string())
}

fn push_neighbor(
    response: &mut EntityGraphResponse,
    entity_type: &'static str,
    id: String,
    label: String,
    subtitle: Option<String>,
    from_type: &str,
    from_id: &str,
    relation: &str,
) {
    response.nodes.push(EntityGraphNode {
        id: id.clone(),
        entity_type,
        label,
        subtitle,
        is_center: false,
    });
    response.edges.push(EntityGraphEdge {
        from_type: from_type.into(),
        from_id: from_id.into(),
        to_type: entity_type.into(),
        to_id: id,
        relation: relation.into(),
        label: None,
    });
}

fn load_center_node(
    conn: &Connection,
    user_id: &str,
    entity_type: &str,
    entity_id: &str,
) -> rusqlite::Result<Option<EntityGraphNode>> {
    let row: Option<(String, Option<String>)> = match entity_type {
        "contact" => conn.query_row(
            "SELECT id, nickname FROM \"Contact\" WHERE id = ?1 AND user_id = ?2 AND archived_at IS NULL AND deleted_at IS NULL",
            params![entity_id, user_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        ).optional()?,
        "project" => conn.query_row(
            "SELECT id, title FROM \"Project\" WHERE id = ?1 AND user_id = ?2 AND archived_at IS NULL AND deleted_at IS NULL",
            params![entity_id, user_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        ).optional()?,
        "event" => conn.query_row(
            "SELECT id, title FROM \"Event\" WHERE id = ?1 AND user_id = ?2 AND archived_at IS NULL AND deleted_at IS NULL",
            params![entity_id, user_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        ).optional()?,
        "action" => conn.query_row(
            "SELECT id, title FROM \"Action\" WHERE id = ?1 AND user_id = ?2 AND archived_at IS NULL AND deleted_at IS NULL",
            params![entity_id, user_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        ).optional()?,
        "note" => conn.query_row(
            "SELECT id, title FROM \"Note\" WHERE id = ?1 AND user_id = ?2 AND archived_at IS NULL AND deleted_at IS NULL",
            params![entity_id, user_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        ).optional()?,
        "tag" => conn.query_row(
            "SELECT id, name FROM \"Tag\" WHERE deleted_at IS NULL AND id = ?1 AND user_id = ?2",
            params![entity_id, user_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        ).optional()?,
        "interaction" => conn.query_row(
            "SELECT id, summary FROM \"Interaction\" WHERE deleted_at IS NULL AND id = ?1 AND user_id = ?2",
            params![entity_id, user_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        ).optional()?,
        _ => return Ok(None),
    };

    let et: &'static str = match entity_type {
        "contact" => "contact",
        "project" => "project",
        "event" => "event",
        "action" => "action",
        "note" => "note",
        "tag" => "tag",
        "interaction" => "interaction",
        _ => return Ok(None),
    };

    Ok(row.map(|(id, label)| EntityGraphNode {
        id,
        entity_type: et,
        label: label_or(label, "(untitled)"),
        subtitle: None,
        is_center: true,
    }))
}

fn expand_contact(
    conn: &Connection,
    user_id: &str,
    contact_id: &str,
    response: &mut EntityGraphResponse,
) -> rusqlite::Result<()> {
    let mut stmt = conn.prepare(
        "SELECT p.id, p.title FROM \"ProjectContact\" pc \
         JOIN \"Project\" p ON p.id = pc.project_id \
         WHERE pc.contact_id = ?1 AND pc.user_id = ?2 AND p.archived_at IS NULL AND p.deleted_at IS NULL",
    )?;
    let rows: Vec<(String, String)> = stmt
        .query_map(params![contact_id, user_id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .filter_map(|r| r.ok())
        .collect();
    for (id, title) in rows {
        push_neighbor(response, "project", id, label_or(Some(title), "(untitled)"), None, "contact", contact_id, "project_member");
    }

    let mut stmt = conn.prepare(
        "SELECT id, title FROM \"Event\" WHERE contact_id = ?1 AND user_id = ?2 AND archived_at IS NULL AND deleted_at IS NULL",
    )?;
    let rows: Vec<(String, String)> = stmt
        .query_map(params![contact_id, user_id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .filter_map(|r| r.ok())
        .collect();
    for (id, title) in rows {
        push_neighbor(response, "event", id, label_or(Some(title), "(untitled)"), None, "contact", contact_id, "event_attendee");
    }

    let mut stmt = conn.prepare(
        "SELECT id, title FROM \"Action\" WHERE contact_id = ?1 AND user_id = ?2 AND archived_at IS NULL AND deleted_at IS NULL",
    )?;
    let rows: Vec<(String, String)> = stmt
        .query_map(params![contact_id, user_id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .filter_map(|r| r.ok())
        .collect();
    for (id, title) in rows {
        push_neighbor(response, "action", id, label_or(Some(title), "(untitled)"), None, "contact", contact_id, "action_assignee");
    }

    let mut stmt = conn.prepare(
        "SELECT id, summary FROM \"Interaction\" WHERE deleted_at IS NULL AND contact_id = ?1 AND user_id = ?2",
    )?;
    let rows: Vec<(String, String)> = stmt
        .query_map(params![contact_id, user_id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .filter_map(|r| r.ok())
        .collect();
    for (id, summary) in rows {
        push_neighbor(response, "interaction", id, label_or(Some(summary), "(no summary)"), None, "contact", contact_id, "has_interaction");
    }

    let mut stmt = conn.prepare(
        "SELECT n.id, n.title FROM \"NoteEntity\" ne \
         JOIN \"Note\" n ON n.id = ne.note_id \
         WHERE ne.entity_type = 'contact' AND ne.entity_id = ?1 AND ne.user_id = ?2 AND n.archived_at IS NULL AND n.deleted_at IS NULL",
    )?;
    let rows: Vec<(String, String)> = stmt
        .query_map(params![contact_id, user_id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .filter_map(|r| r.ok())
        .collect();
    for (id, title) in rows {
        push_neighbor(response, "note", id, label_or(Some(title), "(untitled)"), None, "contact", contact_id, "note_mentions");
    }

    /**
     * Tag neighbors intentionally omitted: GraphView UI redesign (2026-07-13)
     * removed the tag filter toggle, and tag nodes lack TYPE_META definitions
     * in the frontend, causing layout errors. Tags are still discoverable via
     * the contact detail page's tag list. See server/handlers/graph.rs for the
     * same exclusion on the server side.
     */
    Ok(())
}
fn expand_project(
    conn: &Connection,
    user_id: &str,
    project_id: &str,
    response: &mut EntityGraphResponse,
) -> rusqlite::Result<()> {
    let mut stmt = conn.prepare(
        "SELECT c.id, c.nickname FROM \"ProjectContact\" pc \
         JOIN \"Contact\" c ON c.id = pc.contact_id \
         WHERE pc.project_id = ?1 AND pc.user_id = ?2 AND c.archived_at IS NULL AND c.deleted_at IS NULL",
    )?;
    let rows: Vec<(String, String)> = stmt
        .query_map(params![project_id, user_id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .filter_map(|r| r.ok())
        .collect();
    for (id, nickname) in rows {
        push_neighbor(response, "contact", id, label_or(Some(nickname), "(unnamed)"), None, "project", project_id, "project_member");
    }

    let mut stmt = conn.prepare(
        "SELECT id, title FROM \"Event\" WHERE project_id = ?1 AND user_id = ?2 AND archived_at IS NULL AND deleted_at IS NULL",
    )?;
    let rows: Vec<(String, String)> = stmt
        .query_map(params![project_id, user_id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .filter_map(|r| r.ok())
        .collect();
    for (id, title) in rows {
        push_neighbor(response, "event", id, label_or(Some(title), "(untitled)"), None, "project", project_id, "event_for_project");
    }

    let mut stmt = conn.prepare(
        "SELECT id, title FROM \"Action\" WHERE project_id = ?1 AND user_id = ?2 AND archived_at IS NULL AND deleted_at IS NULL",
    )?;
    let rows: Vec<(String, String)> = stmt
        .query_map(params![project_id, user_id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .filter_map(|r| r.ok())
        .collect();
    for (id, title) in rows {
        push_neighbor(response, "action", id, label_or(Some(title), "(untitled)"), None, "project", project_id, "action_for_project");
    }

    let mut stmt = conn.prepare(
        "SELECT n.id, n.title FROM \"NoteEntity\" ne \
         JOIN \"Note\" n ON n.id = ne.note_id \
         WHERE ne.entity_type = 'project' AND ne.entity_id = ?1 AND ne.user_id = ?2 AND n.archived_at IS NULL AND n.deleted_at IS NULL",
    )?;
    let rows: Vec<(String, String)> = stmt
        .query_map(params![project_id, user_id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .filter_map(|r| r.ok())
        .collect();
    for (id, title) in rows {
        push_neighbor(response, "note", id, label_or(Some(title), "(untitled)"), None, "project", project_id, "note_mentions");
    }

    Ok(())
}

fn expand_event(
    conn: &Connection,
    user_id: &str,
    event_id: &str,
    response: &mut EntityGraphResponse,
) -> rusqlite::Result<()> {
    let (contact_id, project_id): (Option<String>, Option<String>) = conn.query_row(
        "SELECT contact_id, project_id FROM \"Event\" WHERE id = ?1 AND user_id = ?2",
        params![event_id, user_id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    ).optional()?.unwrap_or((None, None));

    if let Some(cid) = contact_id {
        let nickname: Option<String> = conn.query_row(
            "SELECT nickname FROM \"Contact\" WHERE id = ?1 AND user_id = ?2 AND archived_at IS NULL AND deleted_at IS NULL",
            params![&cid, user_id],
            |r| r.get(0),
        ).optional()?;
        if let Some(label) = nickname {
            push_neighbor(response, "contact", cid, label_or(Some(label), "(unnamed)"), None, "event", event_id, "event_attendee");
        }
    }

    if let Some(pid) = project_id {
        let title: Option<String> = conn.query_row(
            "SELECT title FROM \"Project\" WHERE id = ?1 AND user_id = ?2 AND archived_at IS NULL AND deleted_at IS NULL",
            params![&pid, user_id],
            |r| r.get(0),
        ).optional()?;
        if let Some(label) = title {
            push_neighbor(response, "project", pid, label_or(Some(label), "(untitled)"), None, "event", event_id, "event_for_project");
        }
    }

    let mut stmt = conn.prepare(
        "SELECT a.id, a.title FROM \"Action\" a \
         WHERE a.user_id = ?1 AND a.archived_at IS NULL AND a.deleted_at IS NULL \
           AND a.id IN (SELECT action_id FROM \"Interaction\" WHERE deleted_at IS NULL AND event_id = ?2 AND action_id IS NOT NULL)",
    )?;
    let rows: Vec<(String, String)> = stmt
        .query_map(params![user_id, event_id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .filter_map(|r| r.ok())
        .collect();
    for (id, title) in rows {
        push_neighbor(response, "action", id, label_or(Some(title), "(untitled)"), None, "event", event_id, "action_in_event");
    }

    let mut stmt = conn.prepare(
        "SELECT id, summary FROM \"Interaction\" WHERE deleted_at IS NULL AND event_id = ?1 AND user_id = ?2",
    )?;
    let rows: Vec<(String, String)> = stmt
        .query_map(params![event_id, user_id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .filter_map(|r| r.ok())
        .collect();
    for (id, summary) in rows {
        push_neighbor(response, "interaction", id, label_or(Some(summary), "(no summary)"), None, "event", event_id, "event_has_interaction");
    }

    let mut stmt = conn.prepare(
        "SELECT n.id, n.title FROM \"NoteEntity\" ne \
         JOIN \"Note\" n ON n.id = ne.note_id \
         WHERE ne.entity_type = 'event' AND ne.entity_id = ?1 AND ne.user_id = ?2 AND n.archived_at IS NULL AND n.deleted_at IS NULL",
    )?;
    let rows: Vec<(String, String)> = stmt
        .query_map(params![event_id, user_id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .filter_map(|r| r.ok())
        .collect();
    for (id, title) in rows {
        push_neighbor(response, "note", id, label_or(Some(title), "(untitled)"), None, "event", event_id, "note_mentions");
    }

    Ok(())
}

fn expand_action(
    conn: &Connection,
    user_id: &str,
    action_id: &str,
    response: &mut EntityGraphResponse,
) -> rusqlite::Result<()> {
    let (contact_id, project_id): (Option<String>, Option<String>) = conn.query_row(
        "SELECT contact_id, project_id FROM \"Action\" WHERE id = ?1 AND user_id = ?2",
        params![action_id, user_id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    ).optional()?.unwrap_or((None, None));

    if let Some(cid) = contact_id {
        let nickname: Option<String> = conn.query_row(
            "SELECT nickname FROM \"Contact\" WHERE id = ?1 AND user_id = ?2 AND archived_at IS NULL AND deleted_at IS NULL",
            params![&cid, user_id],
            |r| r.get(0),
        ).optional()?;
        if let Some(label) = nickname {
            push_neighbor(response, "contact", cid, label_or(Some(label), "(unnamed)"), None, "action", action_id, "action_assignee");
        }
    }

    if let Some(pid) = project_id {
        let title: Option<String> = conn.query_row(
            "SELECT title FROM \"Project\" WHERE id = ?1 AND user_id = ?2 AND archived_at IS NULL AND deleted_at IS NULL",
            params![&pid, user_id],
            |r| r.get(0),
        ).optional()?;
        if let Some(label) = title {
            push_neighbor(response, "project", pid, label_or(Some(label), "(untitled)"), None, "action", action_id, "action_for_project");
        }
    }

    let mut stmt = conn.prepare(
        "SELECT e.id, e.title FROM \"Event\" e \
         WHERE e.user_id = ?1 AND e.archived_at IS NULL AND e.deleted_at IS NULL \
           AND e.id IN (SELECT event_id FROM \"Interaction\" WHERE deleted_at IS NULL AND action_id = ?2 AND event_id IS NOT NULL)",
    )?;
    let rows: Vec<(String, String)> = stmt
        .query_map(params![user_id, action_id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .filter_map(|r| r.ok())
        .collect();
    for (id, title) in rows {
        push_neighbor(response, "event", id, label_or(Some(title), "(untitled)"), None, "action", action_id, "action_in_event");
    }

    let mut stmt = conn.prepare(
        "SELECT id, summary FROM \"Interaction\" WHERE deleted_at IS NULL AND action_id = ?1 AND user_id = ?2",
    )?;
    let rows: Vec<(String, String)> = stmt
        .query_map(params![action_id, user_id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .filter_map(|r| r.ok())
        .collect();
    for (id, summary) in rows {
        push_neighbor(response, "interaction", id, label_or(Some(summary), "(no summary)"), None, "action", action_id, "action_has_interaction");
    }

    let mut stmt = conn.prepare(
        "SELECT n.id, n.title FROM \"NoteEntity\" ne \
         JOIN \"Note\" n ON n.id = ne.note_id \
         WHERE ne.entity_type = 'action' AND ne.entity_id = ?1 AND ne.user_id = ?2 AND n.archived_at IS NULL AND n.deleted_at IS NULL",
    )?;
    let rows: Vec<(String, String)> = stmt
        .query_map(params![action_id, user_id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .filter_map(|r| r.ok())
        .collect();
    for (id, title) in rows {
        push_neighbor(response, "note", id, label_or(Some(title), "(untitled)"), None, "action", action_id, "note_mentions");
    }

    Ok(())
}

fn expand_interaction(
    conn: &Connection,
    user_id: &str,
    interaction_id: &str,
    response: &mut EntityGraphResponse,
) -> rusqlite::Result<()> {
    let (contact_id, action_id, event_id): (Option<String>, Option<String>, Option<String>) =
        conn.query_row(
            "SELECT contact_id, action_id, event_id FROM \"Interaction\" WHERE deleted_at IS NULL AND id = ?1 AND user_id = ?2",
            params![interaction_id, user_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?
        .unwrap_or((None, None, None));

    if let Some(cid) = contact_id {
        let nickname: Option<String> = conn.query_row(
            "SELECT nickname FROM \"Contact\" WHERE id = ?1 AND user_id = ?2 AND archived_at IS NULL AND deleted_at IS NULL",
            params![&cid, user_id],
            |r| r.get(0),
        ).optional()?;
        if let Some(label) = nickname {
            push_neighbor(response, "contact", cid, label, None, "interaction", interaction_id, "interaction_with_contact");
        }
    }

    if let Some(aid) = action_id {
        let title: Option<String> = conn.query_row(
            "SELECT title FROM \"Action\" WHERE id = ?1 AND user_id = ?2 AND archived_at IS NULL AND deleted_at IS NULL",
            params![&aid, user_id],
            |r| r.get(0),
        ).optional()?;
        if let Some(label) = title {
            push_neighbor(response, "action", aid, label, None, "interaction", interaction_id, "interaction_via_action");
        }
    }

    if let Some(eid) = event_id {
        let title: Option<String> = conn.query_row(
            "SELECT title FROM \"Event\" WHERE id = ?1 AND user_id = ?2 AND archived_at IS NULL AND deleted_at IS NULL",
            params![&eid, user_id],
            |r| r.get(0),
        ).optional()?;
        if let Some(label) = title {
            push_neighbor(response, "event", eid, label, None, "interaction", interaction_id, "interaction_in_event");
        }
    }

    let mut stmt = conn.prepare(
        "SELECT n.id, n.title FROM \"NoteEntity\" ne \
         JOIN \"Note\" n ON n.id = ne.note_id \
         WHERE ne.entity_type = 'interaction' AND ne.entity_id = ?1 AND ne.user_id = ?2 AND n.archived_at IS NULL AND n.deleted_at IS NULL",
    )?;
    let rows: Vec<(String, String)> = stmt
        .query_map(params![interaction_id, user_id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .filter_map(|r| r.ok())
        .collect();
    for (id, title) in rows {
        push_neighbor(response, "note", id, title, None, "interaction", interaction_id, "note_mentions");
    }

    Ok(())
}

fn expand_note(
    conn: &Connection,
    user_id: &str,
    note_id: &str,
    response: &mut EntityGraphResponse,
) -> rusqlite::Result<()> {
    let mut stmt = conn.prepare(
        "SELECT entity_type, entity_id FROM \"NoteEntity\" WHERE note_id = ?1 AND user_id = ?2",
    )?;
    let rows: Vec<(String, String)> = stmt
        .query_map(params![note_id, user_id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .filter_map(|r| r.ok())
        .collect();

    for (entity_type, entity_id) in rows {
        let (et, label_opt): (&'static str, Option<String>) = match entity_type.as_str() {
            "contact" => {
                let label = conn.query_row(
                    "SELECT nickname FROM \"Contact\" WHERE id = ?1 AND user_id = ?2 AND archived_at IS NULL AND deleted_at IS NULL",
                    params![&entity_id, user_id],
                    |r| r.get(0),
                ).optional()?;
                ("contact", label)
            }
            "project" => {
                let label = conn.query_row(
                    "SELECT title FROM \"Project\" WHERE id = ?1 AND user_id = ?2 AND archived_at IS NULL AND deleted_at IS NULL",
                    params![&entity_id, user_id],
                    |r| r.get(0),
                ).optional()?;
                ("project", label)
            }
            "event" => {
                let label = conn.query_row(
                    "SELECT title FROM \"Event\" WHERE id = ?1 AND user_id = ?2 AND archived_at IS NULL AND deleted_at IS NULL",
                    params![&entity_id, user_id],
                    |r| r.get(0),
                ).optional()?;
                ("event", label)
            }
            "action" => {
                let label = conn.query_row(
                    "SELECT title FROM \"Action\" WHERE id = ?1 AND user_id = ?2 AND archived_at IS NULL AND deleted_at IS NULL",
                    params![&entity_id, user_id],
                    |r| r.get(0),
                ).optional()?;
                ("action", label)
            }
            "interaction" => {
                let label = conn.query_row(
                    "SELECT summary FROM \"Interaction\" WHERE deleted_at IS NULL AND id = ?1 AND user_id = ?2",
                    params![&entity_id, user_id],
                    |r| r.get(0),
                ).optional()?;
                ("interaction", label)
            }
            _ => continue,
        };
        if let Some(label) = label_opt {
            push_neighbor(response, et, entity_id, label_or(Some(label), "(untitled)"), None, "note", note_id, "note_mentions");
        }
    }

    Ok(())
}

pub fn entity_graph(
    conn: &Connection,
    user_id: &str,
    entity_type: &str,
    entity_id: &str,
) -> rusqlite::Result<Option<EntityGraphResponse>> {
    if !SUPPORTED_ENTITY_TYPES.contains(&entity_type) {
        return Ok(None);
    }

    let center = match load_center_node(conn, user_id, entity_type, entity_id)? {
        Some(c) => c,
        None => return Ok(None),
    };

    let mut response = EntityGraphResponse {
        center_type: entity_type.to_string(),
        center_id: entity_id.to_string(),
        depth: 1,
        nodes: Vec::new(),
        edges: Vec::new(),
    };
    response.nodes.push(center);

    match entity_type {
        "contact" => expand_contact(conn, user_id, entity_id, &mut response)?,
        "project" => expand_project(conn, user_id, entity_id, &mut response)?,
        "event" => expand_event(conn, user_id, entity_id, &mut response)?,
        "action" => expand_action(conn, user_id, entity_id, &mut response)?,
        "note" => expand_note(conn, user_id, entity_id, &mut response)?,
        "interaction" => expand_interaction(conn, user_id, entity_id, &mut response)?,
        "tag" => expand_tag(conn, user_id, entity_id, &mut response)?,
        _ => {}
    }

    Ok(Some(response))
}

fn expand_tag(
    conn: &Connection,
    user_id: &str,
    tag_id: &str,
    response: &mut EntityGraphResponse,
) -> rusqlite::Result<()> {
    let mut stmt = conn.prepare(
        "SELECT c.id, c.nickname FROM \"ContactTag\" ct \
         JOIN \"Contact\" c ON c.id = ct.contact_id \
         WHERE ct.tag_id = ?1 AND ct.user_id = ?2 AND c.archived_at IS NULL AND c.deleted_at IS NULL",
    )?;
    let rows: Vec<(String, String)> = stmt
        .query_map(params![tag_id, user_id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .filter_map(|r| r.ok())
        .collect();
    for (id, nickname) in rows {
        push_neighbor(response, "contact", id, label_or(Some(nickname), "(untitled)"), None, "tag", tag_id, "tag_member");
    }

    Ok(())
}

// ── 笔记全局图谱（Obsidian 式 graph view）────────────────────────────────────
//
// 节点 = 全部笔记 + 挂载文件（桌面专属），边 = 正文里的 `[[...]]` 链接。
// 和挂载文件的反向链接一样，这里的关系是**按需从正文解析出来的**，不写入
// NoteEntity —— 挂载文件不进同步，磁盘路径不该被上传；而 NoteEntity 的
// entity_type CHECK 目前也不包含 'note'，所以 wiki 链接本来就没有落库。

#[derive(Debug, Serialize)]
pub struct NotesGraphNode {
    pub id: String,
    pub entity_type: &'static str,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct NotesGraphEdge {
    pub from_type: String,
    pub from_id: String,
    pub to_type: String,
    pub to_id: String,
    pub relation: String,
}

#[derive(Debug, Serialize)]
pub struct NotesGraphResponse {
    pub nodes: Vec<NotesGraphNode>,
    pub edges: Vec<NotesGraphEdge>,
}

/// `[[kind:target]]` 的 kind 白名单 —— 与前端 markdown.ts 的 wikilink 规则一致。
const WIKILINK_KINDS: &[&str] = &[
    "contact", "project", "action", "event", "interaction", "note", "file",
];

/// 从正文里抽出 `[[target]]` / `[[kind:target]]`。
///
/// 未识别的 `[[foo:bar]]` 直接忽略：前端的 markdown-it 规则也会判它无效，
/// 不做成链接，图谱保持一致。
fn extract_wikilinks(body: &str) -> Vec<(Option<String>, String)> {
    let mut out = Vec::new();
    let mut cursor = 0usize;
    while let Some(rel) = body[cursor..].find("[[") {
        let start = cursor + rel;
        let Some(end_rel) = body[start + 2..].find("]]") else {
            break;
        };
        let end = start + 2 + end_rel;
        let inner = body[start + 2..end].trim().to_string();
        cursor = end + 2;
        if inner.is_empty() {
            continue;
        }
        if let Some((kind, rest)) = inner.split_once(':') {
            let k = kind.trim().to_lowercase();
            let rest = rest.trim();
            if !rest.is_empty() && WIKILINK_KINDS.contains(&k.as_str()) {
                out.push((Some(k), rest.to_string()));
            }
        } else {
            out.push((None, inner));
        }
    }
    out
}

fn lower(s: &str) -> String {
    s.trim().to_lowercase()
}

/// 全局笔记图谱：所有笔记 + 挂载文件作节点，`[[...]]` 作边。
pub fn notes_graph(conn: &Connection, user_id: &str) -> rusqlite::Result<NotesGraphResponse> {
    // 1. 笔记
    let notes: Vec<(String, String, String)> = {
        let mut stmt = conn.prepare(
            "SELECT id, title, body FROM \"Note\" \
             WHERE user_id = ?1 AND deleted_at IS NULL AND archived_at IS NULL",
        )?;
        let rows = stmt
            .query_map(params![user_id], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))
            })?
            .filter_map(|r| r.ok())
            .collect();
        rows
    };

    // 2. 挂载文件（桌面专属；表可能还没建）
    let _ = crate::business::mounted_files::ensure_tables(conn);
    let files: Vec<(crate::models::IndexedFile, String)> =
        crate::business::mounted_files::list_indexed_with_content(conn, user_id)
            .unwrap_or_default();

    // 查找表：标题 → 目标。标题重复时先到先得。
    let mut note_by_title: std::collections::HashMap<String, String> = Default::default();
    for (id, title, _) in &notes {
        let key = lower(title);
        if key.is_empty() {
            continue;
        }
        note_by_title.entry(key).or_insert_with(|| id.clone());
    }
    let mut file_by_title: std::collections::HashMap<String, String> = Default::default();
    let mut file_by_path: std::collections::HashMap<String, String> = Default::default();
    for (f, _) in &files {
        let title_key = lower(&f.title);
        if !title_key.is_empty() {
            file_by_title.entry(title_key).or_insert_with(|| f.path.clone());
        }
        let path_key = lower(&crate::business::mounted_files::relative_link_key(f));
        if !path_key.is_empty() {
            file_by_path.entry(path_key).or_insert_with(|| f.path.clone());
        }
    }

    // 解析一条 wikilink → (entity_type, id)。越界/未知一律 None。
    let resolve = |kind: Option<&str>, text: &str| -> Option<(&'static str, String)> {
        match kind {
            Some("note") => note_by_title.get(&lower(text)).map(|id| ("note", id.clone())),
            Some("file") => {
                let key = lower(&crate::business::mounted_files::normalize_link_text(text));
                file_by_path
                    .get(&key)
                    .or_else(|| file_by_title.get(&lower(text)))
                    .map(|p| ("file", p.clone()))
            }
            None => {
                if text.contains('/') || text.contains('\\') {
                    let key = lower(&crate::business::mounted_files::normalize_link_text(text));
                    file_by_path.get(&key).map(|p| ("file", p.clone()))
                } else {
                    // 先笔记后文件 —— 与 markdown 渲染的「裸 [[标题]] 是笔记链接」一致。
                    note_by_title
                        .get(&lower(text))
                        .map(|id| ("note", id.clone()))
                        .or_else(|| file_by_title.get(&lower(text)).map(|p| ("file", p.clone())))
                }
            }
            _ => None,
        }
    };

    let mut nodes: Vec<NotesGraphNode> = Vec::new();
    for (id, title, _) in &notes {
        nodes.push(NotesGraphNode {
            id: id.clone(),
            entity_type: "note",
            label: label_or(Some(title.clone()), "(untitled)"),
            subtitle: None,
        });
    }
    for (f, _) in &files {
        nodes.push(NotesGraphNode {
            id: f.path.clone(),
            entity_type: "file",
            label: f.title.clone(),
            subtitle: Some(crate::business::mounted_files::relative_link_key(f)),
        });
    }

    let mut edges: Vec<NotesGraphEdge> = Vec::new();
    let mut seen: std::collections::HashSet<(String, String, String, String)> = Default::default();

    let mut add_edges = |from_type: &'static str, from_id: &str, body: &str| {
        for (kind, text) in extract_wikilinks(body) {
            let Some((to_type, to_id)) = resolve(kind.as_deref(), &text) else {
                continue;
            };
            if to_type == from_type && to_id == from_id {
                continue; // 自引用不入图
            }
            let key = (
                from_type.to_string(),
                from_id.to_string(),
                to_type.to_string(),
                to_id.clone(),
            );
            if !seen.insert(key) {
                continue;
            }
            edges.push(NotesGraphEdge {
                from_type: from_type.to_string(),
                from_id: from_id.to_string(),
                to_type: to_type.to_string(),
                to_id,
                relation: "wikilink".to_string(),
            });
        }
    };

    for (id, _, body) in &notes {
        add_edges("note", id, body);
    }
    for (f, content) in &files {
        if !content.is_empty() {
            add_edges("file", &f.path, content);
        }
    }

    Ok(NotesGraphResponse { nodes, edges })
}

#[cfg(test)]
mod notes_graph_tests {
    use super::*;

    fn db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE Note (
                id TEXT PRIMARY KEY, user_id TEXT NOT NULL, title TEXT NOT NULL,
                body TEXT NOT NULL DEFAULT '', archived_at TEXT, created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL, deleted_at TEXT);
             CREATE TABLE MountedFolder (
                path TEXT PRIMARY KEY, user_id TEXT NOT NULL, added_at TEXT NOT NULL, last_scan_at TEXT);
             CREATE TABLE MountedFileIndex (
                path TEXT PRIMARY KEY, user_id TEXT NOT NULL, folder_path TEXT NOT NULL,
                title TEXT NOT NULL, tags TEXT NOT NULL DEFAULT '[]', mtime_ms INTEGER NOT NULL,
                size_bytes INTEGER NOT NULL, content_cache TEXT NOT NULL DEFAULT '',
                indexed_at TEXT NOT NULL, missing INTEGER NOT NULL DEFAULT 0);",
        )
        .unwrap();
        conn
    }

    fn add_note(conn: &Connection, id: &str, title: &str, body: &str) {
        conn.execute(
            "INSERT INTO Note (id, user_id, title, body, created_at, updated_at) \
             VALUES (?1, 'u', ?2, ?3, '2026-01-01T00:00:00.000Z', '2026-01-01T00:00:00.000Z')",
            rusqlite::params![id, title, body],
        )
        .unwrap();
    }

    fn add_file(conn: &Connection, path: &str, title: &str, content: &str) {
        conn.execute(
            "INSERT INTO MountedFileIndex (path, user_id, folder_path, title, mtime_ms, size_bytes, content_cache, indexed_at) \
             VALUES (?1, 'u', 'C:/vault', ?2, 1, 1, ?3, '2026-01-01T00:00:00.000Z')",
            rusqlite::params![path, title, content],
        )
        .unwrap();
    }

    #[test]
    fn notes_graph_links_notes_and_mounted_files() {
        let conn = db();
        add_note(&conn, "a", "Alpha", "见 [[Beta]] 和 [[file:某文章]]");
        add_note(&conn, "b", "Beta", "回链 [[Alpha]]、[[file:不存在]]、[[contact:某人]]");
        add_note(&conn, "c", "Gamma", "无链接");
        add_file(&conn, "C:/vault/技术/某文章.md", "某文章", "回链 [[Alpha]]");

        let g = notes_graph(&conn, "u").unwrap();
        assert_eq!(g.nodes.len(), 4, "3 notes + 1 file");
        let pairs: Vec<(String, String, String, String)> = g
            .edges
            .iter()
            .map(|e| (e.from_type.clone(), e.from_id.clone(), e.to_type.clone(), e.to_id.clone()))
            .collect();
        assert!(pairs.contains(&("note".into(), "a".into(), "note".into(), "b".into())));
        assert!(pairs.contains(&("note".into(), "a".into(), "file".into(), "C:/vault/技术/某文章.md".into())));
        assert!(pairs.contains(&("note".into(), "b".into(), "note".into(), "a".into())));
        assert!(pairs.contains(&("file".into(), "C:/vault/技术/某文章.md".into(), "note".into(), "a".into())));
        assert_eq!(g.edges.len(), 4, "contact/file:不存在 不应生成边: {pairs:?}");
    }

    #[test]
    fn notes_graph_skips_self_links_and_duplicates() {
        let conn = db();
        add_note(&conn, "a", "Alpha", "[[Alpha]] [[Beta]] [[Beta]]");
        add_note(&conn, "b", "Beta", "");
        let g = notes_graph(&conn, "u").unwrap();
        assert_eq!(g.edges.len(), 1);
        assert_eq!(g.edges[0].from_id, "a");
        assert_eq!(g.edges[0].to_id, "b");
    }
}
