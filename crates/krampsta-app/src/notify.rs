//! System notifications when a session needs the person while the window is behind (a run
//! ended, or a command waits for permission), beside the taskbar flash `krampsta-ui` asks for.
//! Posted with `rune-notify` on a thread of their own: on Linux the first call may wait for the
//! session bus. A click brings the window back.

use std::sync::atomic::{AtomicU64, Ordering};

use krampsta_ui::attention::{WindowAttention, WindowSlot};

/// How the system knows Krampsta (Windows registers it for the current user; Linux reads it as
/// the desktop entry).
const APP_ID: &str = "dev.krampsta.Krampsta";

/// Registers Krampsta for notifications (on Windows, before a window opens) and brings the
/// window back when one is clicked. Without it, notifications just don't show.
pub fn register() {
    if let Err(why) = rune_notify::register(&rune_notify::Identity::new(APP_ID, "Krampsta")) {
        eprintln!("krampsta: system notifications are off ({why})");
    }
    rune_notify::on_click(|_| rune_notify::bring_to_front());
}

/// The window, plus system notifications.
pub struct SystemAttention {
    pub window: WindowSlot,
    pub chime: crate::chime::Chime,
}

impl WindowAttention for SystemAttention {
    fn flash(&self, on: bool) {
        self.window.flash(on);
    }

    fn badge(&self, count: u32, description: &str) {
        self.window.badge(count, description);
    }

    fn notify(&self, title: &str, body: &str) {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let id = format!("krampsta-{}", NEXT.fetch_add(1, Ordering::Relaxed));
        let notification = rune_notify::Notification::new(id, title).body(body);
        let posted = std::thread::Builder::new()
            .name("krampsta-notify".into())
            .spawn(move || rune_notify::available() && rune_notify::post(&notification));
        if let Err(e) = posted {
            eprintln!("krampsta: the notification couldn't be posted: {e}");
        }
    }

    fn chime(&self) {
        self.chime.play();
    }
}
