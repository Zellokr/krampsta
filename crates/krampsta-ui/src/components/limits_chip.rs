//! The plan's usage limits under the model picker: `5h 23% · wk 61%`, each window warning as
//! it fills, and when each starts over in its tooltip. Nothing for a provider without limits.

use krampsta_agent::limits::LimitWindow;
use rune::{El, row, text};
use rune_kit::Kit;

use crate::keys;
use crate::state::KrampstaApp;

/// From this much used, a window warns; from [`FULL_AT`], it alarms.
const WARN_AT: u8 = 75;
const FULL_AT: u8 = 90;

/// One window's line in the tooltip, as of `at` (when the limits arrived).
pub fn about(w: &LimitWindow, at: i64) -> String {
    let mut name = w.long();
    if let Some(first) = name.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    format!("{name} limit: {}% used, resets in {}", w.used_percent, w.resets_in(at))
}

pub fn chip(s: &KrampstaApp, k: &Kit) -> Option<El> {
    let (limits, at) = s.plan_limits()?;
    let help: Vec<String> = limits.windows.iter().map(|w| about(w, at)).collect();
    let help = help.join("\n");
    // It keeps its width: the hint beside it is what truncates.
    let mut chip = row().key(keys::LIMITS).role("group").label(help.clone()).help(help).gap(6.0).items_center();
    for (i, w) in limits.windows.iter().enumerate() {
        if i > 0 {
            chip = chip.child(text("·").font(k.ty.small).color(k.c.text_faint));
        }
        let ink = match w.used_percent {
            p if p >= FULL_AT => k.c.danger.icon,
            p if p >= WARN_AT => k.c.warning.icon,
            _ => k.c.text_faint,
        };
        chip = chip.child(text(format!("{} {}%", w.short(), w.used_percent)).font(k.ty.small).color(ink));
    }
    Some(chip)
}

#[cfg(test)]
mod tests {
    use krampsta_agent::limits::LimitWindow;

    use super::about;

    #[test]
    fn the_tooltip_names_each_window_and_its_reset() {
        let five = LimitWindow { used_percent: 23, minutes: 300, resets_at: 7800 };
        assert_eq!(about(&five, 0), "5-hour limit: 23% used, resets in 2 h 10 min");
        let week = LimitWindow { used_percent: 61, minutes: 10_080, resets_at: 3 * 86_400 + 4 * 3600 };
        assert_eq!(about(&week, 0), "Weekly limit: 61% used, resets in 3 d 4 h");
    }
}
