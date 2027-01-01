//! Hybrid retrieval scoring: Reciprocal Rank Fusion (RRF).
//!
//! Multiple retrieval arms each produce a ranked list of ids; RRF merges them
//! without one arm needing a globally comparable score — every arm votes, and
//! the vote is for a whole item (`sum(1 / (k + rank + 1))`, k = 60 as in the
//! standard RRF paper and GBrain's production implementation).
//!
//! We run RRF on the desktop over: LIKE (substring, catches short CJK needles)
//! and FTS5 trigram (catches word order / substring mid-token, 3+ chars).

use std::cmp::Ordering;
use std::collections::HashMap;

pub const RRF_K: f64 = 60.0;

/// Fuse several ranked id lists. `weights[i]` scales arm `i`'s votes (source
/// trust: curated content outweighs bulk content). First appearance wins ties.
pub fn fuse_weighted(lists: &[(&[String], f64)], k: f64) -> Vec<String> {
    let mut scores: HashMap<&str, f64> = HashMap::new();
    let mut order: Vec<&str> = Vec::new();
    for (list, weight) in lists {
        for (rank, id) in list.iter().enumerate() {
            let entry = scores.entry(id.as_str()).or_insert_with(|| {
                order.push(id.as_str());
                0.0
            });
            *entry += weight / (k + rank as f64 + 1.0);
        }
    }
    let mut ranked: Vec<&str> = order;
    ranked.sort_by(|a, b| {
        let pa = scores[*a];
        let pb = scores[*b];
        pb.partial_cmp(&pa).unwrap_or(Ordering::Equal)
    });
    ranked.into_iter().map(str::to_string).collect()
}

/// Convenience wrapper when every arm has equal weight.
pub fn fuse(lists: &[&[String]], k: f64) -> Vec<String> {
    let weighted: Vec<(&[String], f64)> = lists.iter().map(|l| (*l, 1.0)).collect();
    fuse_weighted(&weighted, k)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn items_in_both_arms_beat_single_arm_items() {
        let like = v(&["a", "b", "c"]);
        let fts = v(&["c", "d"]);
        let out = fuse(&[&like, &fts], RRF_K);
        assert_eq!(out[0], "c", "c appears in both lists → highest fused score");
        assert_eq!(out.len(), 4);
        assert!(out.contains(&"a".to_string()));
    }

    #[test]
    fn weights_shift_the_ranking() {
        let like = v(&["x"]);
        let fts = v(&["y"]);
        // Same rank in each arm — the higher-weighted arm's hit wins.
        let out = fuse_weighted(&[(&like, 1.0), (&fts, 5.0)], RRF_K);
        assert_eq!(out[0], "y", "heavily weighted arm promotes its own top hit");
        let equal = fuse(&[&like, &fts], RRF_K);
        assert_eq!(equal[0], "x", "ties keep first-appearance order");
    }

    #[test]
    fn empty_inputs_return_empty() {
        let out = fuse(&[], RRF_K);
        assert!(out.is_empty());
    }
}