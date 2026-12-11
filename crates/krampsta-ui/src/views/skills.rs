//! The project's skills, listed in the Docs view above its documents (a press opens a skill's
//! guide there), and the dialog that adds one from GitHub (`skills.rs`): the URL, then every
//! file it holds as plain text, so nothing hides in how Markdown draws, before it is written.

use rune::{El, ScrollSpec, Tx, col, el, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Dialog, Kit, TextInput};

use crate::components::alert::{Alert, Tone};
use crate::components::icons;
use crate::keys;
use crate::skills::Step;
use crate::state::KrampstaApp;

/// The skills of the project on screen, and the button that adds one.
pub fn section(s: &KrampstaApp, k: &Kit) -> El {
    let skills = s.tools.as_ref().map(|t| t.skills()).unwrap_or_else(|| std::sync::Arc::from([]));
    let add = Button::new("Add from GitHub…")
        .icon(&icons::PLUS)
        .variant(ButtonVariant::GhostMuted)
        .control_size(ControlSize::Small)
        .help("Add a skill to this project from a folder of a GitHub repository")
        .on_press(|s: &mut KrampstaApp| s.open_add_skill())
        .build(k)
        .key(keys::SKILLS_ADD);
    let heading = row()
        .w_full()
        .items_center()
        .gap(6.0)
        .px(4.0)
        .child(text("Skills").font(k.ty.text_xsmall_medium).color(k.c.text_muted))
        .child(text(skills.len().to_string()).font(k.ty.small).color(k.c.text_faint))
        .child(el().grow(1.0))
        .child(add);
    let mut out = col().key(keys::SKILLS).role("group").label("Skills").w_full().gap(2.0).padding(8.0).child(heading);
    if skills.is_empty() {
        let none = "None yet. A skill is a guide the agent follows for one kind of task, in \
                    .agents/skills/<name>/SKILL.md; type / and its name to use one.";
        out = out.child(text(none).font(k.ty.small).color(k.c.text_faint).wrap().w_full().px(4.0).py(4.0));
    }
    for skill in skills.iter() {
        let path = skill.path.clone();
        let line = col()
            .key(keys::skill_row(&skill.name))
            .role("button")
            .label(format!("{}: {}", skill.name, skill.description))
            .help(format!("Open {}", skill.path))
            .w_full()
            .gap(2.0)
            .px(8.0)
            .py(6.0)
            .radius(6.0)
            .hover_fill(k.c.surface_raised_hover)
            .on_press(move |s: &mut KrampstaApp| s.open_doc(&path))
            .child(text(format!("/{}", skill.name)).font(k.ty.small_medium).color(k.c.text_strong).truncate())
            .child(text(skill.description.clone()).font(k.ty.small).color(k.c.text_muted).truncate());
        out = out.child(line);
    }
    let rule = el().w_full().h(1.0).fill(k.c.border_weak);
    col().w_full().child(out).child(rule)
}

/// The dialog, when open: the URL, or the skill under review.
pub fn dialog(s: &KrampstaApp, k: &Kit, layer: &mut Vec<El>) {
    let (title, body) = match &s.add_skill.step {
        Step::Closed => return,
        Step::Asking { error } => ("Add a skill from GitHub", ask(s, error.as_deref(), false, k)),
        Step::Fetching { .. } => ("Add a skill from GitHub", ask(s, None, true, k)),
        Step::Review { skill, file, error } => {
            ("Read it before adding it", review(skill, *file, error.as_deref(), false, k))
        }
        Step::Installing { skill, file, .. } => ("Read it before adding it", review(skill, *file, None, true, k)),
    };
    let wide = matches!(s.add_skill.step, Step::Review { .. } | Step::Installing { .. });
    Dialog::new(keys::SKILL_DIALOG, title)
        .open(true)
        .fit()
        .width(if wide { 760.0 } else { 520.0 })
        .child(body)
        .on_close(|s: &mut KrampstaApp| s.close_add_skill())
        .build(k, layer);
}

fn ask(s: &KrampstaApp, error: Option<&str>, fetching: bool, k: &Kit) -> El {
    let field = TextInput::new(&s.add_skill.url)
        .placeholder("https://github.com/owner/repo/tree/main/skills/name")
        .label("The skill's folder on GitHub")
        .width(None)
        .on_edit(|s: &mut KrampstaApp| &mut s.add_skill.url)
        .on_submit(|s: &mut KrampstaApp, _: &mut Tx| s.fetch_skill())
        .build(k)
        .key(keys::SKILL_URL);
    let about = "A repository whose root holds SKILL.md, a folder of one, or its SKILL.md. Nothing is \
                 written yet: you read every file first.";
    let fetch = Button::new(if fetching { "Fetching…" } else { "Fetch" })
        .variant(if fetching { ButtonVariant::Loading } else { ButtonVariant::Submit })
        .control_size(ControlSize::Regular)
        .disabled(fetching)
        .on_press(|s: &mut KrampstaApp| s.fetch_skill())
        .build(k)
        .key(keys::SKILL_FETCH);
    col()
        .w_full()
        .gap(12.0)
        .px(16.0)
        .pb(18.0)
        .child(field)
        .child(text(about).font(k.ty.small).color(k.c.text_faint).wrap().w_full())
        .children(error.map(|e| failed(e, k)))
        .child(row().w_full().gap(8.0).justify_end().child(cancel(k)).child(fetch))
}

fn review(skill: &krampsta_agent::FetchedSkill, file: usize, error: Option<&str>, installing: bool, k: &Kit) -> El {
    let size = skill.size().div_ceil(1024);
    let files = skill.files.len();
    let about = format!(
        "From {} · into {} · {files} file{}, {size} KB",
        skill.source,
        skill.dir,
        if files == 1 { "" } else { "s" }
    );
    let warning = Alert::new(Tone::Warning, "A skill is instructions the agent will follow in this project")
        .description(
            "Read every file before adding it. Nothing in it runs now, and any command it asks for still \
             needs your permission.",
        )
        .build(k);
    let list = col().w(200.0).gap(2.0).children(skill.files.iter().enumerate().map(|(i, f)| {
        let shown = i == file;
        row()
            .key(keys::skill_file(i))
            .role("tab")
            .label(f.path.clone())
            .w_full()
            .px(8.0)
            .py(5.0)
            .radius(6.0)
            .fill(if shown { k.c.surface_raised_hover } else { rune::Color::TRANSPARENT })
            .hover_fill(k.c.surface_raised_hover)
            .on_press(move |s: &mut KrampstaApp| s.show_skill_file(i))
            .child(
                text(f.path.clone())
                    .font(k.ty.small)
                    .color(if shown { k.c.text_strong } else { k.c.text_muted })
                    .truncate()
                    .shrink()
                    .min_w(0.0),
            )
    }));
    let shown = skill.files.get(file).map_or("", |f| f.text.as_str());
    let content =
        col().key(keys::skill_file_view(file)).grow(1.0).min_w(0.0).h_full().radius(8.0).fill(k.c.bg_deep).child(
            col()
                .key(keys::SKILL_SCROLL)
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec { stick_bottom: false })
                .child(
                    text(shown)
                        .font(k.ty.mono)
                        .color(k.c.text_base)
                        .wrap_anywhere()
                        .selectable(true)
                        .padding(12.0)
                        .key(keys::SKILL_TEXT),
                ),
        );
    let skipped = (!skill.skipped.is_empty()).then(|| {
        let names: Vec<String> = skill.skipped.iter().map(|(path, why)| format!("{path} ({why})")).collect();
        text(format!("Left out: {}", names.join(", "))).font(k.ty.small).color(k.c.text_faint).wrap().w_full()
    });
    let add = Button::new(if installing { "Adding…" } else { "Add skill" })
        .variant(if installing { ButtonVariant::Loading } else { ButtonVariant::Submit })
        .control_size(ControlSize::Regular)
        .disabled(installing)
        .on_press(|s: &mut KrampstaApp| s.install_skill())
        .build(k)
        .key(keys::SKILL_INSTALL);
    col()
        .w_full()
        .gap(12.0)
        .px(16.0)
        .pb(18.0)
        .shrink()
        .min_h(0.0)
        .child(
            col()
                .w_full()
                .gap(2.0)
                .child(text(format!("/{}", skill.name)).font(k.ty.ui_medium).color(k.c.text_strong))
                .child(text(skill.description.clone()).font(k.ty.small).color(k.c.text_muted).wrap().w_full())
                .child(text(about).font(k.ty.small).color(k.c.text_faint).wrap_anywhere().w_full()),
        )
        .child(warning)
        .child(row().w_full().h(320.0).gap(12.0).shrink().min_h(0.0).child(list).child(content))
        .children(skipped)
        .children(error.map(|e| failed(e, k)))
        .child(row().w_full().gap(8.0).justify_end().child(cancel(k)).child(add))
}

fn failed(why: &str, k: &Kit) -> El {
    let mut chars = why.chars();
    let why: String = chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default();
    text(why).font(k.ty.small).color(k.c.danger.fg).wrap().w_full().key(keys::SKILL_ERROR)
}

fn cancel(k: &Kit) -> El {
    Button::new("Cancel")
        .variant(ButtonVariant::Neutral)
        .control_size(ControlSize::Regular)
        .on_press(|s: &mut KrampstaApp| s.close_add_skill())
        .build(k)
        .key(keys::SKILL_CANCEL)
}
