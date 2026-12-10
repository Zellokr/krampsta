//! The "Git" view's history: one row per commit, the graph drawn at its left (each row paints its
//! own piece: the lanes crossing it, the lines into and out of its commit, the commit's dot), its
//! subject with the branches and tags on it, and who made it and when. A commit opens on what it
//! changed, with a way back. State and layout come from `history.rs` and `graph.rs`.

use krampsta_agent::{Commit, RefKind};
use rune::Icon;
use rune::{Color, El, LineCap, Path, ScrollSpec, Shape, canvas_with, col, el, row, text};
use rune_kit::diff::DiffView;
use rune_kit::{Badge, BadgeVariant, Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Kit};

use crate::components::empty::Empty;
use crate::components::icons;
use crate::files::Listing;
use crate::git_actions::GitStep;
use crate::graph::GraphRow;
use crate::keys;
use crate::state::KrampstaApp;
use crate::views::terminal::srgb;

/// A row's height, in points: the graph's pieces meet at its edges.
const ROW: f32 = 46.0;
/// A lane's width, in points.
const LANE: f32 = 14.0;
/// Room left of the first lane.
const GRAPH_PAD: f32 = 10.0;

/// Lane colours, in turn (sRGB), readable on dark and light panels alike.
const LANE_COLORS: [u32; 6] = [0x4c8df6, 0xe5a50a, 0x2ec27e, 0xc061cb, 0xf66151, 0x33c7de];

pub fn body(s: &KrampstaApp, k: &Kit) -> El {
    let history = &s.history;
    if let Some(open) = &history.open
        && let Some(commit) = history.log.commits.get(open.index)
    {
        return opened(s, k, commit, open.index);
    }
    let bar = row()
        .w_full()
        .px(8.0)
        .py(6.0)
        .gap(2.0)
        .items_center()
        .child(action(s, k, ("Fetch", &icons::REFRESH, keys::HISTORY_FETCH), GitStep::Fetch))
        .child(action(s, k, ("Pull", &icons::ARROW_DOWN, keys::HISTORY_PULL), GitStep::Pull))
        .child(action(s, k, ("Push", &icons::ARROW_UP, keys::HISTORY_PUSH), GitStep::Push));
    col().w_full().grow(1.0).min_h(0.0).child(bar).children(said(s, k)).child(list(s, k))
}

/// A button for `step`: busy while it runs, and off while any action does.
fn action(s: &KrampstaApp, k: &Kit, (label, icon, key): (&str, &'static Icon, &str), step: GitStep) -> El {
    let acting = s.history.acting.map(|(_, running)| running);
    Button::new(label)
        .icon(icon)
        .variant(if acting == Some(step) { ButtonVariant::Loading } else { ButtonVariant::GhostMuted })
        .control_size(ControlSize::Small)
        .disabled(acting.is_some())
        .on_press(move |s: &mut KrampstaApp| s.ask_git(step))
        .build(k)
        .key(key)
}

/// What the last action did, or why it failed.
fn said(s: &KrampstaApp, k: &Kit) -> Option<El> {
    let (line, color) = match s.history.said.as_ref()? {
        Ok(done) if done.is_empty() => return None,
        Ok(done) => (done.as_str(), k.c.text_muted),
        Err(why) => (why.as_str(), k.c.danger.fg),
    };
    Some(
        text(line.to_owned())
            .font(k.ty.small)
            .color(color)
            .wrap()
            .selectable(true)
            .px(12.0)
            .pb(6.0)
            .key(keys::HISTORY_SAID),
    )
}

/// The commits, or why none show.
fn list(s: &KrampstaApp, k: &Kit) -> El {
    let history = &s.history;
    let state = |title: &str, description: &str| {
        let empty = Empty::new(&icons::BRANCH, title).description(description).build(k);
        col().key(keys::HISTORY_EMPTY).w_full().grow(1.0).min_h(0.0).px(24.0).justify_center().child(empty)
    };
    match &history.listing {
        Listing::Failed(why) => return state("Git can't be read", why),
        Listing::Stale | Listing::Loading if history.log.commits.is_empty() => {
            return state("Reading the history…", "The repository's commits, of every branch.");
        }
        _ if history.log.commits.is_empty() => return state("No commits yet", "The first commit shows here."),
        _ => {}
    }
    let lanes = history.lanes.max(1);
    let rows = history.log.commits.iter().zip(&history.rows).enumerate().map(|(i, (commit, graph))| {
        let when = history.when.get(i).map_or("", String::as_str);
        commit_row(k, commit, graph, lanes, when, i)
    });
    let mut list = col()
        .key(keys::HISTORY_LIST)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec { stick_bottom: false })
        .children(rows);
    if history.log.truncated {
        list = list.child(
            text(format!("Only the last {} commits show.", history.log.commits.len()))
                .font(k.ty.small)
                .color(k.c.text_muted)
                .padding(12.0),
        );
    }
    list
}

/// One commit's row: its piece of the graph, its subject and names, its author and age.
fn commit_row(k: &Kit, commit: &Commit, graph: &GraphRow, lanes: usize, when: &str, index: usize) -> El {
    let graph_w = GRAPH_PAD + lanes as f32 * LANE;
    let piece = graph.clone();
    let dot_ring = k.c.bg_base;
    let drawing = canvas_with(move |[_, h], _| draw(&piece, h, dot_ring)).w(graph_w).h(ROW);
    let names = commit.refs.iter().map(|r| {
        let variant = match r.kind {
            RefKind::Head => BadgeVariant::Accent,
            RefKind::Branch => BadgeVariant::Neutral,
            RefKind::Remote => BadgeVariant::Subtle,
            RefKind::Tag => BadgeVariant::Warning,
        };
        Badge::new(r.name.clone()).variant(variant).build(k)
    });
    let top = row()
        .w_full()
        .gap(6.0)
        .items_center()
        .children(names)
        .child(text(commit.subject.clone()).font(k.ty.ui).color(k.c.text_base).shrink().min_w(0.0).truncate());
    let meta = row()
        .w_full()
        .gap(6.0)
        .items_center()
        .child(text(commit.author.clone()).font(k.ty.small).color(k.c.text_muted).shrink().min_w(0.0).truncate())
        .child(text("·").font(k.ty.small).color(k.c.text_faint))
        .child(text(when.to_owned()).font(k.ty.small).color(k.c.text_muted))
        .child(text("·").font(k.ty.small).color(k.c.text_faint))
        .child(text(commit.short().to_owned()).font(k.ty.mono).color(k.c.text_faint));
    row()
        .key(keys::history_commit(index))
        .role("button")
        .label(commit.subject.clone())
        .w_full()
        .h(ROW)
        .pr(12.0)
        .gap(4.0)
        .items_center()
        .hover(k.c.hover)
        .on_press(move |s: &mut KrampstaApp| s.open_commit(index))
        .child(drawing)
        .child(col().grow(1.0).shrink().min_w(0.0).gap(2.0).child(top).child(meta))
}

/// A row's piece of the graph, `h` points tall.
fn draw(row: &GraphRow, h: f32, ring: Color) -> Shape {
    let x = |lane: usize| GRAPH_PAD + lane as f32 * LANE + LANE / 2.0;
    let color = |lane: usize| srgb(LANE_COLORS[lane % LANE_COLORS.len()]);
    let mid = h / 2.0;
    let width = 1.6;
    let mut shape = Shape::new();
    for &lane in &row.through {
        shape = shape.line([x(lane), 0.0], [x(lane), h], width, LineCap::Butt, color(lane));
    }
    // A line from (`from`, `y0`) to (`to`, `y1`), bending smoothly when it changes lane.
    let bend = |shape: Shape, from: usize, y0: f32, to: usize, y1: f32, c: Color| {
        if from == to {
            return shape.line([x(from), y0], [x(to), y1], width, LineCap::Butt, c);
        }
        let half = (y0 + y1) / 2.0;
        let path = Path::new().move_to([x(from), y0]).cubic_to([x(from), half], [x(to), half], [x(to), y1]);
        shape.stroke_path(&path, width, LineCap::Butt, c)
    };
    for &lane in &row.into {
        shape = bend(shape, lane, 0.0, row.lane, mid, color(lane));
    }
    for &lane in &row.out {
        shape = bend(shape, row.lane, mid, lane, h, color(lane));
    }
    let (cx, own) = (x(row.lane), color(row.lane));
    let r = if row.merge { 3.0 } else { 4.0 };
    shape = shape.rounded_rect([cx - r - 1.5, mid - r - 1.5, 2.0 * r + 3.0, 2.0 * r + 3.0], r + 1.5, ring);
    shape.rounded_rect([cx - r, mid - r, 2.0 * r, 2.0 * r], r, own)
}

/// A commit opened: back, what it is, and what it changed.
fn opened(s: &KrampstaApp, k: &Kit, commit: &Commit, index: usize) -> El {
    let history = &s.history;
    let back = IconButton::new(&icons::ARROW_LEFT)
        .variant(IconButtonVariant::GhostMuted)
        .label("Back to the history")
        .help("Back to the history")
        .on_press(|s: &mut KrampstaApp| s.close_commit())
        .build(k)
        .key(keys::HISTORY_BACK);
    let when = history.when.get(index).map_or("", String::as_str);
    let meta = format!("{} · {} · {}", commit.author, when, commit.short());
    let head = row().w_full().px(8.0).py(8.0).gap(6.0).items_start().child(back).child(
        col()
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .pt(4.0)
            .gap(4.0)
            .child(text(commit.subject.clone()).font(k.ty.ui_medium).color(k.c.text_base).wrap().selectable(true))
            .child(text(meta).font(k.ty.small).color(k.c.text_muted).wrap().selectable(true))
            .child(
                row()
                    .w_full()
                    .pt(4.0)
                    .gap(2.0)
                    .wrap()
                    .child(action(
                        s,
                        k,
                        ("Check out", &icons::ARROW_RIGHT, keys::HISTORY_CHECKOUT),
                        GitStep::Checkout(index),
                    ))
                    .child(action(
                        s,
                        k,
                        ("Cherry-pick", &icons::PLUS, keys::HISTORY_CHERRY_PICK),
                        GitStep::CherryPick(index),
                    ))
                    .child(action(s, k, ("Revert", &icons::UNDO, keys::HISTORY_REVERT), GitStep::Revert(index))),
            )
            .children(said(s, k)),
    );
    let open = history.open.as_ref();
    let listing = open.map_or(&Listing::Loading, |o| &o.listing);
    let changes = match listing {
        Listing::Failed(why) => note(k, why.clone()),
        Listing::Ready if history.diff.files().is_empty() && open.is_none_or(|o| o.skipped.is_empty()) => {
            note(k, "This commit changed no file's text.".to_owned())
        }
        Listing::Ready => {
            let diff = DiffView::new(|s: &KrampstaApp| &s.history.diff, |s: &mut KrampstaApp| &mut s.history.diff)
                .build(s, k)
                .key(keys::HISTORY_DIFF);
            let skipped = open.filter(|o| !o.skipped.is_empty() || o.truncated).map(|o| {
                let mut said = String::new();
                if !o.skipped.is_empty() {
                    said = format!("Changed, not compared (binary or too big): {}.", o.skipped.join(", "));
                }
                if o.truncated {
                    said.push_str(" More files changed than are shown.");
                }
                note(k, said.trim().to_owned())
            });
            col().w_full().grow(1.0).min_h(0.0).child(diff).children(skipped)
        }
        _ => note(k, "Reading what it changed…".to_owned()),
    };
    col().w_full().grow(1.0).min_h(0.0).child(head).child(el().w_full().h(1.0).fill(k.c.border_weak)).child(changes)
}

fn note(k: &Kit, said: String) -> El {
    text(said).font(k.ty.small).color(k.c.text_muted).wrap().padding(12.0)
}
