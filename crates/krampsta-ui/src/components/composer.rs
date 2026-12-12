//! The composer: a growing text area with a send (or stop) button, and under it a hint line
//! and the provider and model pickers. Pasted images attach to the draft, numbered when there are several (`images.rs`); a long pasted text folds into a chip (`pastes.rs`).

use krampsta_agent::MOCK_PROVIDER;
use krampsta_core::SessionId;
use rune::{Align, El, KeyEvent, Side, TextStyle, Tx, col, el, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Kit, Switch};

use crate::components::engine_picker::{self, Place};
use crate::components::{icons, status};
use crate::state::KrampstaApp;
use crate::{keys, queue};

/// The longest side of the attached image's preview, in points.
const PREVIEW: f32 = 96.0;

pub fn view(s: &KrampstaApp, session: SessionId, running: bool, k: &Kit, layer: &mut Vec<El>) -> El {
    let draft = s.draft_of(session);
    let view = s.views.get(&session);
    let attachments = view.map_or(&[][..], |v| v.attachments.as_slice());
    let attaching = view.map_or(0, |v| v.attaching);
    // rune-kit's TextArea has no paste hook, so the field is the plain input inside the same
    // frame `TextArea` draws (`rune-kit/src/text_input.rs`).
    // The line height TextArea gives its text.
    let style = TextStyle { line_height: (13.0f32 * 1.35 * 2.0).round() / 2.0, ..k.ty.ui };
    let input = rune::text_input(draft, style)
        .key(keys::COMPOSER)
        .w_full()
        .label("Message")
        .color(k.c.text_base)
        .caret(k.c.text_base, k.selection())
        .placeholder("Ask Krampsta to explore, explain or change your code…", k.c.text_faint)
        // The system's spell checker marks a misspelled word once the caret leaves it.
        .spellcheck(true)
        .on_input_paste(move |s: &mut KrampstaApp, clipboard, _| {
            let Some(image) = clipboard.image() else {
                // A long paste folds into a chip instead of filling the field (`pastes.rs`).
                if !crate::pastes::folds(clipboard.text()) {
                    return false;
                }
                s.focus_session(session);
                s.fold_paste(session, clipboard.text());
                return true;
            };
            s.focus_session(session);
            s.attach_image(session, image.clone());
            // Text copied along with the image still pastes.
            !clipboard.text().trim().is_empty()
        })
        .on_edit(move |s: &mut KrampstaApp| &mut s.view_mut(session).draft)
        // ↑/↓ bring back earlier prompts (`recall.rs`); Escape twice stops a running agent (`queue.rs`).
        .on_input_key(move |s: &mut KrampstaApp, ev: &KeyEvent, tx: &mut Tx| s.composer_key(session, ev, tx))
        // Typing or sending in a pane makes its session the active one, so the send goes there.
        .on_input_change(move |s: &mut KrampstaApp, _: &mut Tx| {
            s.focus_session(session);
            s.notice = None;
            // An `@word` at the caret offers the project's files (`mentions.rs`).
            s.update_mention(session);
            // A `/word` that starts the draft offers commands and skills (`slash.rs`).
            s.update_slash(session);
        })
        .on_submit(move |s: &mut KrampstaApp, _: &mut Tx| {
            s.focus_session(session);
            s.submit();
        });
    let mut field = col()
        .role("textbox")
        // Files dropped here: an image is attached, project files are mentioned (`drop.rs`).
        .on_drop_files(move |s: &mut KrampstaApp, paths: &[std::path::PathBuf], _: &mut Tx| {
            s.drop_files(session, paths)
        })
        .w_full()
        .padding(8.0)
        .gap(8.0)
        .radius(k.radius.md)
        .fill(k.c.bg_base)
        .token_motion(k.motion.control)
        .child(rune::auto_grow(input, 2, 10));
    if draft.focused {
        field = field.outline(1.0, -1.0, k.c.border_focus);
    } else {
        for shadow in k.shadow_layers(k.elevation.input()) {
            field = field.box_shadow(shadow);
        }
        field = field.hover(k.c.hover);
    }
    let pasted = s.pasted(session);
    if !pasted.is_empty() {
        field =
            field.child(row().gap(6.0).wrap().children(pasted.iter().enumerate().map(|(i, p)| chip(p, i, session, k))));
    }
    if !attachments.is_empty() {
        let numbered = attachments.len() > 1;
        let previews = attachments.iter().enumerate().map(|(i, image)| attached(&image.thumb, i, numbered, session, k));
        field = field.child(row().gap(10.0).wrap().children(previews));
    }
    if attaching > 0 {
        let reading = if attaching == 1 {
            "Reading the attachment…".to_owned()
        } else {
            format!("Reading {attaching} attachments…")
        };
        field = field.child(text(reading).font(k.ty.small).color(k.c.text_faint));
    }

    let action = if running {
        IconButton::new(&icons::STOP)
            .variant(IconButtonVariant::Neutral)
            .label("Stop the agent")
            .help("Stop")
            .on_press(move |s: &mut KrampstaApp| {
                s.focus_session(session);
                s.cancel();
            })
            .build(k)
            .key(keys::STOP)
    } else {
        IconButton::new(&icons::ARROW_UP)
            .variant(IconButtonVariant::Submit)
            .label("Send message")
            .help("Send (Enter)")
            .disabled(attaching > 0 || (draft.text.trim().is_empty() && attachments.is_empty() && pasted.is_empty()))
            .on_press(move |s: &mut KrampstaApp| {
                s.focus_session(session);
                s.submit();
            })
            .build(k)
            .key(keys::SEND)
    };
    // Why a send failed, else why the selection can't run, else how to use the composer.
    // The notice is about the active session: only its pane shows it.
    let notice = s.notice.as_ref().filter(|_| session == s.selected);
    let yolo = s.is_yolo(session);
    let failed = notice.is_some();
    let wraps = !failed && !(running && s.stop_armed(session)) && s.not_summarized(session).is_some();
    let at = s.engines_of(session);
    let choice = s.choice(&at);
    let hint = match (notice, &choice.warning()) {
        (Some(n), _) => text(n.clone()).font(k.ty.small).color(k.c.danger.icon),
        (None, _) if running && s.stop_armed(session) => {
            text(queue::STOP_HINT).font(k.ty.small).color(k.c.warning.icon)
        }
        (None, _) if let Some(why) = s.not_summarized(session) => {
            text(not_summarized_hint(why)).font(k.ty.small).color(k.c.warning.icon)
        }
        (None, _) if draft.focused && s.mention(session).is_some_and(|m| !m.matches.is_empty()) => {
            text("↑↓ to choose · Enter or Tab to mention the file · Esc to close")
                .font(k.ty.small)
                .color(k.c.text_faint)
        }
        (None, _) if yolo => text(YOLO_HINT).font(k.ty.small).color(k.c.warning.icon),
        (None, _) if running => text(queue::RUNNING_HINT).font(k.ty.small).color(k.c.text_faint),
        (None, Some(p)) => text(p.clone()).font(k.ty.small).color(k.c.warning.icon),
        (None, None) if choice.selection.provider == MOCK_PROVIDER => {
            text("Enter to send · Shift+Enter for a new line · /fail simulates an error")
                .font(k.ty.small)
                .color(k.c.text_faint)
        }
        (None, None) => text("Enter to send · Shift+Enter for a new line").font(k.ty.small).color(k.c.text_faint),
    };
    mentions(s, session, k, layer);
    slash_list(s, session, k, layer);
    // The pickers keep their width; the hint gives way (and truncates) instead.
    let mut pickers = row()
        .gap(2.0)
        .items_center()
        .child(engine_picker::provider(s, k, layer, Place::Composer, &at))
        .child(engine_picker::model(s, k, layer, Place::Composer, &at));
    if choice.takes_effort() {
        pickers = pickers.child(engine_picker::effort(s, k, layer, Place::Composer, &at));
    }
    // Pickers above the field, on the right; the hint under it.
    col()
        .key(keys::composer_field(session))
        .w_full()
        .max_w(s.chat_width.column())
        .gap(8.0)
        .child(
            row()
                .w_full()
                .gap(12.0)
                .items_center()
                .child(yolo_switch(session, yolo, k))
                .children(crate::components::context_menu::chip(s, session, k, layer))
                .children(crate::components::skills_menu::chip(s, session, k, layer))
                .children(crate::components::timeline::chip(s, session, k, layer))
                .child(el().grow(1.0))
                .child(pickers),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .items_end()
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(6.0)
                        .children(crate::views::machines::remote_strip(s, session, k))
                        .children(touched(s, session, k))
                        .children(queued(s, session, k))
                        .child(field),
                )
                .child(row().gap(2.0).items_end().child(attach_button(session, k)).child(action)),
        )
        .child(
            row()
                .w_full()
                .gap(12.0)
                .items_center()
                // A hint that must be read whole (the oldest turns left out) wraps, and so does an error, up
                // to a few lines (Git's can be long); the rest truncate.
                .child(if failed {
                    hint.key(keys::COMPOSER_HINT).wrap().max_lines(4).shrink().min_w(0.0)
                } else if wraps {
                    hint.key(keys::COMPOSER_HINT).wrap().shrink().min_w(0.0)
                } else {
                    hint.key(keys::COMPOSER_HINT).truncate().shrink().min_w(0.0)
                })
                .child(el().grow(1.0))
                // What the session has used (and cost), out of the toolbar the tabs need.
                .children(s.session(session).and_then(|x| status::usage(x.usage, s.cost(x), k)))
                // And how much of the plan is left (ChatGPT's windows), under the pickers.
                .children(crate::components::limits_chip::chip(s, k)),
        )
}

/// One line of the queue: what it is, and the message cut to a line.
fn queue_line(label: &str, message: &str, k: &Kit) -> El {
    row()
        .w_full()
        .gap(6.0)
        .items_center()
        .px(8.0)
        .radius(k.radius.sm)
        .fill(k.c.bg_base)
        .child(text(label.to_owned()).font(k.ty.small).color(k.c.text_faint))
        // One line: a long or multi-line message is cut, as the sidebar's previews are.
        .child(text(message.replace('\n', " ")).font(k.ty.small).color(k.c.text_base).truncate().shrink().min_w(0.0))
        .child(el().grow(1.0))
}

/// The messages sent to the agent that it hasn't read yet, then those waiting for the run to
/// end, each with buttons that send it now or take it out.
fn queued(s: &KrampstaApp, session: SessionId, k: &Kit) -> Option<El> {
    let (sent, messages) = (s.steering(session), s.queued(session));
    if messages.is_empty() && sent.is_empty() {
        return None;
    }
    let sent = sent.iter().enumerate().map(|(i, message)| {
        queue_line("Sent", message, k)
            .key(keys::steering(i))
            .help("The agent reads it before its next step")
            .child(text("before the next step").font(k.ty.small).color(k.c.text_faint))
            .h(28.0)
    });
    let rows = messages.iter().enumerate().map(|(i, message)| {
        queue_line("Queued", message, k)
            .key(keys::queued(i))
            .child(
                IconButton::new(&icons::ARROW_UP)
                    .variant(IconButtonVariant::GhostMuted)
                    .label("Send the queued message now")
                    .help("Send now: the agent reads it before its next step (Ctrl+Enter)")
                    .on_press(move |s: &mut KrampstaApp| s.steer_queued(session, i))
                    .build(k)
                    .key(keys::queued_steer(i)),
            )
            .child(
                IconButton::new(&icons::XMARK)
                    .variant(IconButtonVariant::GhostMuted)
                    .label("Remove the queued message")
                    .help("Don't send")
                    .on_press(move |s: &mut KrampstaApp| s.unqueue(session, i))
                    .build(k)
                    .key(keys::queued_remove(i)),
            )
    });
    Some(col().key(keys::COMPOSER_QUEUE).w_full().gap(4.0).children(sent.chain(rows)))
}

/// Under the field once the conversation couldn't be summed up, until the next run starts: that
/// old turns were left out only when they were.
pub fn not_summarized_hint(n: &crate::session_view::NotSummarized) -> String {
    let why = &n.why;
    if n.trimmed {
        format!(
            "The model may not see this conversation's oldest turns: it couldn't be summed up. /compact tries again. \
             ({why})"
        )
    } else {
        format!(
            "The conversation couldn't be summed up. Nothing is left out yet, but it is near the model's limit. \
             /compact tries again. ({why})"
        )
    }
}

/// Under the field while the session is in yolo mode.
pub const YOLO_HINT: &str = "Yolo mode: tools run and edits are written without asking";

/// Yolo mode for this session (`yolo.rs`), left of the pickers.
fn yolo_switch(session: SessionId, on: bool, k: &Kit) -> El {
    Switch::new(on)
        .label("Yolo")
        .on_toggle(move |s: &mut KrampstaApp| s.toggle_yolo(session))
        .build(k)
        .key(keys::COMPOSER_YOLO)
}

/// The attached image's preview, with a button that removes it.
/// A long paste folded into a chip: pressing it puts the text in the field, its × drops it.
fn chip(paste: &crate::pastes::Paste, index: usize, session: SessionId, k: &Kit) -> El {
    let unfold = Button::new(crate::pastes::label(paste))
        .icon(&icons::FILE)
        .variant(ButtonVariant::Outline)
        .control_size(ControlSize::Small)
        .help(if paste.file.is_some() { "Show the file in the field" } else { "Show the pasted text in the field" })
        .on_press(move |s: &mut KrampstaApp| s.unfold_paste(session, index))
        .build(k)
        .key(keys::composer_paste(index));
    let remove = IconButton::new(&icons::XMARK)
        .variant(IconButtonVariant::GhostMuted)
        .control_size(ControlSize::Small)
        .label(if paste.file.is_some() { "Remove the attached file" } else { "Remove the pasted text" })
        .help("Remove")
        .on_press(move |s: &mut KrampstaApp| s.remove_paste(session, index))
        .build(k)
        .key(keys::composer_paste_remove(index));
    row().gap(2.0).items_center().child(unfold).child(remove)
}

/// The +: picks files to attach, as dropping them does (`attach.rs`).
fn attach_button(session: SessionId, k: &Kit) -> El {
    IconButton::new(&icons::PLUS)
        .variant(IconButtonVariant::GhostMuted)
        .label("Attach files")
        .help("Attach files: images, or any text file by its path")
        .on_press(move |s: &mut KrampstaApp, tx: &mut Tx| {
            s.focus_session(session);
            s.pick_attachments(session, tx);
        })
        .build(k)
        .key(keys::COMPOSER_ATTACH)
}

/// One of the draft's images: its preview, its number when there are several (the text can
/// name it, "#2"), and a button that takes it off.
fn attached(thumb: &rune::Pixels, index: usize, numbered: bool, session: SessionId, k: &Kit) -> El {
    let (width, height) = thumb.size();
    // Shrunk to the preview's size, never enlarged.
    let scale = (PREVIEW / width.max(height).max(1) as f32).min(1.0);
    let name = if numbered { format!("Image #{}", index + 1) } else { "Attached image".to_owned() };
    let mut side = col().gap(2.0).items_center();
    if numbered {
        side = side.child(text(format!("#{}", index + 1)).font(k.ty.small).color(k.c.text_muted));
    }
    let remove = IconButton::new(&icons::XMARK)
        .variant(IconButtonVariant::GhostMuted)
        .label(format!("Remove {}", if numbered { name.as_str() } else { "the attached image" }))
        .help("Remove image")
        .on_press(move |s: &mut KrampstaApp| {
            s.focus_session(session);
            s.remove_attachment(session, index);
        })
        .build(k)
        .key(keys::composer_image_remove(index));
    row()
        .gap(4.0)
        .items_start()
        .child(
            el().key(keys::composer_image(index))
                .role("img")
                .label(name)
                .size(width as f32 * scale, height as f32 * scale)
                .radius(k.radius.sm)
                .clip_rounded(k.radius.sm)
                .pixels(thumb),
        )
        .child(side.child(remove))
}

/// The files an `@word` at the caret matches, in a list over the composer (`mentions.rs`).
fn mentions(s: &KrampstaApp, session: SessionId, k: &Kit, layer: &mut Vec<El>) {
    let Some(mention) = s.mention(session) else { return };
    let draft = s.draft_of(session);
    // Edits the list doesn't hear about (a send, a recalled prompt) leave it out of date.
    let (start, caret) = draft.range();
    let current =
        start == caret && crate::mentions::token(&draft.text, caret) == Some((mention.at, mention.query.as_str()));
    if !draft.focused || !current {
        return;
    }
    let rows = mention.matches.iter().enumerate().map(|(i, path)| {
        let (folder, name) = path.rsplit_once('/').map_or(("", path.as_str()), |(f, n)| (f, n));
        let line = row()
            .key(keys::mention(i))
            .role("option")
            .label(path.clone())
            .w_full()
            .px(8.0)
            .py(5.0)
            .gap(8.0)
            .items_center()
            .radius(k.radius.sm)
            .hover(k.c.hover)
            .on_press(move |s: &mut KrampstaApp| s.pick_mention(session, i))
            .child(text(name.to_owned()).font(k.ty.ui).color(k.c.text_base))
            .child(text(folder.to_owned()).font(k.ty.small).color(k.c.text_faint).truncate().shrink().min_w(0.0));
        if i == mention.active { line.fill(k.c.layer_02) } else { line }
    });
    let empty = match &s.files.listing {
        _ if !mention.matches.is_empty() => None,
        crate::files::Listing::Ready => Some(format!("No file matches “{}”", mention.query)),
        crate::files::Listing::Failed(why) => Some(format!("Couldn't list the files: {why}")),
        _ => Some("Reading the project's files…".to_owned()),
    };
    let card = col()
        .key(keys::MENTIONS)
        .role("listbox")
        .label("Files to mention")
        .w(420.0)
        .padding(4.0)
        .gap(2.0)
        .radius(k.radius.md)
        .fill(k.c.layer_01)
        .border(1.0, k.c.border_base)
        .children(rows)
        .children(empty.map(|t| text(t).font(k.ty.small).color(k.c.text_faint).px(8.0).py(6.0)));
    let card = k.elevate(card, &k.elevation.md);
    layer.push(card.anchored(keys::composer_field(session), Side::Top, Align::Start, 6.0));
}

/// The files the session changed, over the composer (`touched.rs`): a line with how many and
/// the lines added and removed, which unfolds into one row per file; pressing a row shows its diff.
fn touched(s: &KrampstaApp, session: SessionId, k: &Kit) -> Option<El> {
    let list = &s.views.get(&session)?.touched;
    if list.files.is_empty() {
        return None;
    }
    let (adds, dels) = list.totals();
    let count = match list.files.len() {
        1 => "1 file changed".to_owned(),
        n => format!("{n} files changed"),
    };
    let counts = |adds: usize, dels: usize| {
        row()
            .gap(6.0)
            .child(text(format!("+{adds}")).font(k.ty.small_medium).color(k.c.success.icon))
            .child(text(format!("−{dels}")).font(k.ty.small_medium).color(k.c.danger.icon))
    };
    let waiting = list.files.iter().filter(|f| f.pending).count();
    let mut line = row()
        .key(keys::TOUCHED_TOGGLE)
        .role("button")
        .label(if list.open { format!("Hide the {count}") } else { format!("Show the {count}") })
        .w_full()
        .px(8.0)
        .py(5.0)
        .gap(8.0)
        .items_center()
        .radius(k.radius.sm)
        .hover(k.c.hover)
        .on_press(move |s: &mut KrampstaApp| s.toggle_touched(session))
        .child(
            rune::icon(if list.open { &icons::CHEVRON_DOWN } else { &icons::CHEVRON_RIGHT }, 14.0)
                .color(k.c.text_faint),
        )
        .child(text(count).font(k.ty.small_medium).color(k.c.text_muted))
        .child(counts(adds, dels));
    if waiting > 0 {
        line = line.child(text(format!("· {waiting} to review")).font(k.ty.small).color(k.c.warning.icon));
    }
    let mut part = col().key(keys::TOUCHED).w_full().gap(2.0).child(line);
    if list.open {
        let rows = list.files.iter().enumerate().map(|(i, f)| {
            let path = f.path.clone();
            let (folder, name) = f.path.rsplit_once('/').map_or(("", f.path.as_str()), |(d, n)| (d, n));
            let mut file = row()
                .key(keys::touched_file(i))
                .role("button")
                .label(format!("Show the diff of {}", f.path))
                .w_full()
                .pl(30.0)
                .pr(8.0)
                .py(4.0)
                .gap(8.0)
                .items_center()
                .radius(k.radius.sm)
                .hover(k.c.hover)
                .on_press(move |s: &mut KrampstaApp, tx: &mut Tx| s.reveal_touched(session, &path, tx))
                .child(text(name.to_owned()).font(k.ty.small_medium).color(k.c.text_base))
                .child(text(folder.to_owned()).font(k.ty.small).color(k.c.text_faint).truncate().shrink().min_w(0.0))
                .child(el().grow(1.0))
                .child(counts(f.adds, f.dels));
            if f.pending {
                file = file.child(text("to review").font(k.ty.small).color(k.c.warning.icon));
            }
            file
        });
        part = part.children(rows);
    }
    Some(part)
}

/// The commands and skills a `/word` that starts the draft matches, in a list over the
/// composer (`slash.rs`).
fn slash_list(s: &KrampstaApp, session: SessionId, k: &Kit, layer: &mut Vec<El>) {
    let Some(slash) = s.slash(session) else { return };
    let draft = s.draft_of(session);
    // Edits the list doesn't hear about (a send, a recalled prompt) leave it out of date.
    let (start, caret) = draft.range();
    let current = start == caret && crate::slash::token(&draft.text, caret) == Some(slash.query.as_str());
    if !draft.focused || !current {
        return;
    }
    let rows = slash.matches.iter().enumerate().map(|(i, item)| {
        let kind = match item.action {
            crate::slash::SlashAction::Skill { .. } => "Skill",
            _ => "",
        };
        let line = row()
            .key(keys::slash_item(i))
            .role("option")
            .label(format!("{} — {}", item.name, item.detail))
            .w_full()
            .px(8.0)
            .py(5.0)
            .gap(10.0)
            .items_center()
            .radius(k.radius.sm)
            .hover(k.c.hover)
            .on_press(move |s: &mut KrampstaApp, tx: &mut Tx| s.pick_slash(session, i, tx))
            .child(text(item.name.clone()).font(k.ty.ui_medium).color(k.c.text_base))
            .child(text(item.detail.clone()).font(k.ty.small).color(k.c.text_faint).truncate().shrink().min_w(0.0))
            .child(el().grow(1.0))
            .child(text(kind).font(k.ty.small).color(k.c.text_faint));
        if i == slash.active { line.fill(k.c.layer_02) } else { line }
    });
    let card = col()
        .key(keys::SLASH)
        .role("listbox")
        .label("Commands and skills")
        .w(420.0)
        .padding(4.0)
        .gap(2.0)
        .radius(k.radius.md)
        .fill(k.c.layer_01)
        .border(1.0, k.c.border_base)
        .children(rows);
    let card = k.elevate(card, &k.elevation.md);
    layer.push(card.anchored(keys::composer_field(session), Side::Top, Align::Start, 6.0));
}
