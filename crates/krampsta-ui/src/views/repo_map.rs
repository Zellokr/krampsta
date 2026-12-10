//! The repository map in the middle of the window: every file a rectangle whose area is its
//! size, inside its folder's, coloured by what happened to it (the agents' reads and changes, Git, the
//! review) or by kind. Laid out from the space the area got on the last
//! frame (`rune::memo::layout_size`), so it follows the window; the tree comes ready from
//! `repo_map.rs`.

use std::collections::HashMap;

use rune::{Color, El, Tx, col, oklch, row, text};
use rune_kit::{Kit, SegmentedControl, Spinner};

use crate::components::empty::Empty;
use crate::components::icons;
use crate::files::Listing;
use crate::keys;
use crate::repo_map::{Activity, ColorBy, Mark, Node, size_text, squarify};
use crate::state::KrampstaApp;
use crate::theme;

/// The most rectangles drawn: past it, folders show as one block each.
const MAX_BLOCKS: usize = 2_500;
/// A folder shows its name, and what it holds inside, from this size up.
const FOLDER_MIN: [f32; 2] = [56.0, 40.0];
/// The folder name's band.
const FOLDER_HEAD: f32 = 18.0;
/// A file shows its name from this size up.
const LABEL_MIN: [f32; 2] = [48.0, 20.0];

pub fn view(s: &KrampstaApp, k: &Kit) -> El {
    let root = &s.repo_map.root;
    let mut line = format!("{} files · {}", root.files, size_text(root.size));
    if s.files.truncated {
        line.push_str(" · only the first ones");
    }
    let header = row()
        .w_full()
        .gap(10.0)
        .items_center()
        .child(text("Repository map").font(k.ty.body_medium).color(k.c.text_strong))
        .child(text(line).font(k.ty.small).color(k.c.text_muted).grow(1.0).truncate().shrink().min_w(0.0))
        .child(
            SegmentedControl::new(&["Activity", "Kind"], Some(usize::from(s.repo_map.color == ColorBy::Kind)))
                .label("Colour by")
                .fit()
                .on_pick(|s: &mut KrampstaApp, i: usize, _: &mut Tx| {
                    s.set_map_color(if i == 1 { ColorBy::Kind } else { ColorBy::Activity });
                })
                .build(k)
                .key(keys::REPO_MAP_COLOR),
        );
    let body = match &s.files.listing {
        Listing::Failed(why) => message(k, "Couldn't list the files", why),
        Listing::Ready if root.files == 0 => message(k, "No files", "This folder has no files to map."),
        Listing::Ready => area(root, &Paint { k, color: s.repo_map.color, marks: s.map_marks() }),
        Listing::Stale | Listing::Loading => {
            col().w_full().grow(1.0).items_center().justify_center().child(Spinner::new().build(k))
        }
    };
    col()
        .key(keys::REPO_MAP)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .px(24.0)
        .pt(20.0)
        .pb(24.0)
        .gap(14.0)
        .child(col().w_full().gap(8.0).child(header).child(legend(s.repo_map.color, k)))
        .child(body)
}

fn message(k: &Kit, title: &str, why: &str) -> El {
    let empty = Empty::new(&icons::FOLDER, title).large().mark_color(theme::accent(k.dark)).description(why).build(k);
    col().w_full().items_center().pt(100.0).child(empty)
}

/// The rectangles, laid out in the area's size on the last frame (none on the first).
fn area(root: &Node, paint: &Paint) -> El {
    let mut blocks = Vec::new();
    if let Some([w, h]) = rune::memo::layout_size(keys::REPO_MAP_AREA) {
        let mut budget = MAX_BLOCKS;
        place(root, [0.0, 0.0, w, h], paint, &mut budget, &mut blocks);
    }
    col().key(keys::REPO_MAP_AREA).w_full().grow(1.0).min_h(0.0).clip_rounded(4.0).children(blocks)
}

/// `node`'s children inside `rect`, then what each folder holds inside its own.
fn place(node: &Node, rect: [f32; 4], paint: &Paint, budget: &mut usize, out: &mut Vec<El>) {
    let sizes: Vec<u64> = node.children.iter().map(|c| c.size).collect();
    for (child, r) in node.children.iter().zip(squarify(&sizes, rect)) {
        if r[2] < 2.0 || r[3] < 2.0 || *budget == 0 {
            continue;
        }
        *budget -= 1;
        let opens = child.is_dir() && r[2] >= FOLDER_MIN[0] && r[3] >= FOLDER_MIN[1] && *budget > child.children.len();
        if opens {
            out.push(folder(child, r, paint.k));
            let inner = [r[0] + 2.0, r[1] + FOLDER_HEAD, r[2] - 4.0, r[3] - FOLDER_HEAD - 2.0];
            place(child, inner, paint, budget, out);
        } else {
            out.push(block(child, r, paint));
        }
    }
}

/// A folder big enough to show what it holds: a frame with its name on top.
fn folder(node: &Node, r: [f32; 4], k: &Kit) -> El {
    let help = format!("{}/ · {} files · {}", node.path, node.files, size_text(node.size));
    col()
        .key(keys::repo_map_block(&node.path))
        .absolute(r[0], r[1])
        .w(r[2])
        .h(r[3])
        .border(1.0, k.c.border_weak)
        .radius(3.0)
        .px(5.0)
        .help(help)
        .child(
            text(format!("{}/", node.name))
                .font(k.ty.text_xsmall)
                .color(k.c.text_muted)
                .h(FOLDER_HEAD)
                .truncate()
                .shrink()
                .min_w(0.0),
        )
}

/// A file, or a folder too small to open: one filled block.
fn block(node: &Node, r: [f32; 4], paint: &Paint) -> El {
    let k = paint.k;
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
        .absolute(r[0] + 0.5, r[1] + 0.5)
        .w((r[2] - 1.0).max(1.0))
        .h((r[3] - 1.0).max(1.0))
        .fill(fill)
        .radius(2.0)
        .hover(fill.mix(k.c.text_strong, 0.18))
        .help(help)
        .px(5.0)
        .py(3.0);
    if r[2] >= LABEL_MIN[0] && r[3] >= LABEL_MIN[1] {
        let name = if node.is_dir() { format!("{}/", node.name) } else { node.name.clone() };
        // Dark ink on a light fill (a bright mark, the light theme), light ink on a dark one.
        let ink = if fill.to_oklab()[0] > 0.62 { oklch(0.24, 0.0, 0.0) } else { oklch(0.94, 0.0, 0.0) };
        el = el.child(text(name).font(k.ty.text_xsmall).color(ink).truncate().shrink().min_w(0.0));
    }
    // What an agent reads right now: outlined.
    if mark.is_some_and(|m| m.now) { el.border(2.0, k.c.text_strong) } else { el }
}

/// What the rectangles are painted with: the kit, the colouring and the files' marks.
struct Paint<'a> {
    k: &'a Kit,
    color: ColorBy,
    marks: HashMap<&'a str, Mark>,
}

impl Paint<'_> {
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
fn activity_color(activity: Activity, k: &Kit) -> Color {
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
fn legend(color: ColorBy, k: &Kit) -> El {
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
            Activity::ALL.iter().map(|a| swatch(activity_color(*a, k), a.label())).chain([now]).collect()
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
