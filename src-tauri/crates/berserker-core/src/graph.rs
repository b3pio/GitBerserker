//! Lane layout for the commit graph.
//!
//! Rows arrive children-before-parents. Each lane remembers which commit it is waiting for; a row's
//! node takes the first lane waiting for it (or a free one), every other lane waiting for it merges
//! into the node, and the node hands its lane to its first parent. Segments use three anchor heights
//! per row (0 = top edge, 1 = centre, 2 = bottom edge) so the UI can draw each row independently.

use crate::log::Commit;
use crate::refs::StashInfo;
use serde::Serialize;
use std::collections::HashMap;

pub const PALETTE_SIZE: u16 = 12;

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum NodeKind {
    Commit,
    Wip,
    Stash,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphRow {
    pub id: String,
    pub kind: NodeKind,
    /// Index into `commits` for commit rows, into `stashes` for stash rows.
    pub index: usize,
    pub col: u16,
    pub color: u16,
    /// `[x1, y1, x2, y2, color]` with y in {0, 1, 2}.
    pub segs: Vec<[u16; 5]>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphLayout {
    pub rows: Vec<GraphRow>,
    pub max_width: u16,
}

struct Node<'a> {
    id: &'a str,
    kind: NodeKind,
    index: usize,
    parents: Vec<&'a str>,
}

#[derive(Clone, Copy)]
struct Lane {
    expect: usize,
    color: u16,
}

/// `wip_parent`: HEAD sha when the working tree has changes (adds a WIP row on top).
pub fn layout(commits: &[Commit], stashes: &[StashInfo], wip_parent: Option<&str>) -> GraphLayout {
    let mut nodes: Vec<Node> = Vec::with_capacity(commits.len() + stashes.len() + 1);
    let mut stash_by_base: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, s) in stashes.iter().enumerate() {
        if let Some(base) = s.parents.first() {
            stash_by_base.entry(base.as_str()).or_default().push(i);
        }
    }
    if let Some(p) = wip_parent {
        nodes.push(Node { id: "WIP", kind: NodeKind::Wip, index: 0, parents: vec![p] });
    }
    for (i, c) in commits.iter().enumerate() {
        if let Some(list) = stash_by_base.remove(c.sha.as_str()) {
            for si in list {
                nodes.push(Node { id: stashes[si].sha.as_str(), kind: NodeKind::Stash, index: si, parents: vec![c.sha.as_str()] });
            }
        }
        nodes.push(Node { id: c.sha.as_str(), kind: NodeKind::Commit, index: i, parents: c.parents.iter().map(String::as_str).collect() });
    }

    // Intern ids: loaded nodes get their row number, unknown parents (outside the window) get ids past the end.
    let mut ids: HashMap<&str, usize> = HashMap::with_capacity(nodes.len() * 2);
    for (row, n) in nodes.iter().enumerate() {
        ids.entry(n.id).or_insert(row);
    }
    let mut next_unknown = nodes.len();
    let mut parent_ids: Vec<Vec<usize>> = Vec::with_capacity(nodes.len());
    for n in &nodes {
        let mut ps = Vec::with_capacity(n.parents.len());
        for p in &n.parents {
            let id = *ids.entry(p).or_insert_with(|| {
                next_unknown += 1;
                next_unknown - 1
            });
            ps.push(id);
        }
        parent_ids.push(ps);
    }

    let mut lanes: Vec<Option<Lane>> = Vec::new();
    let mut next_color: u16 = 0;
    let mut rows = Vec::with_capacity(nodes.len());
    let mut max_width: u16 = 0;
    let mut take_color = || {
        let c = next_color;
        next_color = (next_color + 1) % PALETTE_SIZE;
        c
    };

    for (row, n) in nodes.iter().enumerate() {
        let matches: Vec<usize> = lanes.iter().enumerate().filter_map(|(i, l)| l.filter(|l| l.expect == row).map(|_| i)).collect();
        let (col, color) = match matches.first() {
            Some(&c) => (c, lanes[c].unwrap().color),
            None => {
                let c = lanes.iter().position(Option::is_none).unwrap_or(lanes.len());
                (c, take_color())
            }
        };
        let mut segs: Vec<[u16; 5]> = Vec::new();
        for (i, l) in lanes.iter().enumerate() {
            if let Some(l) = l {
                if matches.contains(&i) {
                    segs.push([i as u16, 0, col as u16, 1, l.color]);
                } else {
                    segs.push([i as u16, 0, i as u16, 2, l.color]);
                }
            }
        }
        for &m in &matches {
            lanes[m] = None;
        }
        if col >= lanes.len() {
            lanes.resize(col + 1, None);
        }
        let parents = &parent_ids[row];
        if let Some(&first) = parents.first() {
            // Always continue in our own lane, even if another lane already waits for the same parent:
            // the parent row takes the leftmost waiting lane, which keeps first-parent chains straight.
            lanes[col] = Some(Lane { expect: first, color });
            segs.push([col as u16, 1, col as u16, 2, color]);
            for &p in &parents[1..] {
                if let Some(j) = lanes.iter().position(|l| l.map_or(false, |l| l.expect == p)) {
                    segs.push([col as u16, 1, j as u16, 2, lanes[j].unwrap().color]);
                } else {
                    let k = lanes.iter().position(Option::is_none).unwrap_or(lanes.len());
                    if k >= lanes.len() {
                        lanes.resize(k + 1, None);
                    }
                    let c = take_color();
                    lanes[k] = Some(Lane { expect: p, color: c });
                    segs.push([col as u16, 1, k as u16, 2, c]);
                }
            }
        }
        while matches!(lanes.last(), Some(None)) {
            lanes.pop();
        }
        let width = segs.iter().map(|s| s[0].max(s[2]) + 1).max().unwrap_or(0).max(col as u16 + 1);
        max_width = max_width.max(width);
        rows.push(GraphRow { id: n.id.to_string(), kind: n.kind, index: n.index, col: col as u16, color, segs });
    }
    GraphLayout { rows, max_width }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(sha: &str, parents: &[&str]) -> Commit {
        Commit {
            sha: sha.into(),
            parents: parents.iter().map(|s| s.to_string()).collect(),
            author_name: String::new(),
            author_email: String::new(),
            author_time: 0,
            committer_name: String::new(),
            committer_email: String::new(),
            commit_time: 0,
            subject: String::new(),
        }
    }

    #[test]
    fn linear_history_uses_one_lane() {
        let g = layout(&[c("c", &["b"]), c("b", &["a"]), c("a", &[])], &[], None);
        assert_eq!(g.max_width, 1);
        assert!(g.rows.iter().all(|r| r.col == 0));
        assert_eq!(g.rows[2].segs, vec![[0, 0, 0, 1, 0]]);
    }

    #[test]
    fn merge_and_fork() {
        // m merges f into b; f and b both come from a.
        let g = layout(&[c("m", &["b", "f"]), c("f", &["a"]), c("b", &["a"]), c("a", &[])], &[], None);
        assert_eq!(g.rows[0].col, 0);
        assert_eq!(g.rows[1].col, 1, "second parent opens lane 1");
        assert_eq!(g.rows[2].col, 0);
        // a: both lanes wait for it, lane 1 merges into lane 0.
        let a = &g.rows[3];
        assert_eq!(a.col, 0);
        assert!(a.segs.contains(&[1, 0, 0, 1, g.rows[1].color]));
        assert_eq!(g.max_width, 2);
    }

    #[test]
    fn wip_and_stash_rows() {
        let commits = [c("b", &["a"]), c("a", &[])];
        let stash = StashInfo { index: 0, name: "stash@{0}".into(), sha: "s".into(), parents: vec!["a".into(), "i".into()], message: String::new(), time: 0 };
        let g = layout(&commits, &[stash], Some("b"));
        let kinds: Vec<NodeKind> = g.rows.iter().map(|r| r.kind).collect();
        assert_eq!(kinds, vec![NodeKind::Wip, NodeKind::Commit, NodeKind::Stash, NodeKind::Commit]);
        assert_eq!(g.rows[1].col, g.rows[0].col, "HEAD continues the WIP lane");
        assert_ne!(g.rows[2].col, g.rows[1].col, "stash sits in its own lane");
    }

    #[test]
    fn parent_outside_window_keeps_lane_open() {
        let g = layout(&[c("b", &["a"])], &[], None);
        assert_eq!(g.rows[0].segs, vec![[0, 1, 0, 2, 0]]);
    }
}
