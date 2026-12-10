//! The interface size: `Ctrl+=` / `Ctrl+-` (⌘ on macOS) scale the whole window, text, spacing
//! and icons alike, in steps of 10 % from 80 % to 150 %; `Ctrl+0` goes back to 100 %. It is
//! Rune's page zoom (`Cx::zoom`, asked for on every run of the view, `app.rs`), and is kept with
//! the settings.

use crate::state::KrampstaApp;

/// The smallest and largest interface size, and the step between sizes.
pub const MIN: f32 = 0.8;
pub const MAX: f32 = 1.5;

/// `zoom` moved `steps` sizes (negative: smaller), on the 10 % grid and within its limits.
pub fn stepped(zoom: f32, steps: i32) -> f32 {
    let tenths = (zoom * 10.0).round() as i32 + steps;
    (tenths as f32 / 10.0).clamp(MIN, MAX)
}

/// A saved size as the app uses it: on the grid and within the limits; 100 % if it isn't a
/// number.
pub fn sane(zoom: f32) -> f32 {
    if zoom.is_finite() { stepped(zoom, 0) } else { 1.0 }
}

impl KrampstaApp {
    /// One size bigger (`steps` 1) or smaller (-1); the notice says where it went.
    pub fn zoom_by(&mut self, steps: i32) {
        self.zoom = stepped(self.zoom, steps);
        self.say_zoom();
    }

    /// Back to 100 %.
    pub fn zoom_reset(&mut self) {
        self.zoom = 1.0;
        self.say_zoom();
    }

    fn say_zoom(&mut self) {
        let percent = (self.zoom * 100.0).round();
        let reset = self.keymap.shortcut(crate::keymap::Command::ZoomReset);
        self.notice = Some(if reset.is_empty() {
            format!("Interface size {percent} %.")
        } else {
            format!("Interface size {percent} % ({reset} resets it).")
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_size_moves_by_tenths_within_its_limits() {
        assert_eq!(stepped(1.0, 1), 1.1);
        assert_eq!(stepped(1.0, -1), 0.9);
        assert_eq!(stepped(1.5, 1), MAX, "no bigger than 150 %");
        assert_eq!(stepped(0.8, -1), MIN, "no smaller than 80 %");
        assert_eq!(stepped(1.04, 0), 1.0, "a saved size off the grid snaps to it");
        assert_eq!(sane(f32::NAN), 1.0);
        assert_eq!(sane(7.0), MAX);
    }
}
