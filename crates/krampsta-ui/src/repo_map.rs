//! The repository map: the project's files as rectangles whose area is their size, inside their
//! folders' (a treemap). The tree of sizes is built once per file list (`files.rs` lands it);
//! the view (`views/repo_map.rs`) lays it out in the space it gets with [`squarify`].

use std::collections::{HashMap, HashSet};

use krampsta_core::SessionId;
use rune::Tx;
use rune_kit::ZoomPan;

use crate::center::Center;
use crate::files::Listing;
use crate::state::KrampstaApp;

/// A file, or a folder with what it holds, the largest first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Node {
    pub name: String,
    /// From the project root, `/` between folders, as the "Files" tree names it.
    pub path: String,
    /// Bytes: a file's own, a folder's all its files'.
    pub size: u64,
    pub files: usize,
    pub children: Vec<Node>,
}

impl Node {
    pub fn is_dir(&self) -> bool {
        !self.children.is_empty()
    }
}

/// The map's state: the tree of the last file list, how it colours files, and the files that
/// differ from the last commit.
#[derive(Default)]
pub struct RepoMap {
    pub root: Node,
    pub color: ColorBy,
    /// From the last Git diff (`git.rs` lands it), as the tree names files.
    pub git: HashSet<String>,
    /// How the map is zoomed and panned (`rune_kit::Canvas`); fits the pane until touched.
    pub zoom: ZoomPan,
    /// The file pressed last, its actions under the map.
    pub picked: Option<String>,
    /// A session replayed on the map (`map_replay.rs`): its marks stand in for the live ones.
    pub replay: Option<crate::map_replay::Replay>,
    /// Files as rectangles, or the module graph.
    pub shape: crate::module_graph::MapShape,
    pub modules: crate::module_graph::Modules,
}

/// What the rectangles' colours say.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ColorBy {
    /// What happened to each file: the agents' work, Git, the review; kinds dimmed below.
    #[default]
    Activity,
    /// What each file is: code, tests, docs...
    Kind,
}

/// What happened to a file, the most pressing first: a file shows the first that holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Activity {
    /// A change to it waits in the changes panel.
    Review,
    /// An agent changed it this launch.
    Changed,
    /// It differs from the last commit.
    Git,
    /// An agent read it this launch.
    Read,
}

impl Activity {
    pub const ALL: [Activity; 4] = [Activity::Review, Activity::Changed, Activity::Git, Activity::Read];

    pub fn label(self) -> &'static str {
        match self {
            Activity::Review => "Waiting for review",
            Activity::Changed => "Changed by agents",
            Activity::Git => "Changed in Git",
            Activity::Read => "Read by agents",
        }
    }
}

/// A file's mark on the map: what happened to it, and whether an agent reads it right now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mark {
    pub activity: Activity,
    pub now: bool,
}

/// The tree of `paths` with their `sizes` (same order; a missing or empty one counts 1 byte, so
/// every file shows), folders before nothing: the largest first at every level.
pub fn tree(paths: &[String], sizes: &[u64]) -> Node {
    let mut root = Node::default();
    for (i, path) in paths.iter().enumerate() {
        let size = sizes.get(i).copied().unwrap_or(0).max(1);
        let mut node = &mut root;
        let mut at = 0;
        let parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
        for (n, part) in parts.iter().enumerate() {
            at += part.len() + usize::from(n > 0);
            node.size += size;
            node.files += 1;
            let found = node.children.iter().position(|c| c.name == *part);
            let index = found.unwrap_or_else(|| {
                node.children.push(Node { name: (*part).to_owned(), path: path[..at].to_owned(), ..Node::default() });
                node.children.len() - 1
            });
            node = &mut node.children[index];
        }
        node.size += size;
        node.files += 1;
    }
    sort(&mut root);
    root
}

fn sort(node: &mut Node) {
    node.children.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.name.cmp(&b.name)));
    node.children.iter_mut().for_each(sort);
}

/// Splits `rect` (`[x, y, w, h]`) into one rectangle per size, areas in proportion, as near
/// square as rows allow (Bruls, Huizing and van Wijk's squarified treemap). `sizes` go largest
/// first; the rectangles come back in the same order.
pub fn squarify(sizes: &[u64], rect: [f32; 4]) -> Vec<[f32; 4]> {
    let total: f64 = sizes.iter().map(|s| *s as f64).sum();
    let mut out = Vec::with_capacity(sizes.len());
    if total <= 0.0 || rect[2] <= 0.0 || rect[3] <= 0.0 {
        return vec![[rect[0], rect[1], 0.0, 0.0]; sizes.len()];
    }
    let scale = f64::from(rect[2]) * f64::from(rect[3]) / total;
    let areas: Vec<f64> = sizes.iter().map(|s| *s as f64 * scale).collect();
    let [mut x, mut y, mut w, mut h] = rect.map(f64::from);
    let mut start = 0;
    while start < areas.len() {
        let side = w.min(h);
        // Grow the row while its worst aspect ratio improves.
        let mut end = start + 1;
        while end < areas.len() && worst(&areas[start..=end], side) <= worst(&areas[start..end], side) {
            end += 1;
        }
        let row = &areas[start..end];
        let sum: f64 = row.iter().sum();
        let thick = if side > 0.0 { sum / side } else { 0.0 };
        let mut along = 0.0;
        for a in row {
            let len = if thick > 0.0 { a / thick } else { 0.0 };
            // Along the shorter side, stacked across the row.
            let r = if w >= h { [x, y + along, thick, len] } else { [x + along, y, len, thick] };
            out.push(r.map(|v| v as f32));
            along += len;
        }
        if w >= h {
            x += thick;
            w -= thick;
        } else {
            y += thick;
            h -= thick;
        }
        start = end;
    }
    out
}

/// The worst aspect ratio of `row` laid along a side `side` long.
fn worst(row: &[f64], side: f64) -> f64 {
    let sum: f64 = row.iter().sum();
    let (max, min) = row.iter().fold((0.0_f64, f64::MAX), |(hi, lo), a| (hi.max(*a), lo.min(*a)));
    if sum <= 0.0 || min <= 0.0 {
        return f64::MAX;
    }
    let s2 = side * side;
    let sum2 = sum * sum;
    (s2 * max / sum2).max(sum2 / (s2 * min))
}

/// "1.2 MB" for `bytes`.
pub fn size_text(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 { format!("{bytes} B") } else { format!("{value:.1} {}", UNITS[unit]) }
}

impl KrampstaApp {
    /// Shows the map in the middle, or the conversation again; lists the files if they aren't.
    pub fn toggle_repo_map(&mut self) {
        self.toggle_center(Center::Map);
        if self.center == Center::Map && self.files.listing == Listing::Stale {
            self.refresh_files();
        }
        if self.center == Center::Map && self.repo_map.shape == crate::module_graph::MapShape::Modules {
            self.set_map_shape(crate::module_graph::MapShape::Modules);
        }
        self.read_map_git();
    }

    /// Colours the map by `color`; by activity it needs the Git diff, read if it isn't.
    pub fn set_map_color(&mut self, color: ColorBy) {
        self.repo_map.color = color;
        self.read_map_git();
    }

    /// Reads the Git diff for the map if it shows, colouring by activity, and the diff isn't read.
    pub(crate) fn read_map_git(&mut self) {
        let wants = self.center == Center::Map && self.repo_map.color == ColorBy::Activity;
        if wants && self.repo.listing == Listing::Stale {
            self.refresh_repo();
        }
    }

    /// The marks of the files something happened to: a few dozen, worked out when the view runs.
    pub fn map_marks(&self) -> HashMap<&str, Mark> {
        if let Some(replay) = &self.repo_map.replay {
            return replay.marks();
        }
        let review = self.review.proposals().iter().map(|c| (c.path.as_str(), Activity::Review, false));
        let agents = self.agent_map.files.iter().flat_map(|(path, m)| {
            let changed = m.changed.then_some((path.as_str(), Activity::Changed, m.now));
            let read = (!m.read_by.is_empty()).then_some((path.as_str(), Activity::Read, m.now));
            changed.into_iter().chain(read)
        });
        let git = self.repo_map.git.iter().map(|path| (path.as_str(), Activity::Git, false));
        let mut marks: HashMap<&str, Mark> = HashMap::new();
        for (path, activity, now) in review.chain(agents).chain(git) {
            let mark = marks.entry(path).or_insert(Mark { activity, now });
            mark.activity = mark.activity.min(activity);
            mark.now |= now;
        }
        marks
    }

    /// Builds the map's tree again from the file list just landed. A picked file that went
    /// goes from under the map too.
    pub(crate) fn rebuild_repo_map(&mut self) {
        self.repo_map.root = tree(&self.files.paths, &self.files.sizes);
        if self.repo_map.picked.as_ref().is_some_and(|p| !self.files.paths.contains(p)) {
            self.repo_map.picked = None;
        }
    }

    /// Picks `path` on the map, or lets it go if it was picked.
    pub fn pick_on_map(&mut self, path: &str) {
        let same = self.repo_map.picked.as_deref() == Some(path);
        self.repo_map.picked = if same { None } else { Some(path.to_owned()) };
    }

    /// Zooms the map onto `rect` (a folder's, in the map's own points).
    pub fn zoom_map_to(&mut self, rect: [f32; 4], tx: &mut Tx) {
        self.repo_map.zoom.fit_rect(rect, tx);
    }

    /// The sessions whose agent read or changed `path` this launch, those that changed it first.
    pub fn map_sessions(&self, path: &str) -> Vec<SessionId> {
        let Some(marks) = self.agent_map.files.get(path) else { return Vec::new() };
        let mut out = marks.changed_by.clone();
        out.extend(marks.read_by.iter().filter(|id| !marks.changed_by.contains(id)));
        out.retain(|id| self.session(*id).is_some());
        out
    }

    /// Mentions `path` in the selected session's message, back in its conversation.
    pub fn mention_from_map(&mut self, path: &str) {
        self.center = Center::Conversation;
        self.open_file(path);
    }

    /// Shows `path` in the "Files" tree: the panel open, its folders open, the file chosen.
    pub fn reveal_in_files(&mut self, path: &str) {
        self.show_inspector(crate::files::Inspector::Files);
        let mut at = 0;
        while let Some(slash) = path[at..].find('/') {
            at += slash;
            self.files.model.set_expanded(&path[..at], true);
            at += 1;
        }
        self.files.model.select(path);
    }
}

/// The `repo-map` scene: the sample project's files with sizes, the map in the middle coloured by
/// kind.
pub(crate) fn scene(s: &mut KrampstaApp) {
    crate::files::scene(s);
    with_sizes(s);
    s.repo_map.color = ColorBy::Kind;
}

/// The `repo-map-activity` scene: the `agents-map` scene's agents at work (one reading
/// `src/net/client.rs` now, two changes waiting for review), two files changed in Git, and the
/// map coloured by what happened.
pub(crate) fn scene_activity(s: &mut KrampstaApp) {
    crate::agent_map::scene(s);
    with_sizes(s);
    s.repo_map.git = ["tests/retry.rs", "docs/retry.md"].into_iter().map(str::to_owned).collect();
    s.repo_map.color = ColorBy::Activity;
    // Its question stays on its card: the still is the map.
    s.approvals.clear();
    // The file being read, picked: its actions under the map.
    s.repo_map.picked = Some("src/net/client.rs".to_owned());
}

/// The sample files' sizes, the tree built from them and the map in the middle.
pub(crate) fn with_sizes(s: &mut KrampstaApp) {
    let sizes: Vec<u64> = s
        .files
        .paths
        .iter()
        .map(|p| match p.as_str() {
            "src/net/client.rs" => 18_400,
            "src/net/backoff.rs" => 6_200,
            "src/net/mod.rs" => 900,
            "src/storage/cache.rs" => 11_800,
            "src/storage/mod.rs" => 700,
            "src/lib.rs" => 4_100,
            "src/main.rs" => 2_600,
            "tests/retry.rs" => 9_300,
            "docs/architecture.md" => 7_400,
            "docs/retry.md" => 3_100,
            "README.md" => 5_200,
            "Cargo.toml" => 1_100,
            "config/server.toml" => 800,
            "config/retry.toml" => 500,
            _ => 120,
        })
        .collect();
    s.files.sizes = sizes;
    s.rebuild_repo_map();
    s.center = Center::Map;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(p: &[&str]) -> Vec<String> {
        p.iter().map(|p| (*p).to_owned()).collect()
    }

    #[test]
    fn the_tree_adds_up_folders_and_puts_the_largest_first() {
        let root = tree(&paths(&["src/a.rs", "src/net/b.rs", "README.md", "src/net/c.rs"]), &[10, 30, 5, 0]);
        assert_eq!((root.size, root.files), (46, 4), "an empty file counts one byte");
        assert_eq!(root.children.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["src", "README.md"]);
        let src = &root.children[0];
        assert_eq!(src.children[0].path, "src/net", "31 bytes before 10");
        assert_eq!(src.children[0].children[0].path, "src/net/b.rs");
        assert!(src.is_dir() && !root.children[1].is_dir());
    }

    #[test]
    fn squarify_fills_the_rect_with_areas_in_proportion() {
        let sizes = [6, 6, 4, 3, 2, 2, 1];
        let rects = squarify(&sizes, [0.0, 0.0, 600.0, 400.0]);
        assert_eq!(rects.len(), sizes.len());
        let total: f32 = rects.iter().map(|r| r[2] * r[3]).sum();
        assert!((total - 240_000.0).abs() < 1.0, "every point covered once: {total}");
        for (r, s) in rects.iter().zip(sizes) {
            let want = 240_000.0 * s as f32 / 24.0;
            assert!((r[2] * r[3] - want).abs() < 1.0, "area in proportion");
            assert!(r[0] >= -0.01 && r[1] >= -0.01 && r[0] + r[2] <= 600.01 && r[1] + r[3] <= 400.01, "inside");
        }
        // Squarified: no sliver.
        let worst = rects.iter().map(|r| (r[2] / r[3]).max(r[3] / r[2])).fold(0.0_f32, f32::max);
        assert!(worst < 3.0, "near square: {worst}");
    }

    #[test]
    fn a_file_shows_its_most_pressing_mark_and_whether_it_is_read_now() {
        use std::sync::Arc;

        use krampsta_agent::{MockCatalog, MockConfig};

        use crate::agent_map::Marks;

        let mut app = KrampstaApp::new(Arc::new(MockCatalog::new(MockConfig::instant())));
        for change in crate::sample::changes() {
            app.propose(change);
        }
        let read_now = Marks { read_by: vec![app.selected], now: true, ..Marks::default() };
        let changed = Marks { changed: true, adds: 3, ..Marks::default() };
        app.agent_map.files.insert("src/net/backoff.rs".into(), read_now.clone());
        app.agent_map.files.insert("src/lib.rs".into(), changed);
        app.agent_map.files.insert("src/main.rs".into(), read_now);
        app.repo_map.git = ["src/lib.rs", "tests/retry.rs"].into_iter().map(str::to_owned).collect();
        let marks = app.map_marks();
        let at = |p: &str| marks.get(p).copied();
        assert_eq!(at("src/net/backoff.rs"), Some(Mark { activity: Activity::Review, now: true }), "review first");
        assert_eq!(at("src/lib.rs"), Some(Mark { activity: Activity::Changed, now: false }), "before Git");
        assert_eq!(at("tests/retry.rs"), Some(Mark { activity: Activity::Git, now: false }));
        assert_eq!(at("src/main.rs"), Some(Mark { activity: Activity::Read, now: true }));
        assert_eq!(at("README.md"), None);
    }

    #[test]
    fn sizes_read_as_people_say_them() {
        assert_eq!(size_text(900), "900 B");
        assert_eq!(size_text(18_400), "18.0 KB");
        assert_eq!(size_text(3 * 1024 * 1024), "3.0 MB");
    }
}
