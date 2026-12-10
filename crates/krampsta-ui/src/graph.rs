//! The commit graph's layout: which column (lane) each commit sits in and which lines cross its
//! row, worked out once per history read, newest commit first. Every line runs down one lane; a
//! commit's row joins the lanes that were waiting for it (top half) and starts the lanes of its
//! parents (bottom half). `views/history.rs` draws a row from this alone.

use krampsta_agent::Commit;

/// One commit's row of the graph.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GraphRow {
    /// The commit's lane.
    pub lane: usize,
    /// Lanes that cross the row top to bottom without touching the commit.
    pub through: Vec<usize>,
    /// Lanes that come down into the commit (its children's lines), its own included.
    pub into: Vec<usize>,
    /// Lanes that leave the commit downwards, to its parents.
    pub out: Vec<usize>,
    /// It merges (two parents or more).
    pub merge: bool,
}

/// The rows for `commits` (newest first, every commit after its children), and how many lanes
/// the widest row needs.
pub fn layout(commits: &[Commit]) -> (Vec<GraphRow>, usize) {
    // What each lane waits for: the hash of the commit its line runs down to.
    let mut lanes: Vec<Option<&str>> = Vec::new();
    let mut rows = Vec::with_capacity(commits.len());
    let mut width = 0;
    for commit in commits {
        let hash = commit.hash.as_str();
        let into: Vec<usize> = (0..lanes.len()).filter(|&i| lanes[i] == Some(hash)).collect();
        // Its own lane: the leftmost line waiting for it, else the first free lane (a branch tip).
        let lane = into.first().copied().unwrap_or_else(|| free(&lanes, None));
        let through: Vec<usize> = (0..lanes.len()).filter(|&i| lanes[i].is_some() && !into.contains(&i)).collect();
        for &i in &into {
            lanes[i] = None;
        }
        let mut out = Vec::with_capacity(commit.parents.len());
        for (n, parent) in commit.parents.iter().enumerate() {
            let parent = parent.as_str();
            // The first parent goes on down its lane; another joins a line already waiting for
            // that parent, or starts one.
            let to = if n == 0 {
                lane
            } else if let Some(waiting) = lanes.iter().position(|l| *l == Some(parent)) {
                out.push(waiting);
                continue;
            } else {
                free(&lanes, Some(lane))
            };
            if to == lanes.len() {
                lanes.push(None);
            }
            lanes[to] = Some(parent);
            out.push(to);
        }
        width = width.max(lanes.len()).max(lane + 1);
        while lanes.last() == Some(&None) {
            lanes.pop();
        }
        rows.push(GraphRow { lane, through, into, out, merge: commit.parents.len() > 1 });
    }
    (rows, width)
}

/// The first lane no line runs down (`taken` aside), or a new one at the end.
fn free(lanes: &[Option<&str>], taken: Option<usize>) -> usize {
    (0..lanes.len()).find(|&i| lanes[i].is_none() && Some(i) != taken).unwrap_or_else(|| {
        // A new lane past the end, and past `taken` if that is the end already.
        lanes.len().max(taken.map_or(0, |t| t + 1))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commit(hash: &str, parents: &[&str]) -> Commit {
        Commit {
            hash: hash.into(),
            parents: parents.iter().map(|p| (*p).to_owned()).collect(),
            author: String::new(),
            time: 0,
            subject: String::new(),
            refs: Vec::new(),
        }
    }

    #[test]
    fn a_straight_history_is_one_lane() {
        let (rows, width) = layout(&[commit("c", &["b"]), commit("b", &["a"]), commit("a", &[])]);
        assert_eq!(width, 1);
        assert!(rows.iter().all(|r| r.lane == 0 && r.through.is_empty()));
        assert_eq!((rows[0].into.as_slice(), rows[0].out.as_slice()), (&[][..], &[0][..]), "the tip starts its line");
        assert_eq!((rows[2].into.as_slice(), rows[2].out.as_slice()), (&[0][..], &[][..]), "the root ends it");
    }

    #[test]
    fn a_merge_opens_a_lane_that_its_branch_runs_down() {
        // m merges t (topic) into b; t and b both come from a.
        let (rows, width) =
            layout(&[commit("m", &["b", "t"]), commit("t", &["a"]), commit("b", &["a"]), commit("a", &[])]);
        assert_eq!(width, 2);
        assert!(rows[0].merge);
        assert_eq!(rows[0].out, [0, 1]);
        assert_eq!((rows[1].lane, rows[1].through.as_slice()), (1, &[0][..]), "t sits in the new lane");
        assert_eq!((rows[2].lane, rows[2].through.as_slice()), (0, &[1][..]), "b's row crosses t's line");
        assert_eq!((rows[3].lane, rows[3].into.as_slice()), (0, &[0, 1][..]), "both lines end in a");
    }

    #[test]
    fn two_tips_take_two_lanes_and_a_freed_lane_is_used_again() {
        let (rows, width) = layout(&[
            commit("x", &["a"]), // a branch tip
            commit("y", &["b"]), // another tip: a lane of its own
            commit("b", &["a"]),
            commit("a", &[]),
            commit("z", &[]), // an unrelated root, after both lines ended
        ]);
        assert_eq!((rows[0].lane, rows[1].lane), (0, 1));
        assert_eq!(rows[3].into, [0, 1]);
        assert_eq!(rows[4].lane, 0, "the first free lane");
        assert_eq!(width, 2);
    }
}
