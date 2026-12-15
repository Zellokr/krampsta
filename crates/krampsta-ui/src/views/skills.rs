//! The Skills view of the right panel: the skills the selected session's agent read, as the
//! menu beside its composer lists them (`components/skills_menu.rs`), with how much of each it
//! still has, or the guide of one drawn as Markdown with an arrow back (`guide.rs`); and the
//! dialog that adds one to the project from GitHub (`skills.rs`): the URL,
//! then every file it holds as plain text, so nothing hides in how Markdown draws, before it is
//! written.

use rune::{El, ScrollSpec, Tx, col, row, text};
use rune_kit::markdown::MarkdownStyle;
use rune_kit::{Button, ButtonVariant, ControlSize, Dialog, IconButton, IconButtonVariant, Kit, Markdown, TextInput};

use crate::components::alert::{Alert, Tone};
use crate::components::empty::Empty;
use crate::components::icons;
use crate::components::skills_menu::{RowKeys, line};
use crate::guide::{GuideText, OpenGuide, split_front_matter};
use crate::keys;
use crate::loaded_skills::Reach;
use crate::skills::Step;
use crate::state::KrampstaApp;

const ROWS: RowKeys = RowKeys { row: keys::skill_row, guide: keys::skill_guide, again: keys::skill_again };

/// What the header says: the guide shown, or how many the agent read and how many it has whole.
pub fn title(s: &KrampstaApp, k: &Kit) -> Option<El> {
    if let Some(guide) = s.guide(s.selected) {
        let path = text(guide.path.clone()).font(k.ty.small).color(k.c.text_muted).shrink().truncate();
        return Some(path.key(keys::GUIDE_TITLE));
    }
    let skills = s.loaded_skills(s.selected);
    if skills.is_empty() {
        return None;
    }
    let whole = skills.iter().filter(|s| s.reach == Reach::Whole).count();
    let said = format!("{} loaded · {whole} in context", skills.len());
    Some(text(said).font(k.ty.small).color(k.c.text_muted).shrink().truncate().key(keys::SKILLS_COUNT))
}

/// The header's button: back to the list from a guide, else adding a skill from GitHub.
pub fn actions(s: &KrampstaApp, k: &Kit) -> El {
    if s.guide(s.selected).is_some() {
        return IconButton::new(&icons::ARROW_LEFT)
            .variant(IconButtonVariant::GhostMuted)
            .label("Back to the skills")
            .help("All skills loaded")
            .on_press(|s: &mut KrampstaApp| s.close_guide())
            .build(k)
            .key(keys::GUIDE_BACK);
    }
    IconButton::new(&icons::PLUS)
        .variant(IconButtonVariant::GhostMuted)
        .label("Add a skill from GitHub")
        .help("Add a skill to this project from a folder of a GitHub repository")
        .on_press(|s: &mut KrampstaApp| s.open_add_skill())
        .build(k)
        .key(keys::SKILLS_ADD)
}

/// The skills the selected session's agent read, the last read first; or the guide of one.
pub fn body(s: &KrampstaApp, k: &Kit) -> El {
    let session = s.selected;
    if let Some(guide) = s.guide(session) {
        return guide_body(s, guide, k);
    }
    let skills = s.loaded_skills(session);
    if skills.is_empty() {
        let empty = Empty::new(&icons::SKILL, "No skills loaded")
            .description("The skills this session's agent reads show here, with how much of each it still has.")
            .build(k);
        return col().key(keys::SKILLS_EMPTY).w_full().grow(1.0).min_h(0.0).px(24.0).justify_center().child(empty);
    }
    let rows = skills.iter().enumerate().map(|(i, skill)| line(session, i, skill, &ROWS, k));
    // Each session its own scroll (AGENTS.md, trampas).
    col().key(keys::skills_of(session)).w_full().grow(1.0).min_h(0.0).child(
        col()
            .key(keys::SKILLS)
            .role("list")
            .label("Skills loaded")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec { stick_bottom: false })
            .child(col().w_full().gap(2.0).padding(8.0).children(rows)),
    )
}

/// A guide: its description (from its front matter), then the rest as Markdown, in a scroll of
/// its own for each session and guide, so another starts at its top.
fn guide_body(s: &KrampstaApp, guide: &OpenGuide, k: &Kit) -> El {
    let content = match &guide.text {
        GuideText::Reading { .. } => text("Reading the guide…").font(k.ty.small).color(k.c.text_muted),
        GuideText::Failed(why) => {
            Alert::new(Tone::Danger, "The guide couldn't be read").description(why.clone()).build(k)
        }
        GuideText::Ready(md) => {
            let (description, md) = split_front_matter(md);
            // A diagram wider than the panel shrinks until it fits whole (20 pt each side).
            let width = (s.changes.width() - 40.0).max(160.0);
            let style = MarkdownStyle::from_kit(k).diagram_max_width(width).diagram_min_scale(0.0);
            let mut markdown = Markdown::new(md.to_owned())
                .style(style)
                .selectable(true)
                .on_link_tx(|s: &mut KrampstaApp, url: &str, tx: &mut Tx| s.follow_guide_link(url, tx));
            if let Some(images) = s.guide_images() {
                markdown = markdown.images(images);
            }
            let description = description.map(|d| text(d.to_owned()).font(k.ty.small).color(k.c.text_muted).wrap());
            col().w_full().gap(12.0).children(description.map(|d| d.w_full())).child(markdown.build(k))
        }
    };
    col().key(keys::guide_of(s.selected, &guide.path)).w_full().grow(1.0).min_h(0.0).child(
        col()
            .key(keys::GUIDE_BODY)
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec { stick_bottom: false })
            .child(col().w_full().px(20.0).py(16.0).child(content)),
    )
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
