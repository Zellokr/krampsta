//! The "Git" view of the right panel: what differs from the repository's last commit, as a
//! read-only diff (rune-kit's `DiffView`), with the files only named (binary or too big) under it.
//! What it does lives in `git.rs`.

use rune::{El, Tx, col, el, row, text};
use rune_kit::diff::DiffView;
use rune_kit::{
    Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Kit, Placement, SegmentedControl, Select,
    SelectAppearance, TextArea, TextInput,
};

use crate::components::empty::Empty;
use crate::components::icons;
use crate::files::Listing;
use crate::history::GitTab;
use crate::keys;
use crate::state::KrampstaApp;
use crate::views::history;

/// What the header says beside the switch: how many files, lines added and removed.
pub fn counts(s: &KrampstaApp, k: &Kit) -> Option<El> {
    if s.repo.tab == GitTab::History {
        let count = match s.history.log.commits.len() {
            0 => return None,
            1 => "1 commit".to_owned(),
            n if s.history.log.truncated => format!("last {n} commits"),
            n => format!("{n} commits"),
        };
        return Some(text(count).font(k.ty.small).color(k.c.text_muted));
    }
    let files = s.repo.diff.files();
    if files.is_empty() {
        return None;
    }
    let (adds, dels) = files.iter().fold((0, 0), |(a, d), f| (a + f.additions(), d + f.deletions()));
    let count = match files.len() {
        1 => "1 file".to_owned(),
        n => format!("{n} files"),
    };
    Some(
        row()
            .gap(10.0)
            .items_center()
            .child(text(count).font(k.ty.small).color(k.c.text_muted))
            .child(text(format!("+{adds}")).font(k.ty.small_medium).color(k.c.success.icon))
            .child(text(format!("−{dels}")).font(k.ty.small_medium).color(k.c.danger.icon)),
    )
}

/// The button that reads the repository again.
pub fn refresh(k: &Kit) -> El {
    IconButton::new(&icons::REFRESH)
        .variant(IconButtonVariant::GhostMuted)
        .label("Read the repository again")
        .help("Refresh")
        .on_press(|s: &mut KrampstaApp| match s.repo.tab {
            GitTab::Changes => s.refresh_repo(),
            GitTab::History => s.refresh_history(),
        })
        .build(k)
        .key(keys::GIT_REFRESH)
}

pub fn body(s: &KrampstaApp, k: &Kit, layer: &mut Vec<El>) -> El {
    let bar = branch_bar(s, k, layer);
    let part = col().w_full().grow(1.0).min_h(0.0).child(tabs(s, k)).children(bar);
    match s.repo.tab {
        GitTab::Changes => part.children(commit_box(s, k)).child(diff(s, k)),
        GitTab::History => part.child(history::body(s, k)),
    }
}

/// What the view shows: the uncommitted changes, or the history.
fn tabs(s: &KrampstaApp, k: &Kit) -> El {
    let index = match s.repo.tab {
        GitTab::Changes => 0,
        GitTab::History => 1,
    };
    let switch = SegmentedControl::new(&["Changes", "History"], Some(index))
        .label("Git view")
        .on_pick(|s: &mut KrampstaApp, i, _: &mut Tx| {
            s.show_git_tab(if i == 1 { GitTab::History } else { GitTab::Changes });
        })
        .build(k)
        .key(keys::GIT_TABS);
    row().w_full().px(12.0).pt(8.0).child(switch)
}

/// What differs from the last commit, or why nothing shows.
fn diff(s: &KrampstaApp, k: &Kit) -> El {
    let repo = &s.repo;
    let state = |title: &str, description: &str| {
        let empty = Empty::new(&icons::REVIEW, title).description(description).build(k);
        col().key(keys::GIT_EMPTY).w_full().grow(1.0).min_h(0.0).px(24.0).justify_center().child(empty)
    };
    let nothing = repo.diff.files().is_empty() && repo.skipped.is_empty();
    match &repo.listing {
        Listing::Failed(why) => return state("Git can't be read", why),
        Listing::Stale | Listing::Loading if nothing => {
            return state("Reading the repository…", "What differs from the last commit.");
        }
        _ if nothing => {
            return state("No uncommitted changes", "The folder holds what the last commit does.");
        }
        _ => {}
    }
    let mut part = col().w_full().grow(1.0).min_h(0.0);
    if !repo.diff.files().is_empty() {
        let diff = DiffView::new(|s: &KrampstaApp| &s.repo.diff, |s: &mut KrampstaApp| &mut s.repo.diff)
            .build(s, k)
            .key(keys::GIT_DIFF);
        part = part.child(diff);
    }
    if !repo.skipped.is_empty() || repo.truncated {
        let mut note = String::new();
        if !repo.skipped.is_empty() {
            note.push_str("Changed, not compared (binary or too big): ");
            note.push_str(&repo.skipped.join(", "));
            note.push('.');
        }
        if repo.truncated {
            if !note.is_empty() {
                note.push(' ');
            }
            note.push_str("More files changed than are shown.");
        }
        part = part.child(
            text(note)
                .font(k.ty.small)
                .color(k.c.text_muted)
                .wrap()
                .selectable(true)
                .padding(12.0)
                .key(keys::GIT_SKIPPED),
        );
        // The images among them open side by side, old against new.
        let images = repo.skipped.iter().enumerate().filter(|(_, p)| crate::shot_compare::comparable(p));
        let buttons: Vec<El> = images
            .map(|(i, path)| {
                let name = path.rsplit('/').next().unwrap_or(path);
                let path = path.clone();
                Button::new(format!("Compare {name}"))
                    .variant(ButtonVariant::GhostMuted)
                    .control_size(ControlSize::Small)
                    .help("The last commit's version and the folder's, side by side")
                    .on_press(move |s: &mut KrampstaApp| s.compare_versions(&path))
                    .build(k)
                    .key(keys::git_compare(i))
            })
            .collect();
        if !buttons.is_empty() {
            part = part.child(row().gap(6.0).px(8.0).pb(8.0).flex_wrap().children(buttons));
        }
    }
    part
}

/// Over the diff: the branch checked out, as a picker to check out another, and "Worktree",
/// which opens a field for a new branch to work on in a folder of its own. Nothing while the
/// repository can't be read (the body says why); why the branches can't, when only they fail.
/// In place of the branch picker: why the branches can't be read, and a way to try again. The
/// diff under it still shows.
fn branches_failed(why: &str, k: &Kit) -> El {
    let retry = Button::new("Retry")
        .icon(&icons::REFRESH)
        .variant(ButtonVariant::GhostMuted)
        .control_size(ControlSize::Small)
        .help("Read the branches again")
        .on_press(|s: &mut KrampstaApp| s.refresh_branches())
        .build(k)
        .key(keys::GIT_BRANCHES_RETRY);
    let said = text(format!("The branches can't be read: {why}"))
        .font(k.ty.small)
        .color(k.c.danger.icon)
        .wrap()
        .selectable(true)
        .grow(1.0)
        .key(keys::GIT_BRANCHES_FAILED);
    row().w_full().px(12.0).py(8.0).gap(8.0).items_center().child(said).child(retry)
}

fn branch_bar(s: &KrampstaApp, k: &Kit, layer: &mut Vec<El>) -> Option<El> {
    let branches = &s.repo.branches;
    if matches!(s.repo.listing, Listing::Failed(_)) {
        return None;
    }
    if let Listing::Failed(why) = &branches.listing {
        return Some(branches_failed(why, k));
    }
    // A branch checked out in another worktree can't be checked out here too.
    let options: Vec<&str> = branches.all.iter().filter(|b| !b.elsewhere).map(|b| b.name.as_str()).collect();
    let current = branches.switching.as_deref().or(branches.current());
    let placeholder = match branches.listing {
        Listing::Ready => "Detached HEAD",
        _ => "Reading branches…",
    };
    let picker = Select::new(keys::GIT_BRANCH, &options)
        .appearance(SelectAppearance::Field)
        .placement(Placement::BottomStart)
        .icon(&icons::BRANCH)
        .label("Branch")
        .placeholder(placeholder)
        .current(current)
        .open(branches.picking)
        .on_toggle(|s: &mut KrampstaApp| s.toggle_branch_picker())
        .on_close(|s: &mut KrampstaApp| s.repo.branches.picking = false)
        .on_choose(|s: &mut KrampstaApp, branch: &str, _: &mut Tx| s.switch_branch(branch))
        .build(k, layer);
    let open = s.worktree.name.is_some();
    let worktree = Button::new("Worktree")
        .icon(&icons::WORKTREE)
        .variant(if open { ButtonVariant::Neutral } else { ButtonVariant::GhostMuted })
        .control_size(ControlSize::Small)
        .help("Work on a new branch in a folder of its own, with its own session")
        .on_press(|s: &mut KrampstaApp| s.toggle_worktree_form())
        .build(k)
        .key(keys::GIT_WORKTREE);
    let mut bar = col().w_full().px(12.0).py(8.0).gap(8.0).child(
        row().w_full().gap(8.0).items_center().child(picker.shrink().min_w(0.0)).child(row().grow(1.0)).child(worktree),
    );
    if let Some(name) = &s.worktree.name {
        let making = s.worktree.making.is_some();
        let field = TextInput::new(name)
            .placeholder("new-branch-name")
            .label("The new branch's name")
            .width(None)
            .on_edit(|s: &mut KrampstaApp| s.worktree_name())
            .on_submit(|s: &mut KrampstaApp, _: &mut Tx| s.create_worktree())
            .on_key(|s: &mut KrampstaApp, ev, _: &mut Tx| {
                let escape = ev.key == rune::Key::Escape;
                if escape {
                    s.toggle_worktree_form();
                }
                escape
            })
            .build(k)
            .key(keys::GIT_WORKTREE_NAME);
        let create = Button::new(if making { "Creating…" } else { "Create" })
            .variant(if making { ButtonVariant::Loading } else { ButtonVariant::Submit })
            .control_size(ControlSize::Small)
            .disabled(making || name.text.trim().is_empty())
            .on_press(|s: &mut KrampstaApp| s.create_worktree())
            .build(k)
            .key(keys::GIT_WORKTREE_CREATE);
        let from = current.map_or_else(|| "what is checked out".to_owned(), |b| b.to_owned());
        let note = format!(
            "A new branch from {from}, checked out beside the repository, opens with a session of its own: \
             its agent never touches this folder's files."
        );
        bar = bar
            .child(row().w_full().gap(8.0).items_center().child(col().grow(1.0).min_w(0.0).child(field)).child(create))
            .child(text(note).font(k.ty.small).color(k.c.text_muted).wrap());
    }
    Some(bar.child(el().w_full().h(1.0).fill(k.c.border_weak).mt(0.0)))
}

/// Under the branch bar, while there is something to commit: the message (which the agent can
/// write from the diff) and Commit. After a commit, the line naming it. `commit.rs` does the rest.
fn commit_box(s: &KrampstaApp, k: &Kit) -> Option<El> {
    let repo = &s.repo;
    let form = &repo.commit;
    let changed = !repo.diff.files().is_empty() || !repo.skipped.is_empty();
    if matches!(repo.listing, Listing::Failed(_)) || !(changed || form.done.is_some() || form.is_committing()) {
        return None;
    }
    let mut part = col().w_full().px(12.0).py(8.0).gap(8.0);
    if changed || form.is_committing() {
        let writing = form.is_writing();
        let committing = form.is_committing();
        let message = TextArea::new(&form.message)
            .placeholder(if writing { "Krampsta is writing the message…" } else { "Commit message" })
            .label("Commit message")
            .width(None)
            .auto_grow(2, 8)
            .return_inserts_newline(true)
            .read_only(writing)
            .on_edit(|s: &mut KrampstaApp| s.commit_message())
            .on_submit(|s: &mut KrampstaApp, _: &mut Tx| s.commit_changes())
            .build(k)
            .key(keys::GIT_COMMIT_MESSAGE);
        let write = Button::new(if writing { "Stop writing" } else { "Write message" })
            .icon(if writing { &icons::STOP } else { &icons::PENCIL })
            .variant(ButtonVariant::GhostMuted)
            .control_size(ControlSize::Small)
            .help("Have the agent write the message from the diff, with the model picked in the composer")
            .disabled(committing)
            .on_press(|s: &mut KrampstaApp| s.write_commit_message())
            .build(k)
            .key(keys::GIT_COMMIT_WRITE);
        let commit = Button::new(if committing { "Committing…" } else { "Commit" })
            .icon(&icons::CHECK)
            .variant(if committing { ButtonVariant::Loading } else { ButtonVariant::Submit })
            .control_size(ControlSize::Small)
            .help(if cfg!(target_os = "macos") {
                "Commit every change shown (⌘Return)"
            } else {
                "Commit every change shown (Ctrl+Enter)"
            })
            .disabled(committing || writing || form.message.text.trim().is_empty())
            .on_press(|s: &mut KrampstaApp| s.commit_changes())
            .build(k)
            .key(keys::GIT_COMMIT);
        part = part
            .child(message)
            .child(row().w_full().gap(8.0).items_center().child(write).child(row().grow(1.0)).child(commit));
    }
    if let Some(done) = &form.done {
        part = part.child(
            row()
                .key(keys::GIT_COMMIT_DONE)
                .gap(6.0)
                .items_center()
                .child(text("Committed").font(k.ty.small_medium).color(k.c.success.icon))
                .child(text(done.clone()).font(k.ty.small).color(k.c.text_muted).truncate().shrink().min_w(0.0)),
        );
    }
    Some(part.child(el().w_full().h(1.0).fill(k.c.border_weak)))
}
