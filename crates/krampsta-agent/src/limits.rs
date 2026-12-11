//! A subscription's usage limits (ChatGPT's 5-hour and weekly windows), as a catalog reports
//! them through [`EngineCatalog::limits`](crate::EngineCatalog::limits) for the composer to show.

/// One window of a subscription's limit: how much of it is used and when it starts over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LimitWindow {
    /// How much of it is used, 0 to 100.
    pub used_percent: u8,
    /// How long it is, in minutes (300: five hours; 10 080: a week).
    pub minutes: u32,
    /// When it starts over, in Unix seconds.
    pub resets_at: i64,
}

impl LimitWindow {
    /// Its length, short: `5h`, `wk`, `3d`.
    pub fn short(&self) -> String {
        match self.minutes {
            10_080 => "wk".into(),
            m if m >= 1440 && m % 1440 == 0 => format!("{}d", m / 1440),
            m if m >= 60 && m % 60 == 0 => format!("{}h", m / 60),
            m => format!("{m}m"),
        }
    }

    /// Its length, as a sentence names it: `5-hour`, `weekly`, `3-day`.
    pub fn long(&self) -> String {
        match self.minutes {
            10_080 => "weekly".into(),
            m if m >= 1440 && m % 1440 == 0 => format!("{}-day", m / 1440),
            m if m >= 60 && m % 60 == 0 => format!("{}-hour", m / 60),
            m => format!("{m}-minute"),
        }
    }

    /// How long until it starts over, as of `now` (Unix seconds): `2 h 10 min`, `3 d 4 h`.
    pub fn resets_in(&self, now: i64) -> String {
        let minutes = (self.resets_at - now).max(0).div_euclid(60);
        let (days, hours, mins) = (minutes / 1440, minutes % 1440 / 60, minutes % 60);
        match (days, hours) {
            (0, 0) => format!("{} min", mins.max(1)),
            (0, h) => format!("{h} h {mins} min"),
            (d, h) => format!("{d} d {h} h"),
        }
    }
}

/// A subscription's limits: its windows, shortest first. Empty when it reports none.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Limits {
    pub windows: Vec<LimitWindow>,
}

#[cfg(test)]
mod tests {
    use super::LimitWindow;

    fn window(minutes: u32, resets_at: i64) -> LimitWindow {
        LimitWindow { used_percent: 0, minutes, resets_at }
    }

    #[test]
    fn windows_are_named_by_their_length() {
        assert_eq!((window(300, 0).short(), window(300, 0).long()), ("5h".into(), "5-hour".into()));
        assert_eq!((window(10_080, 0).short(), window(10_080, 0).long()), ("wk".into(), "weekly".into()));
        assert_eq!((window(4320, 0).short(), window(4320, 0).long()), ("3d".into(), "3-day".into()));
        assert_eq!(window(90, 0).short(), "90m");
    }

    #[test]
    fn the_reset_reads_in_days_hours_or_minutes() {
        assert_eq!(window(300, 7800).resets_in(0), "2 h 10 min");
        assert_eq!(window(10_080, 3 * 86_400 + 4 * 3600 + 59).resets_in(0), "3 d 4 h");
        assert_eq!(window(300, 30).resets_in(0), "1 min", "under a minute says one");
        assert_eq!(window(300, 0).resets_in(100), "1 min", "already past");
    }
}
