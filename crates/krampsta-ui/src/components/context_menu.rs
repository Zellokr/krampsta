//! The context chip beside the composer (a ring and its percentage) and the menu it opens: how
//! much of the context the conversation takes and when it is summed up (`context.rs`), how much of
//! the provider's input came from its prompt cache, on the last request and over the session, and
//! the session's tokens. The menu sums the conversation up on demand.

use krampsta_agent::replay;
use krampsta_core::{SessionId, Usage};
use rune::{Color, El, col, el, oklch, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit, Placement, Popover, Progress};

use crate::components::status::compact;
use crate::context::{ContextUse, Kind};
use crate::keys;
use crate::state::KrampstaApp;

/// What the engines send, in tokens, guessed from bytes (about four to a token).
fn tokens(bytes: usize) -> String {
    format!("≈{}", compact(u64::try_from(bytes / 4).unwrap_or(u64::MAX)))
}

/// `share` (0 to 1) as a whole percentage; a share under one shows as `<1%`, not `0%`.
pub(crate) fn percent(share: f32) -> String {
    match (share * 100.0).round() {
        0.0 if share > 0.0 => "<1%".to_owned(),
        whole => format!("{whole}%"),
    }
}

/// The chip, and its menu when open; nothing before the conversation takes 1 % or a token is
/// counted.
pub fn chip(s: &KrampstaApp, session: SessionId, k: &Kit, layer: &mut Vec<El>) -> Option<El> {
    let context = s.context_use(session);
    let x = s.session(session)?;
    if (context.used * 100.0).round() < 1.0 && x.usage.is_empty() {
        return None;
    }
    let auto = crate::context::auto_at();
    // Past the point it is summed up at, the ring warns.
    let color = if context.used >= auto { k.c.warning.icon } else { k.c.text_faint };
    let shown = percent(context.used);
    let help = format!("{shown} of the context used. Press for the context, the prompt cache and the tokens.");
    let ring = rune_kit::ProgressCircle::new(context.used.min(1.0)).size(14.0).label("Context used").build(k);
    let open = s.views.get(&session).is_some_and(|v| v.context_open);
    let trigger = row()
        .key(keys::CONTEXT)
        .role("button")
        .label(help.clone())
        .help(help)
        .gap(6.0)
        .px(6.0)
        .py(3.0)
        .items_center()
        .radius(k.radius.sm)
        .hover(k.c.hover)
        .child(ring)
        .child(text(shown).font(k.ty.small).color(color));
    let built = Popover::new(keys::CONTEXT_MENU)
        .trigger(trigger)
        .title("Context")
        .placement(Placement::TopStart)
        .width(320.0)
        .open(open)
        .on_close(move |s: &mut KrampstaApp| s.view_mut(session).context_open = false)
        // Taller than a small window: it scrolls there.
        .child(col().w_full().shrink().min_h(0.0).scroll(rune::ScrollSpec::default()).child(menu(s, session, k)))
        .build(k, layer)
        .on_press(move |s: &mut KrampstaApp| {
            let open = &mut s.view_mut(session).context_open;
            *open = !*open;
        });
    Some(built)
}

/// The menu's body: context, prompt cache, tokens, and a way to sum up now.
fn menu(s: &KrampstaApp, session: SessionId, k: &Kit) -> El {
    let context = s.context_use(session);
    let (usage, last) = s.session(session).map(|x| (x.usage, x.last_usage)).unwrap_or_default();
    let running = s.session(session).is_some_and(|x| x.status.is_running());
    let budget = replay::HISTORY_BUDGET;

    let mut window = col().w_full().gap(6.0).child(Progress::new(Some(context.used.min(1.0))).build(k)).child(stat(
        k,
        "Used",
        format!("{} · {} of {} tokens", percent(context.used), tokens(context.bytes), tokens(budget)),
    ));
    window = window.child(stat(k, "Summed up by itself at", percent(crate::context::auto_at())));
    let since = if context.summaries > 0 { "Prompts since the last summary" } else { "Prompts sent" };
    window = window.child(stat(k, since, context.turns.to_string()));
    if context.summaries > 0 {
        window = window.child(stat(k, "Summaries", context.summaries.to_string()));
    }

    let mut cache = col().w_full().gap(6.0);
    if last.input > 0 {
        cache = cache.child(stat(k, "Last request", hit(last)));
    }
    if usage.input > 0 {
        cache = cache.child(stat(k, "This session", hit(usage)));
    }
    let said = match (usage.input, usage.cached) {
        (0, _) => Some("Nothing sent yet."),
        (_, 0) => Some("The provider hasn't counted any input as cached: it may not cache, or not say so."),
        _ => None,
    };
    cache = cache.children(said.map(|line| note(k, line)));
    cache = cache.child(note(
        k,
        "Earlier turns go back unchanged between blocks of four prompts, so the cache keeps serving them.",
    ));

    let spent = col()
        .w_full()
        .gap(6.0)
        .child(stat(k, "Input", compact(usage.input)))
        .child(stat(k, "From the cache", compact(usage.cached)))
        .child(stat(k, "Output", compact(usage.output)));

    let usable = context.can_compact && !running;
    let sum_up = Button::new("Sum up now")
        .variant(ButtonVariant::Outline)
        .control_size(ControlSize::Small)
        .disabled(!usable)
        .help("Writes a summary of everything but the last turn, which then stands for it")
        .on_press(move |s: &mut KrampstaApp| s.compact_now(session))
        .build(k)
        .key(keys::CONTEXT_COMPACT);

    let mut out = col().w_full().gap(14.0).child(section(k, "Context window", window));
    if context.bytes > 0 && !context.parts.is_empty() {
        out = out.child(section(k, "What fills it", fills(k, context)));
    }
    out.child(section(k, "Prompt cache", cache))
        .child(section(k, "Tokens this session", spent))
        .child(row().w_full().child(el().grow(1.0)).child(sum_up))
}

/// Most tools or skills named under their kind; the rest go on one line.
const ITEMS_SHOWN: usize = 4;

/// The colour of a kind in the bar and beside its line.
fn color(k: &Kit, kind: Kind) -> Color {
    let l = if k.dark { 0.72 } else { 0.58 };
    match kind {
        Kind::Prompts => oklch(l, 0.12, 250.0),
        Kind::Replies => oklch(l, 0.11, 190.0),
        Kind::Tools => oklch(l, 0.13, 140.0),
        Kind::Skills => oklch(l, 0.15, 300.0),
        Kind::Summary | Kind::Other => k.c.icon_weaker,
    }
}

/// What the context holds: a bar split by kind, then each kind with its share, and under tools
/// and skills the largest of them.
fn fills(k: &Kit, context: &ContextUse) -> El {
    #[expect(clippy::cast_precision_loss, reason = "a share of a bar")]
    let share = |bytes: usize| bytes as f32 / context.bytes.max(1) as f32;
    let bar =
        row().w_full().h(6.0).gap(2.0).children(
            context.parts.iter().map(|p| el().h_full().grow(share(p.bytes)).radius(2.0).fill(color(k, p.kind))),
        );
    let mut lines = col().w_full().gap(6.0).child(bar);
    for part in &context.parts {
        let dot = el().size(8.0, 8.0).radius(4.0).fill(color(k, part.kind));
        let value = format!("{} · {}", tokens(part.bytes), percent(share(part.bytes)));
        lines = lines.child(
            row()
                .w_full()
                .gap(8.0)
                .items_center()
                .child(dot)
                .child(text(part.kind.label()).font(k.ty.small).color(k.c.text_muted).shrink().truncate())
                .child(el().grow(1.0))
                .child(text(value).font(k.ty.small).color(k.c.text_base)),
        );
        let named = part.items.iter().take(ITEMS_SHOWN);
        for (name, bytes) in named {
            lines = lines.child(item(k, name.clone(), tokens(*bytes)));
        }
        let rest = &part.items[part.items.len().min(ITEMS_SHOWN)..];
        if !rest.is_empty() {
            let bytes = rest.iter().map(|(_, b)| b).sum();
            lines = lines.child(item(k, format!("{} more", rest.len()), tokens(bytes)));
        }
    }
    lines.child(note(k, "The instructions and the tools' descriptions go with every request and aren't counted."))
}

/// A tool or a skill under its kind.
fn item(k: &Kit, name: String, value: String) -> El {
    row()
        .w_full()
        .gap(12.0)
        .pl(16.0)
        .items_center()
        .child(text(name).font(k.ty.small).color(k.c.text_faint).shrink().truncate())
        .child(el().grow(1.0))
        .child(text(value).font(k.ty.small).color(k.c.text_faint))
}

/// "92% · 11.2k of 12.1k": how much of `usage`'s input came from the cache.
fn hit(usage: Usage) -> String {
    format!("{} · {} of {}", percent(usage.cache_hit()), compact(usage.cached), compact(usage.input))
}

fn section(k: &Kit, title: &str, body: El) -> El {
    col().w_full().gap(8.0).child(text(title.to_owned()).font(k.ty.small_medium).color(k.c.text_base)).child(body)
}

/// A label and its value, on one line.
fn stat(k: &Kit, label: &str, value: String) -> El {
    row()
        .w_full()
        .gap(12.0)
        .items_center()
        .child(text(label.to_owned()).font(k.ty.small).color(k.c.text_muted).shrink().truncate())
        .child(el().grow(1.0))
        .child(text(value).font(k.ty.small).color(k.c.text_base))
}

fn note(k: &Kit, line: &str) -> El {
    text(line.to_owned()).font(k.ty.small).color(k.c.text_faint).wrap()
}
