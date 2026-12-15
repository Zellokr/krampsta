//! The repository map in the middle of the window: every file a rectangle whose area is its
//! size, inside its folder's, coloured by what happened to it (the agents' reads and changes,
//! Git, the review) or by kind. It lies in a zoom-and-pan canvas (`rune_kit::Canvas`) laid out
//! at the pane's size (`rune::memo::layout_size`, the last frame's): zoomed in, folders open and
//! names show that didn't fit, while names, borders and gaps keep their size on screen. Pressing
//! a folder zooms onto it; pressing a file picks it, with its actions under the map. The tree
//! comes ready from `repo_map.rs`.

use std::collections::HashMap;
use std::collections::VecDeque;

use rune::{Color, Drag, El, Phase, TextStyle, Tx, WheelEvent, col, oklch, row, text};
use rune_kit::{Button, ButtonVariant, Canvas, ControlSize, Kit, SegmentedControl, Spinner};

use crate::components::empty::Empty;
use crate::components::icons;
use crate::files::Listing;
use crate::keys;
use crate::module_graph::MapShape;
use crate::repo_map::{Activity, ColorBy, Mark, Node, size_text, squarify};
use crate::state::KrampstaApp;
use crate::theme;

/// The most rectangles drawn: past it, folders show as one block each.
const MAX_BLOCKS: usize = 3_000;
/// A folder shows its name, and what it holds inside, from this size up (on screen).
const FOLDER_MIN: [f32; 2] = [56.0, 40.0];
/// The folder name's band (on screen).
const FOLDER_HEAD: f32 = 18.0;
/// A file shows its name from this size up (on screen).
const LABEL_MIN: [f32; 2] = [48.0, 20.0];
/// The map's size before its first layout is measured.
const FIRST_SIZE: [f32; 2] = [800.0, 560.0];
/// The deepest zoom.
const MAX_SCALE: f32 = 24.0;
/// A press that travels less than this (window points) before it is let go is a click; more, a
/// drag that moves the map.
const CLICK_TRAVEL: f32 = 4.0;

pub fn view(s: &KrampstaApp, k: &Kit) -> El {
    let root = &s.repo_map.root;
    let modules = s.repo_map.shape == MapShape::Modules;
    // A replay lights files by what the session did; the graph has no kinds.
    let color = if s.repo_map.replay.is_some() || modules { ColorBy::Activity } else { s.repo_map.color };
    let (graph, graph_line) = if modules { crate::views::module_graph::body(s, k) } else { (rune::el(), None) };
    let line = match graph_line {
        Some(line) => line,
        None if modules => String::new(),
        None => {
            let mut line = format!("{} files · {}", root.files, size_text(root.size));
            if s.files.truncated {
                line.push_str(" · only the first ones");
            }
            line
        }
    };
    // Under the title: the header has the controls' room.
    // It wraps: the graph's line ends saying why nothing is lit, which a cut would hide.
    let info = text(line).font(k.ty.small).color(k.c.text_muted).wrap().w_full().key(keys::REPO_MAP_INFO);
    let controls = row()
        .gap(10.0)
        .items_center()
        .children(crate::views::map_replay::start_button(s, k))
        .child(
            SegmentedControl::new(&["Files", "Modules"], Some(usize::from(modules)))
                .label("Draw")
                .fit()
                .on_pick(|s: &mut KrampstaApp, i: usize, _: &mut Tx| {
                    s.set_map_shape(if i == 1 { MapShape::Modules } else { MapShape::Files });
                })
                .build(k)
                .key(keys::MAP_SHAPE),
        )
        // A replay colours by what its session did, the graph by activity: no choice then.
        .children((s.repo_map.replay.is_none() && !modules).then(|| {
            SegmentedControl::new(&["Activity", "Kind"], Some(usize::from(s.repo_map.color == ColorBy::Kind)))
                .label("Colour by")
                .fit()
                .on_pick(|s: &mut KrampstaApp, i: usize, _: &mut Tx| {
                    s.set_map_color(if i == 1 { ColorBy::Kind } else { ColorBy::Activity });
                })
                .build(k)
                .key(keys::REPO_MAP_COLOR)
        }));
    // The controls go under the title when the pane is too narrow for both.
    let header = row()
        .w_full()
        .gap(10.0)
        .items_center()
        .flex_wrap()
        .child(text("Repository map").font(k.ty.body_medium).color(k.c.text_strong))
        .child(rune::el().grow(1.0))
        .child(controls);
    let body = match &s.files.listing {
        _ if modules => graph,
        Listing::Failed(why) => message(k, "Couldn't list the files", why),
        Listing::Ready if root.files == 0 => message(k, "No files", "This folder has no files to map."),
        Listing::Ready => area(s, root, k),
        // Read again (a file changed on disk): the map stays until the new list lands.
        Listing::Loading if root.files > 0 => area(s, root, k),
        Listing::Stale | Listing::Loading => {
            col().w_full().grow(1.0).items_center().justify_center().child(Spinner::new().build(k))
        }
    };
    let hint = text(if modules {
        "An arrow goes from a file to one it uses · Drag moves · Ctrl+wheel or pinch zooms · double-click fits"
    } else {
        "Drag moves · Ctrl+wheel or pinch zooms · a folder zooms in · double-click fits"
    })
    .font(k.ty.small)
    .color(k.c.text_faint)
    .truncate()
    .shrink()
    .min_w(0.0);
    col()
        .key(keys::REPO_MAP)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .px(24.0)
        .pt(20.0)
        .pb(20.0)
        .gap(12.0)
        .child(col().w_full().gap(8.0).child(header).child(info).child(legend(
            color,
            s.repo_map.replay.is_some(),
            modules,
            k,
        )))
        .child(body)
        .children(crate::views::map_replay::bar(s, k))
        .children(picked(s, k).filter(|_| !modules))
        .child(hint)
}

fn message(k: &Kit, title: &str, why: &str) -> El {
    let empty = Empty::new(&icons::FOLDER, title).large().mark_color(theme::accent(k.dark)).description(why).build(k);
    col().w_full().items_center().pt(100.0).child(empty)
}

/// The canvas: the rectangles laid out at the pane's size, for the scale they draw at.
fn area(s: &KrampstaApp, root: &Node, k: &Kit) -> El {
    let pane = rune::memo::layout_size(keys::REPO_MAP_AREA).unwrap_or(FIRST_SIZE);
    // Fitted, the map is the pane's size and draws at 1; zoomed, at the scale the view holds.
    let scale = s.repo_map.zoom.scale().max(0.01);
    let paint = Paint {
        k,
        color: if s.repo_map.replay.is_some() { ColorBy::Activity } else { s.repo_map.color },
        marks: s.map_marks(),
        u: 1.0 / scale,
        picked: s.repo_map.picked.as_deref(),
    };
    let content = col().w(pane[0]).h(pane[1]).children(place(root, [0.0, 0.0, pane[0], pane[1]], &paint));
    Canvas::new(|s: &mut KrampstaApp| &mut s.repo_map.zoom, pane, content)
        .key(keys::REPO_MAP_AREA)
        .label("Repository map")
        .min_scale(1.0)
        .max_scale(MAX_SCALE)
        // So zooming onto a folder may draw it larger than its own size.
        .grows(true)
        .build(&s.repo_map.zoom, pane)
        // Shift turns a mouse wheel sideways, as in the diagram viewer.
        .on_wheel(|s: &mut KrampstaApp, e: WheelEvent, tx: &mut Tx| {
            s.repo_map.zoom.handle_wheel(crate::views::diagram::sideways(e), tx)
        })
        .grow(1.0)
        .min_h(0.0)
        .radius(4.0)
}

/// Every rectangle under `root` in `rect`, a level at a time, so the budget runs out evenly
/// across the map rather than deep in its first folder.
fn place(root: &Node, rect: [f32; 4], paint: &Paint) -> Vec<El> {
    let u = paint.u;
    let mut out = Vec::new();
    let mut budget = MAX_BLOCKS;
    let mut queue: VecDeque<(&Node, [f32; 4])> = VecDeque::from([(root, rect)]);
    while let Some((node, rect)) = queue.pop_front() {
        let sizes: Vec<u64> = node.children.iter().map(|c| c.size).collect();
        for (child, r) in node.children.iter().zip(squarify(&sizes, rect)) {
            if r[2] < 2.0 * u || r[3] < 2.0 * u || budget == 0 {
                continue;
            }
            budget -= 1;
            let opens = child.is_dir() && r[2] >= FOLDER_MIN[0] * u && r[3] >= FOLDER_MIN[1] * u;
            if opens {
                out.push(folder(child, r, paint));
                let inner = [r[0] + 2.0 * u, r[1] + FOLDER_HEAD * u, r[2] - 4.0 * u, r[3] - (FOLDER_HEAD + 2.0) * u];
                queue.push_back((child, inner));
            } else {
                out.push(block(child, r, paint));
            }
        }
    }
    out
}

/// A folder big enough to show what it holds: a frame with its name on top; pressing it zooms
/// onto it.
fn folder(node: &Node, r: [f32; 4], paint: &Paint) -> El {
    let (k, u) = (paint.k, paint.u);
    let help = format!("{}/ · {} files · {} · press to zoom in", node.path, node.files, size_text(node.size));
    col()
        .key(keys::repo_map_block(&node.path))
        .absolute(r[0], r[1])
        .w(r[2])
        .h(r[3])
        .border(u, k.c.border_weak)
        .radius(3.0 * u)
        .px(5.0 * u)
        .help(help)
        .child(
            text(format!("{}/", node.name))
                .font(paint.font())
                .color(k.c.text_muted)
                .h(FOLDER_HEAD * u)
                .truncate()
                .shrink()
                .min_w(0.0)
                // Only the name band takes the press: inside, the files take theirs.
                .on_drag(move |s: &mut KrampstaApp, d: &mut Drag, tx: &mut Tx| {
                    drag_or_click(s, d, tx, |s, tx| s.zoom_map_to(r, tx));
                }),
        )
}

/// A file, or a folder too small to open: one filled block. Pressing a file picks it; a
/// folder zooms onto it.
fn block(node: &Node, r: [f32; 4], paint: &Paint) -> El {
    let (k, u) = (paint.k, paint.u);
    let (fill, mark, mut help) = if node.is_dir() {
        let mark = paint.inside(&node.path);
        let fill = mark.map_or(k.c.surface_raised, |m| k.c.surface_raised.mix(activity_color(m.activity, k), 0.8));
        (fill, mark, format!("{}/ · {} files · {}", node.path, node.files, size_text(node.size)))
    } else {
        let (fill, mark) = paint.file(&node.path);
        (fill, mark, format!("{} · {}", node.path, size_text(node.size)))
    };
    if let Some(m) = mark {
        help.push_str(" · ");
        help.push_str(m.activity.label());
        if m.now {
            help.push_str(" · being read now");
        }
    }
    // A point of gap between neighbours.
    let mut el = col()
        .key(keys::repo_map_block(&node.path))
        .absolute(r[0] + 0.5 * u, r[1] + 0.5 * u)
        .w((r[2] - u).max(u))
        .h((r[3] - u).max(u))
        .fill(fill)
        .radius(2.0 * u)
        .hover(fill.mix(k.c.text_strong, 0.18))
        .help(help)
        .px(5.0 * u)
        .py(3.0 * u);
    if r[2] >= LABEL_MIN[0] * u && r[3] >= LABEL_MIN[1] * u {
        let name = if node.is_dir() { format!("{}/", node.name) } else { node.name.clone() };
        // Dark ink on a light fill (a bright mark, the light theme), light ink on a dark one.
        let ink = if fill.to_oklab()[0] > 0.62 { oklch(0.24, 0.0, 0.0) } else { oklch(0.94, 0.0, 0.0) };
        el = el.child(text(name).font(paint.font()).color(ink).truncate().shrink().min_w(0.0));
    }
    let dir = node.is_dir();
    let path = node.path.clone();
    el = el.on_drag(move |s: &mut KrampstaApp, d: &mut Drag, tx: &mut Tx| {
        drag_or_click(s, d, tx, |s, tx| if dir { s.zoom_map_to(r, tx) } else { s.pick_on_map(&path) });
    });
    // The picked file, and what an agent reads right now: outlined.
    if paint.picked == Some(node.path.as_str()) {
        // A violet none of the marks takes.
        el.border(3.0 * u, oklch(0.68, 0.17, 300.0))
    } else if mark.is_some_and(|m| m.now) {
        el.border(2.0 * u, k.c.text_strong)
    } else {
        el
    }
}

/// A press on a rectangle: a drag moves the map, as one on its background does (a pressable
/// rectangle would keep the gesture from the canvas); let go before it travels, `click`.
fn drag_or_click(s: &mut KrampstaApp, d: &Drag, tx: &mut Tx, click: impl FnOnce(&mut KrampstaApp, &mut Tx)) {
    s.repo_map.zoom.handle_drag(d, tx);
    let still = d.dx.abs().max(d.dy.abs()) < CLICK_TRAVEL;
    if d.phase == Phase::Up && !d.cancelled() && still {
        click(s, tx);
    }
}

/// The picked file's bar under the map: its path and size, and what to do with it.
fn picked(s: &KrampstaApp, k: &Kit) -> Option<El> {
    let path = s.repo_map.picked.clone()?;
    let size = s.files.paths.iter().position(|p| *p == path).and_then(|i| s.files.sizes.get(i)).copied();
    let mut about = path.clone();
    if let Some(bytes) = size {
        about.push_str(" · ");
        about.push_str(&size_text(bytes));
    }
    if let Some(mark) = s.map_marks().get(path.as_str()) {
        about.push_str(" · ");
        about.push_str(mark.activity.label());
    }
    let (mention, reveal) = (path.clone(), path.clone());
    let sessions = s.map_sessions(&path).into_iter().filter_map(|id| s.session(id)).map(|x| {
        let id = x.id;
        Button::new(format!("Go to “{}”", x.title))
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Small)
            .on_press(move |s: &mut KrampstaApp| s.open_agent(id))
            .build(k)
            .key(keys::repo_map_session(id))
    });
    Some(
        row()
            .key(keys::REPO_MAP_PICKED)
            .w_full()
            .gap(8.0)
            .items_center()
            .flex_wrap()
            .child(text(about).font(k.ty.small_medium).color(k.c.text_strong).truncate().shrink().min_w(0.0))
            .child(
                Button::new("Mention in the message")
                    .variant(ButtonVariant::Outline)
                    .control_size(ControlSize::Small)
                    .on_press(move |s: &mut KrampstaApp| s.mention_from_map(&mention))
                    .build(k)
                    .key(keys::REPO_MAP_MENTION),
            )
            .child(
                Button::new("Show in Files")
                    .variant(ButtonVariant::Outline)
                    .control_size(ControlSize::Small)
                    .on_press(move |s: &mut KrampstaApp| s.reveal_in_files(&reveal))
                    .build(k)
                    .key(keys::REPO_MAP_REVEAL),
            )
            .children(sessions),
    )
}

/// What the rectangles are painted with: the kit, the colouring and the files' marks.
struct Paint<'a> {
    k: &'a Kit,
    color: ColorBy,
    marks: HashMap<&'a str, Mark>,
    /// A point on screen in the map's own points: 1 over the scale it draws at.
    u: f32,
    picked: Option<&'a str>,
}

impl Paint<'_> {
    /// The names' type, sized to read the same at any zoom.
    fn font(&self) -> TextStyle {
        let base = self.k.ty.text_xsmall;
        let line = if base.line_height > 0.0 { base.line_height } else { base.size * 1.25 };
        TextStyle { size: base.size * self.u, line_height: line * self.u, ..base }
    }

    /// A file's fill, and its mark if the map colours by activity.
    fn file(&self, path: &str) -> (Color, Option<Mark>) {
        let base = kind(path).color(self.k.dark);
        if self.color == ColorBy::Kind {
            return (base, None);
        }
        // Kinds dimmed below, so what happened stands out.
        let dim = base.mix(self.k.c.surface_raised, 0.55);
        match self.marks.get(path) {
            Some(mark) => (dim.mix(activity_color(mark.activity, self.k), 0.8), Some(*mark)),
            None => (dim, None),
        }
    }

    /// The most pressing mark of a file inside folder `dir`, for a folder shown as one block.
    fn inside(&self, dir: &str) -> Option<Mark> {
        if self.color == ColorBy::Kind {
            return None;
        }
        self.marks
            .iter()
            .filter(|(path, _)| path.strip_prefix(dir).is_some_and(|rest| rest.starts_with('/')))
            .map(|(_, m)| *m)
            .reduce(|a, b| Mark { activity: a.activity.min(b.activity), now: a.now || b.now })
    }
}

/// The colour of what happened to a file.
pub(crate) fn activity_color(activity: Activity, k: &Kit) -> Color {
    match activity {
        Activity::Review => k.c.warning.icon,
        Activity::Changed => k.c.success.icon,
        Activity::Git => oklch(0.62, 0.13, 255.0),
        Activity::Read => oklch(0.58, 0.07, 195.0),
    }
}

/// What a file is, by its name, for its colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Code,
    Test,
    Docs,
    Config,
    Media,
    Other,
}

impl Kind {
    const ALL: [Kind; 6] = [Kind::Code, Kind::Test, Kind::Docs, Kind::Config, Kind::Media, Kind::Other];

    fn label(self) -> &'static str {
        match self {
            Kind::Code => "Code",
            Kind::Test => "Tests",
            Kind::Docs => "Docs",
            Kind::Config => "Config",
            Kind::Media => "Media",
            Kind::Other => "Other",
        }
    }

    /// Quiet, even tones that the agents' marks will stand out against.
    fn color(self, dark: bool) -> Color {
        let l = if dark { 0.36 } else { 0.86 };
        match self {
            Kind::Code => oklch(l, 0.06, 250.0),
            Kind::Test => oklch(l, 0.06, 300.0),
            Kind::Docs => oklch(l, 0.06, 150.0),
            Kind::Config => oklch(l, 0.06, 85.0),
            Kind::Media => oklch(l, 0.06, 25.0),
            Kind::Other => oklch(l, 0.0, 0.0),
        }
    }
}

fn kind(path: &str) -> Kind {
    let lower = path.to_lowercase();
    let ext = lower.rsplit_once('.').map_or("", |(_, e)| e);
    let name = lower.rsplit('/').next().unwrap_or_default();
    if lower.starts_with("tests/") || lower.contains("/tests/") || name.contains("_test.") || name.contains(".test.") {
        return Kind::Test;
    }
    match ext {
        "rs" | "ts" | "tsx" | "js" | "jsx" | "py" | "go" | "java" | "kt" | "swift" | "c" | "h" | "cpp" | "hpp"
        | "cs" | "rb" | "php" | "sh" | "ps1" | "lua" | "zig" | "css" | "scss" | "html" | "vue" | "svelte" | "sql" => {
            Kind::Code
        }
        "md" | "txt" | "rst" | "adoc" | "pdf" => Kind::Docs,
        "toml" | "json" | "yaml" | "yml" | "lock" | "ini" | "xml" | "env" | "cfg" | "conf" => Kind::Config,
        "png" | "jpg" | "jpeg" | "gif" | "svg" | "webp" | "ico" | "mp3" | "mp4" | "wav" | "ttf" | "otf" | "woff"
        | "woff2" => Kind::Media,
        _ if name.starts_with('.') => Kind::Config,
        _ => Kind::Other,
    }
}

/// What each colour means.
/// `graph`: the module graph's, which adds the session's path.
fn legend(color: ColorBy, replay: bool, graph: bool, k: &Kit) -> El {
    let swatch = |fill: Color, label: &'static str| {
        row()
            .gap(4.0)
            .items_center()
            .child(rune::el().w(9.0).h(9.0).radius(2.0).fill(fill))
            .child(text(label).font(k.ty.text_xsmall).color(k.c.text_muted))
    };
    let items: Vec<El> = match color {
        ColorBy::Kind => Kind::ALL.iter().map(|kind| swatch(kind.color(k.dark), kind.label())).collect(),
        ColorBy::Activity => {
            let now = row()
                .gap(4.0)
                .items_center()
                .child(rune::el().w(9.0).h(9.0).radius(2.0).border(1.5, k.c.text_strong))
                .child(text("Being read now").font(k.ty.text_xsmall).color(k.c.text_muted));
            // A replay marks only what its session read and changed.
            let shown = |a: &&Activity| !replay || matches!(a, Activity::Changed | Activity::Read);
            let marks = Activity::ALL.iter().filter(shown).map(|a| swatch(activity_color(*a, k), a.label()));
            let path = graph.then(|| {
                row()
                    .gap(4.0)
                    .items_center()
                    .child(rune::el().w(14.0).h(3.0).radius(1.5).fill(oklch(0.68, 0.17, 300.0)))
                    .child(text("1 · 2 · 3  The session's path").font(k.ty.text_xsmall).color(k.c.text_muted))
            });
            marks.chain([now]).chain(path).collect()
        }
    };
    row().key(keys::REPO_MAP_LEGEND).gap(10.0).items_center().flex_wrap().children(items)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_are_coloured_by_what_they_are() {
        assert_eq!(kind("src/net/client.rs"), Kind::Code);
        assert_eq!(kind("tests/retry.rs"), Kind::Test);
        assert_eq!(kind("crates/ui/tests/agents.rs"), Kind::Test);
        assert_eq!(kind("docs/Retry.MD"), Kind::Docs);
        assert_eq!(kind("Cargo.lock"), Kind::Config);
        assert_eq!(kind(".gitignore"), Kind::Config);
        assert_eq!(kind("assets/logo.svg"), Kind::Media);
        assert_eq!(kind("LICENSE"), Kind::Other);
    }
}
