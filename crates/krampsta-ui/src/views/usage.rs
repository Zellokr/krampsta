//! The "Usage" section of the settings: tokens and cost by day and by project, across every
//! session (`stats.rs`).

use rune::{El, col, row, text};
use rune_kit::Kit;

use crate::components::status::compact;
use crate::costs::{Cost, format_cost};
use crate::keys;
use crate::state::KrampstaApp;
use crate::stats::{self, DAYS, UsageRow};

/// The section, or nothing before any session used a token.
pub fn settings(s: &KrampstaApp, k: &Kit) -> Option<El> {
    let projects = s.usage_by_project();
    if projects.is_empty() {
        return None;
    }
    let days = s.usage_by_day();
    let note = "Tokens every session used, and what they cost at your prices. Days count from when \
                Krampsta began keeping them; projects count every session.";
    let by_day = if days.is_empty() {
        card(k, keys::USAGE_BY_DAY, &format!("By day · last {DAYS} days"), &[], None)
            .child(text("No tokens used in these days.").font(k.ty.small).color(k.c.text_muted))
    } else {
        card(k, keys::USAGE_BY_DAY, &format!("By day · last {DAYS} days"), &days, Some(&stats::total(&days)))
    };
    let by_project = card(k, keys::USAGE_BY_PROJECT, "By project", &projects, Some(&stats::total(&projects)));
    Some(
        col()
            .w_full()
            .gap(12.0)
            .child(text("Usage").font(k.ty.small_medium).color(k.c.text_faint))
            .child(text(note).font(k.ty.small).color(k.c.text_muted).wrap())
            .child(by_day)
            .child(by_project),
    )
}

/// A list of rows under its title, with their total last when there's more than one.
fn card(k: &Kit, key: &str, title: &str, rows: &[UsageRow], total: Option<&UsageRow>) -> El {
    let mut card = col()
        .key(key)
        .w_full()
        .py(12.0)
        .px(16.0)
        .gap(6.0)
        .radius(k.radius.md)
        .fill(k.c.layer_01)
        .border(1.0, k.c.border_weak)
        .child(text(title.to_owned()).font(k.ty.ui_medium).color(k.c.text_base).mb(4.0))
        .children(rows.iter().map(|r| line(k, r, false)));
    if let Some(total) = total.filter(|_| rows.len() > 1) {
        card = card.child(col().w_full().h(1.0).fill(k.c.border_weak)).child(line(k, total, true));
    }
    card
}

/// One row: its name, its tokens in and out, and its cost.
fn line(k: &Kit, r: &UsageRow, total: bool) -> El {
    let (font, color) = if total { (k.ty.small_medium, k.c.text_base) } else { (k.ty.small, k.c.text_muted) };
    let tokens = format!("{} in · {} out", compact(r.usage.input), compact(r.usage.output));
    let cost = r.cost.shown().unwrap_or_else(|| "—".to_owned());
    let spoken = format!(
        "{}: {} input tokens, {} output; {}",
        r.label,
        r.usage.input,
        r.usage.output,
        match r.cost {
            Cost::Known(usd) => format!("cost {}", format_cost(usd)),
            Cost::Unpriced(usd) if usd > 0.0 => format!("cost {} and a model with no price", format_cost(usd)),
            Cost::Unpriced(_) => "a model it used has no price".to_owned(),
            Cost::Free => "no cost".to_owned(),
        }
    );
    row()
        .w_full()
        .gap(12.0)
        .items_center()
        .label(spoken)
        .child(text(r.label.clone()).font(font).color(color).shrink().truncate())
        .child(row().grow(1.0))
        .child(text(tokens).font(font).color(color))
        // Wide enough for "$12.30 + no price", so the columns line up.
        .child(row().w(124.0).justify_end().child(text(cost).font(font).color(color)))
}
