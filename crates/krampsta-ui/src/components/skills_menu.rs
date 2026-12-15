//! The chip with how many skills a session's agent read, beside its composer and on its card in
//! the "Agents" view, and the menu it opens: each one, how much of its guide the model still gets
//! (`loaded_skills.rs`) and when it was read. A press goes to that read in the conversation and
//! unfolds it; its buttons open the guide (in the Skills view, `guide.rs`), and ask for it again
//! once the model no longer has it whole. The Skills view of the right panel lists the same rows.

use krampsta_core::SessionId;
use rune::{Color, El, Icon, Tx, col, icon, row, text};
use rune_kit::{ControlSize, IconButton, IconButtonVariant, Kit, Placement, Popover};

use crate::components::icons;
use crate::keys;
use crate::loaded_skills::{LoadedSkill, Reach};
use crate::state::KrampstaApp;

/// The tallest the list gets before it scrolls, in points.
const LIST_MAX_H: f32 = 320.0;

/// A state's word, its colour and what it means.
fn reach(reach: Reach, k: &Kit) -> (&'static str, Color, &'static str) {
    match reach {
        Reach::Whole => ("In context", k.c.success.icon, "The whole guide reaches the model"),
        Reach::Part => ("In part", k.c.warning.icon, "Only part of the guide still reaches the model"),
        Reach::Gone => ("Out of context", k.c.text_faint, "The guide no longer reaches the model"),
    }
}

/// The composer's chip: its count alone, for the room there is.
pub fn chip(s: &KrampstaApp, session: SessionId, k: &Kit, layer: &mut Vec<El>) -> Option<El> {
    let count = s.loaded_skills(session).len().to_string();
    menu(s, session, count, k, layer)
}

/// A card's: in words, and said too when there are none.
pub fn card_chip(s: &KrampstaApp, session: SessionId, k: &Kit, layer: &mut Vec<El>) -> El {
    let count = counted(s.loaded_skills(session).len());
    menu(s, session, count, k, layer).unwrap_or_else(|| text("No skills loaded").font(k.ty.small).color(k.c.text_faint))
}

fn counted(skills: usize) -> String {
    if skills == 1 { "1 skill".to_owned() } else { format!("{skills} skills") }
}

/// The chip, showing `shown`, and its menu when open; nothing until a skill is read.
fn menu(s: &KrampstaApp, session: SessionId, shown: String, k: &Kit, layer: &mut Vec<El>) -> Option<El> {
    let skills = s.loaded_skills(session);
    if skills.is_empty() {
        return None;
    }
    let whole = skills.iter().filter(|s| s.reach == Reach::Whole).count();
    let help = format!("{} loaded, {whole} whole in context. Press to see them.", counted(skills.len()));
    let trigger = row()
        .key(keys::loaded_skills(session))
        .role("button")
        .label(help.clone())
        .help(help)
        .gap(6.0)
        .px(6.0)
        .py(3.0)
        .items_center()
        .radius(k.radius.sm)
        .hover(k.c.hover)
        .child(icon(&icons::SKILL, 14.0).color(k.c.text_faint))
        .child(text(shown).font(k.ty.small).color(k.c.text_faint));
    let open = s.views.get(&session).is_some_and(|v| v.skills.open);
    let body = if open { list(session, skills, k) } else { col() };
    let built = Popover::new(keys::loaded_skills_menu(session))
        .trigger(trigger)
        .title("Skills loaded")
        .placement(Placement::TopStart)
        .width(380.0)
        .open(open)
        .on_close(move |s: &mut KrampstaApp| s.view_mut(session).skills.open = false)
        .child(body)
        .build(k, layer)
        .on_press(move |s: &mut KrampstaApp| {
            let open = &mut s.view_mut(session).skills.open;
            *open = !*open;
        });
    Some(built)
}

fn list(session: SessionId, skills: &[LoadedSkill], k: &Kit) -> El {
    let rows = skills.iter().enumerate().map(|(i, skill)| line(session, i, skill, &MENU, k));
    col()
        .w_full()
        .max_h(LIST_MAX_H)
        .min_h(0.0)
        .scroll(rune::ScrollSpec::default())
        .child(col().w_full().gap(2.0).children(rows))
}

/// The keys of a row's parts, by its index: the menu's and the Skills view's differ, as both
/// can show at once.
pub struct RowKeys {
    pub row: fn(usize) -> String,
    pub guide: fn(usize) -> String,
    pub again: fn(usize) -> String,
}

const MENU: RowKeys =
    RowKeys { row: keys::loaded_skill, guide: keys::loaded_skill_guide, again: keys::loaded_skill_again };

/// One skill: a press goes to where it was read; its buttons open the guide and ask for it again.
pub fn line(session: SessionId, index: usize, skill: &LoadedSkill, keyed: &RowKeys, k: &Kit) -> El {
    let (word, ink, meaning) = reach(skill.reach, k);
    let when = match skill.reads {
        1 => format!("Prompt {}", skill.prompt),
        n => format!("Prompt {} · read {n} times", skill.prompt),
    };
    // Short of whole, the row says what that means: the word alone doesn't.
    let why = (skill.reach != Reach::Whole).then(|| text(meaning).font(k.ty.small).color(k.c.text_muted).truncate());
    let at = skill.at.clone();
    let about = row()
        .key((keyed.row)(index))
        .role("button")
        .label(format!("{}: {word}. {when}", skill.name))
        .help(format!("{meaning}. Press to see where it was read."))
        .grow(1.0)
        .min_w(0.0)
        .gap(10.0)
        .px(8.0)
        .py(6.0)
        .items_center()
        .radius(k.radius.sm)
        .hover(k.c.hover)
        .on_press(move |s: &mut KrampstaApp, tx: &mut Tx| {
            s.show_skill_read(session, &at, tx);
        })
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(text(skill.name.clone()).font(k.ty.small_medium).color(k.c.text_strong).truncate())
                .child(text(when).font(k.ty.small).color(k.c.text_faint).truncate())
                .children(why),
        )
        .child(text(word).font(k.ty.small).color(ink));
    let button = |glyph: &'static Icon, label: String| {
        IconButton::new(glyph)
            .variant(IconButtonVariant::GhostMuted)
            .control_size(ControlSize::Small)
            .label(label.clone())
            .help(label)
    };
    let (name, path) = (skill.name.clone(), skill.path.clone());
    let guide = button(&icons::DOCS, format!("Read {}", skill.path))
        .on_press(move |s: &mut KrampstaApp| s.open_loaded_skill(session, &name, &path))
        .build(k)
        .key((keyed.guide)(index));
    let (name, path) = (skill.name.clone(), skill.path.clone());
    let again = button(&icons::REFRESH, "Ask the agent to read it again".to_owned())
        .disabled(skill.reach == Reach::Whole)
        .on_press(move |s: &mut KrampstaApp| s.ask_skill_again(session, &name, &path))
        .build(k)
        .key((keyed.again)(index));
    row().w_full().gap(2.0).items_center().child(about).child(guide).child(again)
}
