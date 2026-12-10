//! The repository map: the project's files as rectangles whose area is their size, inside their
//! folders' (a treemap). The tree of sizes is built once per file list (`files.rs` lands it);
//! the view (`views/repo_map.rs`) lays it out in the space it gets with [`squarify`].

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

/// The map's state: the tree of the last file list.
#[derive(Debug, Default)]
pub struct RepoMap {
    pub root: Node,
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
    }

    /// Builds the map's tree again from the file list just landed.
    pub(crate) fn rebuild_repo_map(&mut self) {
        self.repo_map.root = tree(&self.files.paths, &self.files.sizes);
    }
}

/// The `repo-map` scene: the sample project's files with sizes, the map in the middle.
pub(crate) fn scene(s: &mut KrampstaApp) {
    crate::files::scene(s);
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
    fn sizes_read_as_people_say_them() {
        assert_eq!(size_text(900), "900 B");
        assert_eq!(size_text(18_400), "18.0 KB");
        assert_eq!(size_text(3 * 1024 * 1024), "3.0 MB");
    }
}
