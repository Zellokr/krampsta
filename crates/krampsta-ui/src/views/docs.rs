//! The "Docs" view of the right panel: the project's Markdown documents as a tree (rune-kit's
//! `Tree`), and the one open drawn as Markdown, diagrams and images included, with a back button
//! in the header. What it does lives in `docs.rs`.

use rune::{El, ScrollSpec, Tx, col, text};
use rune_kit::markdown::MarkdownStyle;
use rune_kit::{Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Kit, Markdown, Tree, TreeItem};

use crate::components::empty::Empty;
use crate::components::icons;
use crate::docs::{Doc, Shown};
use crate::files::Listing;
use crate::keys;
use crate::state::KrampstaApp;

/// What the header says: the open document's path.
pub fn title(s: &KrampstaApp, k: &Kit) -> Option<El> {
    let Shown::Open { path, .. } = &s.docs.shown else { return None };
    Some(text(path.as_str()).font(k.ty.small).color(k.c.text_muted).shrink().truncate().key(keys::DOCS_TITLE))
}

/// The header's buttons: back to the list while a document is open, and refresh.
pub fn actions(s: &KrampstaApp, k: &Kit) -> El {
    let back = matches!(s.docs.shown, Shown::Open { .. }).then(|| {
        IconButton::new(&icons::ARROW_LEFT)
            .variant(IconButtonVariant::GhostMuted)
            .label("Back to the documents")
            .help("All documents")
            .on_press(|s: &mut KrampstaApp| s.close_doc())
            .build(k)
            .key(keys::DOCS_BACK)
    });
    let refresh = IconButton::new(&icons::REFRESH)
        .variant(IconButtonVariant::GhostMuted)
        .label("Read the documents again")
        .help("Refresh")
        .on_press(|s: &mut KrampstaApp| s.refresh_docs())
        .build(k)
        .key(keys::DOCS_REFRESH);
    rune::row().gap(4.0).items_center().children(back).child(refresh)
}

pub fn body(s: &KrampstaApp, k: &Kit) -> El {
    let state = |title: &str, description: &str| {
        let empty = Empty::new(&icons::DOCS, title).description(description).build(k);
        col().key(keys::DOCS_EMPTY).w_full().grow(1.0).min_h(0.0).px(24.0).justify_center().child(empty)
    };
    match &s.docs.shown {
        Shown::Open { doc: Doc::Loading, .. } => state("Reading the document…", "Markdown, with its diagrams."),
        Shown::Open { doc: Doc::Failed(why), .. } => state("The document can't be shown", why),
        Shown::Open { path, doc: Doc::Ready(md) } => document(s, path, md, k),
        Shown::List => match &s.files.listing {
            Listing::Failed(why) => state("The documents can't be listed", why),
            Listing::Stale | Listing::Loading if s.docs.model.is_empty() => {
                state("Listing the documents…", "The project's Markdown files.")
            }
            _ if s.docs.model.is_empty() => col()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .child(state("No documents", "The project holds no Markdown files (.md) Git doesn't ignore."))
                .child(c4(s, k)),
            _ => col()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .child(crate::views::skills::section(s, k))
                .child(list(s, k))
                .child(c4(s, k)),
        },
    }
}

fn list(s: &KrampstaApp, k: &Kit) -> El {
    let tree = Tree::new(|s: &KrampstaApp| &s.docs.model, |s: &mut KrampstaApp| &mut s.docs.model, |n| &n.name)
        .name("Project documents")
        .row(TreeItem::file)
        .on_open(|s: &mut KrampstaApp, id, _: &mut Tx| {
            if s.docs.model.get(id).is_some_and(|n| !n.dir) {
                s.open_doc(id);
            }
        })
        .build(s, k)
        .key(keys::DOCS_TREE)
        .grow(1.0)
        .min_h(0.0);
    col().w_full().grow(1.0).min_h(0.0).padding(8.0).child(tree)
}

/// Under the list: a button that opens a session where the agent writes the C4 architecture
/// document (`c4.rs`), or updates it, and which skill it follows.
fn c4(s: &KrampstaApp, k: &Kit) -> El {
    let (label, help) = if s.has_c4() {
        ("Update C4 architecture", "A new session where the agent brings the C4 document up to date with the code")
    } else {
        ("Generate C4 architecture", "A new session where the agent writes the C4 document from the code")
    };
    let button = Button::new(label)
        .icon(&icons::DOCS)
        .variant(ButtonVariant::Outline)
        .control_size(ControlSize::Small)
        .help(help)
        .on_press(|s: &mut KrampstaApp| s.write_c4())
        .build(k)
        .key(keys::DOCS_C4);
    let skill = match s.c4_skill() {
        Some(skill) => format!("With the project's {} skill · {}", skill.name, crate::c4::DOC),
        None => format!("With Krampsta's C4 skill · {}", crate::c4::DOC),
    };
    let note = text(skill).font(k.ty.small).color(k.c.text_faint).wrap().w_full().key(keys::DOCS_C4_SKILL);
    let rule = rune::el().w_full().h(1.0).fill(k.c.border_weak);
    col().w_full().child(rule).child(col().w_full().gap(6.0).padding(12.0).child(button).child(note))
}

fn document(s: &KrampstaApp, path: &str, md: &str, k: &Kit) -> El {
    // A diagram wider than the panel shrinks until it fits whole (20 pt of padding each side).
    let width = (s.changes.width() - 40.0).max(160.0);
    let style = MarkdownStyle::from_kit(k).diagram_max_width(width).diagram_min_scale(0.0);
    let mut body = Markdown::new(md.to_owned())
        .style(style)
        .selectable(true)
        .on_link_tx(|s: &mut KrampstaApp, url: &str, tx: &mut Tx| s.follow_doc_link(url, tx));
    if let Some(images) = s.doc_images() {
        body = body.images(images);
    }
    // Each document its own scroll: another one starts at its top (AGENTS.md, trampas).
    col().key(keys::doc(path)).w_full().grow(1.0).min_h(0.0).child(
        col()
            .key(keys::DOCS_BODY)
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec { stick_bottom: false })
            .child(col().w_full().px(20.0).py(16.0).child(body.build(k))),
    )
}
