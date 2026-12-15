//! The right-hand panel: a header that switches between "Changes" (the diff to review,
//! `views/changes.rs`), "Git" (what differs from the last commit, `views/git.rs`), "Files" (the
//! project's files, `views/files.rs`), "Terminal" (the user's shells, `views/terminal.rs`) and
//! "Browser" (the agent's browser, live, `views/browser.rs`), "Skills" (the skills the selected
//! session's agent read, `views/skills.rs`), and the view chosen.

use rune::{El, Tx, col, el, row};
use rune_kit::{Kit, SegmentedControl};

use crate::components::icons;
use crate::files::Inspector;
use crate::keys;
use crate::state::KrampstaApp;
use crate::views::{browser, changes, files, git, skills, terminal};

pub fn view(s: &KrampstaApp, k: &Kit, layer: &mut Vec<El>) -> El {
    let index = match s.inspector {
        Inspector::Changes => 0,
        Inspector::Git => 1,
        Inspector::Files => 2,
        Inspector::Terminal => 3,
        Inspector::Browser => 4,
        Inspector::Skills => 5,
    };
    let tabs = SegmentedControl::icons_only(
        &[
            ("Changes", &icons::REVIEW),
            ("Git", &icons::BRANCH),
            ("Files", &icons::FOLDER),
            ("Terminal", &icons::TERMINAL),
            ("Browser", &icons::GLOBE),
            ("Skills", &icons::SKILL),
        ],
        Some(index),
    )
    .label("Right panel view")
    .on_pick(|s: &mut KrampstaApp, i, _: &mut Tx| {
        s.show_inspector(match i {
            1 => Inspector::Git,
            2 => Inspector::Files,
            3 => Inspector::Terminal,
            4 => Inspector::Browser,
            5 => Inspector::Skills,
            _ => Inspector::Changes,
        });
    })
    .build(k)
    .key(keys::INSPECTOR_TABS);
    // What the view says about itself (counts), and what it offers (refresh).
    let (info, action) = match s.inspector {
        Inspector::Changes => (changes::counts(s, k), None),
        Inspector::Git => (git::counts(s, k), Some(git::refresh(k))),
        Inspector::Files => (None, Some(files::refresh(k))),
        Inspector::Browser => (browser::title(s, k), None),
        Inspector::Terminal => (terminal::title(s, k), Some(terminal::new_button(k))),
        Inspector::Skills => (skills::title(s, k), Some(skills::actions(s, k))),
    };
    // In a narrow panel the counts give way (cut at the edge); the switch and the button don't.
    let info = info.map(|i| row().shrink().min_w(0.0).justify_end().clip_rounded(0.0).child(i));
    let header = row()
        .w_full()
        .h(44.0)
        .px(12.0)
        .gap(8.0)
        .items_center()
        .child(tabs)
        .child(row().grow(1.0))
        .children(info)
        .children(action);
    let body = match s.inspector {
        Inspector::Changes => changes::body(s, k),
        Inspector::Git => git::body(s, k, layer),
        Inspector::Files => files::body(s, k),
        Inspector::Browser => browser::body(s, k),
        Inspector::Terminal => terminal::body(s, k),
        Inspector::Skills => skills::body(s, k),
    };
    col()
        .key(keys::CHANGES)
        .role("region")
        .label(match s.inspector {
            Inspector::Changes => "Changes",
            Inspector::Git => "Git",
            Inspector::Files => "Files",
            Inspector::Browser => "Browser",
            Inspector::Terminal => "Terminal",
            Inspector::Skills => "Skills",
        })
        .w_full()
        .h_full()
        .min_h(0.0)
        .fill(k.c.bg_base)
        .child(header)
        .child(el().w_full().h(1.0).fill(k.c.border_weak))
        .child(body)
}
