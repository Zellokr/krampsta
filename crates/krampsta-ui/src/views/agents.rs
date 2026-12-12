//! The "Agents" view (`agents.rs`): a live card for each session that ran an agent since the
//! app opened, side by side, wrapping onto more rows as there are more. Each card says what its
//! agent does now, what it waits for, what it changed and how full its context is, and answers or
//! stops it without leaving the view.

use krampsta_agent::Decision;
use krampsta_core::Session;
use rune::{El, ScrollSpec, Tx, col, el, icon, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit, Progress, ScrollBar, ScrollBarStyle, Spinner, TextInput};

use crate::agents::{current_call, last_line, latest_change};
use crate::card_branch::Checkout;
use crate::components::empty::Empty;
use crate::components::tool_card::summary;
use crate::components::{icons, inline_diff, skills_menu};
use crate::keys;
use crate::state::KrampstaApp;
use crate::theme;

/// A card's width, in points: two fit beside each other in a laptop's conversation area.
const CARD_W: f32 = 340.0;

/// The most files a card lists, and the most lines of its last change it shows.
const FILES: usize = 4;
const DIFF_LINES: usize = 8;

pub fn view(s: &KrampstaApp, k: &Kit, layer: &mut Vec<El>) -> El {
    let shown = s.agent_sessions();
    let content = if shown.is_empty() {
        let empty = Empty::new(&icons::AGENTS, "No agents at work")
            .large()
            .mark_color(theme::accent(k.dark))
            .description("Every session that runs an agent while Krampsta is open shows here, live.")
            .build(k);
        col().key(keys::AGENTS_EMPTY).w_full().items_center().pt(120.0).child(empty)
    } else {
        let waiting = shown.iter().filter(|x| s.waits_for_you(x)).count();
        let working = shown.iter().filter(|x| x.status.is_running()).count();
        let mut line = format!("{working} at work");
        if waiting > 0 {
            line.push_str(&format!(" · {waiting} waiting for you"));
        }
        col()
            .w_full()
            .gap(16.0)
            .child(
                row()
                    .w_full()
                    .gap(10.0)
                    .items_center()
                    .child(text("Agents").font(k.ty.body_medium).color(k.c.text_strong))
                    .child(text(line).font(k.ty.small).color(k.c.text_muted).grow(1.0))
                    // Where they work in the project: the "Files" tree marks it.
                    .child(
                        Button::new("Files map")
                            .variant(ButtonVariant::Ghost)
                            .control_size(ControlSize::Small)
                            .on_press(|s: &mut KrampstaApp| s.show_inspector(crate::files::Inspector::Files))
                            .build(k)
                            .key(keys::AGENTS_MAP),
                    ),
            )
            .child(
                row()
                    .key(keys::AGENTS_GRID)
                    .w_full()
                    .gap(12.0)
                    .flex_wrap()
                    .items_start()
                    .children(shown.iter().map(|x| card(s, x, k, layer))),
            )
    };
    col()
        .key(keys::AGENTS)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec { stick_bottom: false })
        .scroll_edge_fade(12.0)
        .child(col().w_full().px(24.0).pt(20.0).pb(24.0).child(content))
        .scroll_bar_styled(ScrollBarStyle::from_kit(k).thumb(k.c.border_strong).thumb_hover(k.c.text_faint))
}

fn card(s: &KrampstaApp, x: &Session, k: &Kit, layer: &mut Vec<El>) -> El {
    let id = x.id;
    let asking = s.asking_in(x);
    let running = x.status.is_running();

    // What it is: its state, its title, and where it works.
    let mark = if asking.is_some() {
        icon(&icons::WARNING, 14.0).color(k.c.warning.icon)
    } else if running {
        Spinner::new().size(12.0).color(theme::accent(k.dark)).build(k)
    } else if matches!(x.status, krampsta_core::AgentStatus::Failed { .. }) {
        icon(&icons::CIRCLE_X, 14.0).color(k.c.danger.icon)
    } else {
        icon(&icons::CHECK, 14.0).color(k.c.icon_muted)
    };
    let state = match &x.status {
        _ if asking.is_some() => "Waiting for you",
        krampsta_core::AgentStatus::Running => "Working",
        krampsta_core::AgentStatus::Failed { .. } => "Failed",
        krampsta_core::AgentStatus::Cancelled => "Stopped",
        _ if s.waits_for_you(x) => "Your turn",
        _ => "Done",
    };
    let place = x.project.as_deref().map_or_else(|| "No project".to_owned(), |root| s.workspace_name(root));
    let mut line = row()
        .w_full()
        .gap(6.0)
        .items_center()
        .child(text(place).font(k.ty.small).color(k.c.text_muted).shrink().min_w(0.0).truncate());
    if let Some(root) = x.project.as_deref() {
        line = line.children(checkout(s, root, k).map(|c| c.key(keys::agent_branch(id))));
    }
    let line = line.child(text(format!("· {state}")).font(k.ty.small).color(k.c.text_muted));
    let head =
        col()
            .w_full()
            .gap(4.0)
            .child(row().w_full().gap(8.0).items_center().child(mark).child(
                text(x.title.clone()).font(k.ty.ui_medium).color(k.c.text_strong).shrink().min_w(0.0).truncate(),
            ))
            .child(line);

    let mut body = col().w_full().gap(10.0).child(head);

    // What it does now: the call it makes, or else the last thing it said.
    if let Some(call) = current_call(x).filter(|_| running) {
        let mut doing = row()
            .key(keys::agent_doing(id))
            .w_full()
            .gap(8.0)
            .items_center()
            .px(10.0)
            .py(7.0)
            .radius(k.radius.sm)
            .fill(k.c.layer_02)
            .child(icon(&icons::TOOL, 13.0).color(k.c.icon_muted))
            .child(text(call.name.clone()).font(k.ty.small_medium).color(k.c.text_base));
        if let Some(about) = summary(&call.arguments) {
            doing = doing.child(text(about).font(k.ty.mono).color(k.c.text_muted).shrink().min_w(0.0).truncate());
        }
        body = body.child(doing);
    } else if let Some(said) = last_line(x) {
        body = body.child(text(said.to_owned()).font(k.ty.small).color(k.c.text_base).truncate());
    }

    // What it waits for, answered here.
    if let Some(a) = asking {
        let what = text(a.what.clone()).font(k.ty.mono).color(k.c.text_base).truncate();
        let answer = |label: &str, variant, decision, key: String| {
            Button::new(label)
                .variant(variant)
                .control_size(ControlSize::Small)
                .on_press(move |s: &mut KrampstaApp| s.answer_in(id, decision))
                .build(k)
                .key(key)
        };
        body = body.child(
            col()
                .w_full()
                .gap(8.0)
                .px(10.0)
                .py(8.0)
                .radius(k.radius.sm)
                .fill(k.c.warning.bg)
                .child(
                    text(if crate::approvals::runs_commands(&a.tool) { "Wants to run" } else { "Wants to use a tool" })
                        .font(k.ty.small)
                        .color(k.c.text_muted),
                )
                .child(what)
                .child(
                    row()
                        .gap(6.0)
                        .child(answer("Allow once", ButtonVariant::Contrast, Decision::Once, keys::agent_allow(id)))
                        .child(answer("Deny", ButtonVariant::Outline, Decision::Deny, keys::agent_deny(id))),
                ),
        );
    }

    // What it changed, and how full its context is.
    let (adds, dels, files) = s.views.get(&id).map_or((0, 0, 0), |v| {
        let (a, d) = v.touched.totals();
        (a, d, v.touched.files.len())
    });
    let changes = if files == 0 {
        text("No changes yet").font(k.ty.small).color(k.c.text_faint)
    } else {
        let noun = if files == 1 { "file" } else { "files" };
        row()
            .gap(6.0)
            .items_center()
            .child(text(format!("+{adds}")).font(k.ty.small).color(k.c.success.icon))
            .child(text(format!("−{dels}")).font(k.ty.small).color(k.c.danger.icon))
            .child(text(format!("in {files} {noun}")).font(k.ty.small).color(k.c.text_muted))
    };
    // The files it touched, by path, and below them the last change itself.
    let files_list = s.views.get(&id).map_or(&[][..], |v| v.touched.files.as_slice());
    let used = s.context_use(id).used;
    let context =
        row().gap(8.0).items_center().child(col().w(64.0).child(Progress::new(Some(used.min(1.0))).build(k))).child(
            text(crate::components::context_menu::percent(used))
                .font(k.ty.small)
                .color(if used >= crate::context::auto_at() { k.c.warning.icon } else { k.c.text_muted }),
        );
    body = body.child(row().w_full().justify_between().items_center().child(changes).child(context));
    if !files_list.is_empty() {
        body = body.child(touched_list(files_list, k).key(keys::agent_files(id)));
    }
    if let Some(diff) = latest_change(s, x) {
        body = body.child(col().key(keys::agent_diff(id)).w_full().child(inline_diff::view_lines(diff, DIFF_LINES, k)));
    }

    // Something to say to it, without leaving the view: now while it works, else as its next
    // message.
    let field = TextInput::new(s.views.get(&id).map_or(&s.blank_draft, |v| &v.card_draft))
        .placeholder(if running { "Tell it something now…" } else { "Reply…" })
        .label(format!("Message for {}", x.title))
        .width(None)
        .on_edit(move |s: &mut KrampstaApp| &mut s.view_mut(id).card_draft)
        .on_submit(move |s: &mut KrampstaApp, _: &mut Tx| s.send_from_card(id))
        .build(k)
        .key(keys::agent_field(id));
    body = body.child(field);
    let (steering, queued) = (s.steering(id).len(), s.queued(id).len());
    let waiting = if steering > 0 {
        Some("Sent: it reads it before its next step".to_owned())
    } else if queued > 0 {
        Some(format!("{queued} waiting until it finishes"))
    } else {
        None
    };
    if let Some(line) = waiting {
        body = body.child(text(line).font(k.ty.small).color(k.c.text_muted).key(keys::agent_sent(id)));
    }
    if let Some((_, why)) = s.agents.problem.as_ref().filter(|(who, _)| *who == id) {
        body = body.child(text(why.clone()).font(k.ty.small).color(k.c.danger.icon).wrap());
    }

    // The skills it read; into the conversation, or stop it.
    let skills = skills_menu::card_chip(s, id, k, layer);
    let mut actions = row().w_full().gap(6.0).items_center().child(skills).child(el().grow(1.0)).child(
        Button::new("Open")
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Small)
            .on_press(move |s: &mut KrampstaApp| s.open_agent(id))
            .build(k)
            .key(keys::agent_open(id)),
    );
    if running {
        actions = actions.child(
            Button::new("Stop")
                .variant(ButtonVariant::Outline)
                .control_size(ControlSize::Small)
                .on_press(move |s: &mut KrampstaApp| {
                    s.stop_agent(id);
                })
                .build(k)
                .key(keys::agent_stop(id)),
        );
    }
    body = body.child(actions);

    let border = if asking.is_some() { k.c.warning.border } else { k.c.border_base };
    let card = col()
        .key(keys::agent_card(id))
        .role("group")
        .label(x.title.clone())
        .w(CARD_W)
        .padding(14.0)
        .radius(k.radius.lg)
        .fill(k.c.layer_01)
        .border(1.0, border)
        .child(body);
    // Where the shortcut to the next waiting agent landed.
    if s.agents.jumped == Some(id) { card.outline(2.0, 2.0, k.c.border_focus) } else { card }
}

/// What `root` has checked out, after its workspace's name: the branch, with the worktree icon
/// in a worktree Krampsta made. Nothing until Git answered, or outside a repository.
fn checkout(s: &KrampstaApp, root: &std::path::Path, k: &Kit) -> Option<El> {
    let worktree = KrampstaApp::is_worktree_folder(root);
    let (name, help) = match s.agents.checkouts.of(root)? {
        Checkout::Branch(b) if worktree => (b.clone(), format!("In a worktree of its own, on the branch {b}")),
        Checkout::Branch(b) => (b.clone(), format!("On the branch {b}")),
        Checkout::Detached => ("detached".to_owned(), "On a commit, not a branch (detached HEAD)".to_owned()),
    };
    let glyph = if worktree { &icons::WORKTREE } else { &icons::BRANCH };
    Some(
        row()
            .gap(4.0)
            .items_center()
            .shrink()
            .min_w(0.0)
            .label(help.clone())
            .help(help)
            .child(icon(glyph, 12.0).color(k.c.icon_muted))
            .child(text(name).font(k.ty.small).color(k.c.text_base).shrink().min_w(0.0).truncate()),
    )
}

/// The files an agent touched: each with the lines it added and removed, a dot on those still
/// waiting for review, and how many more past [`FILES`].
fn touched_list(files: &[crate::touched::TouchedFile], k: &Kit) -> El {
    let rows = files.iter().take(FILES).map(|f| {
        let mut name = row()
            .gap(6.0)
            .items_center()
            .shrink()
            .min_w(0.0)
            .child(icon(&icons::FILE, 12.0).color(k.c.icon_muted))
            .child(text(f.path.clone()).font(k.ty.small).color(k.c.text_base).shrink().min_w(0.0).truncate());
        if f.pending {
            name = name.child(rune::el().size(6.0, 6.0).radius(3.0).fill(k.c.warning.icon).help("Waiting for review"));
        }
        row().w_full().gap(8.0).items_center().justify_between().child(name).child(
            row()
                .gap(4.0)
                .child(text(format!("+{}", f.adds)).font(k.ty.small).color(k.c.success.icon))
                .child(text(format!("−{}", f.dels)).font(k.ty.small).color(k.c.danger.icon)),
        )
    });
    let mut list = col().w_full().gap(4.0).children(rows);
    if files.len() > FILES {
        let more = files.len() - FILES;
        list = list.child(
            text(format!("{more} more file{}", if more == 1 { "" } else { "s" }))
                .font(k.ty.small)
                .color(k.c.text_faint),
        );
    }
    list
}
