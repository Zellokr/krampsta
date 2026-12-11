//! The module graph, the repository map's other shape: which source file uses which
//! (`Toolbox::module_graph`), drawn as a Mermaid flowchart, with the files the agents read and
//! changed in the map's colours and the session's path through them numbered and its links lit.
//! Big graphs show what the agents touched and its neighbours. `views/module_graph.rs` draws it.

use std::collections::{HashMap, HashSet};

use krampsta_agent::{ModuleGraph, ModulesAnswer};
use rune::Color;
use rune_kit::ZoomPan;

use crate::files::Listing;
use crate::repo_map::{Activity, Mark};
use crate::state::KrampstaApp;

/// The most files the graph draws: more don't read as a graph.
pub const MAX_NODES: usize = 48;
/// The most links drawn among them.
pub const MAX_LINKS: usize = 160;

/// What the repository map draws.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MapShape {
    /// A rectangle for each file, sized by its bytes.
    #[default]
    Files,
    /// The source files and which uses which.
    Modules,
}

/// The graph as last read.
#[derive(Default)]
pub struct Modules {
    /// The request the graph answers.
    pub ask: u64,
    pub listing: Listing,
    pub graph: ModuleGraph,
    /// How the drawing is zoomed and panned.
    pub zoom: ZoomPan,
}

/// The colours the source names, as `#rrggbb`.
pub struct Palette {
    pub surface: Color,
    pub text: Color,
    pub path: Color,
    /// Each activity's, in [`Activity::ALL`]'s order.
    pub activity: [Color; 4],
}

/// The flowchart to draw and what it leaves out.
#[derive(Debug, PartialEq, Eq)]
pub struct Drawn {
    pub source: String,
    /// Files drawn, and in the graph.
    pub shown: usize,
    pub total: usize,
    /// Files the session went through, in order, among the drawn.
    pub visited: usize,
}

/// The files to draw: `focus` (what the agents touched) and their neighbours, the most linked
/// first; with no focus, the most linked files.
pub fn pick(graph: &ModuleGraph, focus: &HashSet<u32>) -> Vec<u32> {
    let mut degree = vec![0usize; graph.files.len()];
    for (a, b) in &graph.edges {
        degree[*a as usize] += 1;
        degree[*b as usize] += 1;
    }
    let by_degree = |nodes: &mut Vec<u32>| nodes.sort_by_key(|n| (std::cmp::Reverse(degree[*n as usize]), *n));
    let mut picked: Vec<u32> = focus.iter().copied().filter(|n| (*n as usize) < graph.files.len()).collect();
    by_degree(&mut picked);
    picked.truncate(MAX_NODES);
    let mut others: Vec<u32> = if focus.is_empty() {
        (0..graph.files.len() as u32).collect()
    } else {
        let mut near: Vec<u32> = graph
            .edges
            .iter()
            .filter_map(|(a, b)| match (focus.contains(a), focus.contains(b)) {
                (true, false) => Some(*b),
                (false, true) => Some(*a),
                _ => None,
            })
            .collect();
        near.sort_unstable();
        near.dedup();
        near
    };
    by_degree(&mut others);
    let room = MAX_NODES - picked.len();
    picked.extend(others.into_iter().take(room));
    picked.sort_unstable();
    picked
}

/// A file's label: its name, with its folder when the name says little (`mod.rs`, `lib.rs`,
/// `index.ts`, `__init__.py`), the crate's for a `src/` one.
pub fn label(path: &str) -> String {
    let mut parts = path.rsplit('/');
    let name = parts.next().unwrap_or(path);
    let stem = name.split('.').next().unwrap_or(name);
    if !matches!(stem, "mod" | "lib" | "main" | "index" | "__init__") {
        return name.to_owned();
    }
    match parts.find(|p| *p != "src") {
        Some(folder) => format!("{folder}/{name}"),
        None => name.to_owned(),
    }
}

/// The Mermaid flowchart of `graph`: `marks` colour the files, `order` (the session's files in
/// the order it opened them) numbers them and lights the links between them.
/// `across`: left to right, for a pane wider than tall; else top to bottom.
pub fn source(
    graph: &ModuleGraph,
    marks: &HashMap<&str, Mark>,
    order: &[&str],
    colors: &Palette,
    across: bool,
) -> Drawn {
    let index: HashMap<&str, u32> = graph.files.iter().enumerate().map(|(i, f)| (f.as_str(), i as u32)).collect();
    let visit: HashMap<u32, usize> =
        order.iter().filter_map(|p| index.get(p)).enumerate().map(|(n, i)| (*i, n + 1)).collect();
    let focus: HashSet<u32> = marks.keys().filter_map(|p| index.get(p).copied()).chain(visit.keys().copied()).collect();
    let nodes = pick(graph, &focus);
    let drawn: HashSet<u32> = nodes.iter().copied().collect();
    let mut out = String::from(if across { "flowchart LR\n" } else { "flowchart TB\n" });
    for n in &nodes {
        let path = &graph.files[*n as usize];
        let name = label(path).replace('"', "'");
        let text = match visit.get(n) {
            Some(step) => format!("{step} · {name}"),
            None => name,
        };
        out.push_str(&format!("  n{n}[\"{text}\"]\n"));
    }
    // Links touching the focus first, so a cap drops the far ones.
    let mut links: Vec<(u32, u32)> =
        graph.edges.iter().copied().filter(|(a, b)| drawn.contains(a) && drawn.contains(b)).collect();
    links.sort_by_key(|(a, b)| !(focus.contains(a) || focus.contains(b)));
    links.truncate(MAX_LINKS);
    let mut lit = Vec::new();
    for (i, (a, b)) in links.iter().enumerate() {
        out.push_str(&format!("  n{a} --> n{b}\n"));
        if visit.contains_key(a) && visit.contains_key(b) {
            lit.push(i.to_string());
        }
    }
    let hex = |c: Color| c.hex();
    for (activity, c) in Activity::ALL.into_iter().zip(colors.activity) {
        let fill = colors.surface.mix(c, 0.55);
        out.push_str(&format!(
            "  classDef {} fill:{},stroke:{},color:{}\n",
            class(activity),
            hex(fill),
            hex(c),
            hex(colors.text)
        ));
        let members: Vec<String> = nodes
            .iter()
            .filter(|n| marks.get(graph.files[**n as usize].as_str()).is_some_and(|m| m.activity == activity))
            .map(|n| format!("n{n}"))
            .collect();
        if !members.is_empty() {
            out.push_str(&format!("  class {} {}\n", members.join(","), class(activity)));
        }
    }
    let now: Vec<String> = nodes
        .iter()
        .filter(|n| marks.get(graph.files[**n as usize].as_str()).is_some_and(|m| m.now))
        .map(|n| format!("n{n}"))
        .collect();
    for n in now {
        out.push_str(&format!("  style {n} stroke:{},stroke-width:3px\n", hex(colors.text)));
    }
    if !lit.is_empty() {
        out.push_str(&format!("  linkStyle {} stroke:{},stroke-width:3px\n", lit.join(","), hex(colors.path)));
    }
    let visited = nodes.iter().filter(|n| visit.contains_key(n)).count();
    Drawn { source: out, shown: nodes.len(), total: graph.files.len(), visited }
}

fn class(activity: Activity) -> &'static str {
    match activity {
        Activity::Review => "review",
        Activity::Changed => "changed",
        Activity::Git => "git",
        Activity::Read => "read",
    }
}

impl KrampstaApp {
    /// Draws the map as `shape`, reading the graph the first time it shows.
    pub fn set_map_shape(&mut self, shape: crate::module_graph::MapShape) {
        self.repo_map.shape = shape;
        if shape == MapShape::Modules && self.repo_map.modules.listing == Listing::Stale {
            self.refresh_modules();
        }
    }

    pub(crate) fn refresh_modules(&mut self) {
        let ask = self.next_ask();
        let modules = &mut self.repo_map.modules;
        modules.ask = ask;
        modules.listing = Listing::Loading;
        if let Err(e) = self.agent.read_modules(self.tools.clone(), ask) {
            self.repo_map.modules.listing = Listing::Failed(e.to_string());
        }
    }

    /// The folder changed: the graph reads again if it shows, else when it next does.
    pub(crate) fn modules_changed(&mut self) {
        let shown = self.center == crate::center::Center::Map && self.repo_map.shape == MapShape::Modules;
        if shown {
            self.refresh_modules();
        } else {
            self.repo_map.modules.ask = self.next_ask();
            self.repo_map.modules.listing = Listing::Stale;
        }
    }

    /// Lands the graph the last request asked for. True if it did.
    pub(crate) fn land_modules(&mut self, answers: Vec<ModulesAnswer>) -> bool {
        let mut changed = false;
        for ModulesAnswer { ask, result } in answers {
            let modules = &mut self.repo_map.modules;
            if ask != modules.ask {
                continue;
            }
            changed = true;
            match result {
                Ok(graph) => {
                    modules.graph = graph;
                    modules.listing = Listing::Ready;
                }
                Err(why) => modules.listing = Listing::Failed(why),
            }
        }
        changed
    }

    /// The files the session on show went through, in order: the replay's up to its step, else
    /// the selected session's; with the files a narrow search found. And how many searches found
    /// too many files to draw.
    pub fn graph_order(&self) -> (Vec<String>, usize) {
        let beats: Vec<crate::map_replay::Beat> = match &self.repo_map.replay {
            Some(r) => r.beats.iter().take(r.at + 1).cloned().collect(),
            None => {
                let root = self.project.as_ref().map(|p| p.root.as_path());
                let Some(x) = self.current() else { return (Vec::new(), 0) };
                crate::map_replay::beats(x, root, |_| None)
            }
        };
        let wide = beats.iter().filter(|b| b.wide).count();
        let mut seen = HashSet::new();
        let paths = beats.into_iter().flat_map(|b| b.path.into_iter().chain(b.found));
        (paths.filter(|p| seen.insert(p.clone())).collect(), wide)
    }
}

/// A small graph like a crate's: `main` uses `net` and `storage`, `net` its client and retry...
pub fn sample() -> ModuleGraph {
    let files = [
        "src/main.rs",
        "src/lib.rs",
        "src/net/mod.rs",
        "src/net/client.rs",
        "src/net/backoff.rs",
        "src/storage/mod.rs",
        "src/storage/cache.rs",
        "tests/retry.rs",
    ];
    let links = [(0, 1), (1, 2), (1, 5), (2, 3), (2, 4), (3, 4), (5, 6), (6, 3), (7, 4), (7, 3)];
    ModuleGraph {
        files: files.iter().map(|f| (*f).to_owned()).collect(),
        edges: links.iter().map(|(a, b)| (*a, *b)).collect(),
        truncated: false,
    }
}

/// The `module-graph-no-path` scene: the same replay at its first step, the prompt, before the
/// session read a file: nothing lit, and the line says why.
pub(crate) fn scene_no_path(s: &mut KrampstaApp) {
    scene(s);
    s.seek_replay(0);
}

/// The `module-graph` scene: `map-replay`, drawn as its modules: the session read `lib.rs`, then
/// `client.rs`, then `backoff.rs`, and is changing it.
pub(crate) fn scene(s: &mut KrampstaApp) {
    crate::map_replay::scene(s);
    s.repo_map.shape = MapShape::Modules;
    let modules = &mut s.repo_map.modules;
    modules.graph = sample();
    modules.listing = Listing::Ready;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn palette() -> Palette {
        Palette { surface: Color::BLACK, text: Color::WHITE, path: Color::WHITE, activity: [Color::WHITE; 4] }
    }

    #[test]
    fn a_big_graph_draws_what_was_touched_and_its_neighbours() {
        // A star of 100 files around 0, and a pair 101 → 102 apart.
        let mut files: Vec<String> = (0..103).map(|i| format!("f{i}.rs")).collect();
        files[0] = "hub.rs".into();
        let mut edges: Vec<(u32, u32)> = (1..=100).map(|i| (i, 0)).collect();
        edges.push((101, 102));
        let graph = ModuleGraph { files, edges, truncated: false };
        let around = pick(&graph, &HashSet::from([101]));
        assert_eq!(around, [101, 102], "the touched file and its neighbour, not the hub");
        let busiest = pick(&graph, &HashSet::new());
        assert_eq!(busiest.len(), MAX_NODES);
        assert!(busiest.contains(&0), "with nothing touched, the most linked");
    }

    #[test]
    fn the_source_numbers_the_path_colours_the_marks_and_lights_its_links() {
        let graph = sample();
        let marks = HashMap::from([
            ("src/net/backoff.rs", Mark { activity: Activity::Changed, now: false }),
            ("src/net/client.rs", Mark { activity: Activity::Read, now: true }),
        ]);
        let drawn = source(&graph, &marks, &["src/net/client.rs", "src/net/backoff.rs"], &palette(), true);
        let s = &drawn.source;
        assert!(s.contains("n3[\"1 · client.rs\"]") && s.contains("n4[\"2 · backoff.rs\"]"), "{s}");
        assert!(s.contains("n2[\"net/mod.rs\"]"), "a mod.rs says its folder");
        assert!(s.contains("class n4 changed") && s.contains("class n3 read"));
        assert!(s.contains("style n3 stroke"), "the file open now");
        let links: Vec<&str> = s.lines().filter(|l| l.contains("-->")).collect();
        let lit = links.iter().position(|l| l.trim() == "n3 --> n4").unwrap();
        assert!(s.contains(&format!("linkStyle {lit} ")), "client → backoff, both on the path");
        assert_eq!((drawn.visited, drawn.total), (2, 8));
    }

    #[test]
    fn labels_say_the_folder_when_the_name_says_little() {
        assert_eq!(label("crates/krampsta-ui/src/lib.rs"), "krampsta-ui/lib.rs");
        assert_eq!(label("web/lib/index.tsx"), "lib/index.tsx");
        assert_eq!(label("src/net/client.rs"), "client.rs");
    }
}
