//! Calendar days, for counting tokens by the day they were used. The core has no clock: the app
//! says what day it is where the user is ([`crate::Session::date_run`]).

use std::fmt;

use crate::Usage;

/// A calendar day, as days since 1970-01-01 (negative before it).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Day(pub i32);

impl Day {
    /// The day `year`-`month`-`day` (month and day from 1); out-of-range parts roll over.
    pub fn from_ymd(year: i32, month: u32, day: u32) -> Day {
        // Howard Hinnant's `days_from_civil`, on a year that starts in March.
        let year = if month <= 2 { year - 1 } else { year };
        let era = year.div_euclid(400);
        let yoe = year.rem_euclid(400);
        let month = i32::try_from(month).unwrap_or(1);
        let mp = (month + 9) % 12;
        let doy = (153 * mp + 2) / 5 + i32::try_from(day).unwrap_or(1) - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        Day(era * 146_097 + doe - 719_468)
    }

    /// Its year, month (1–12) and day of the month (1–31).
    pub fn ymd(self) -> (i32, u32, u32) {
        // Hinnant's `civil_from_days`.
        let z = self.0 + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z.rem_euclid(146_097);
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let day = doy - (153 * mp + 2) / 5 + 1;
        let month = if mp < 10 { mp + 3 } else { mp - 9 };
        let year = yoe + era * 400 + i32::from(month <= 2);
        (year, u32::try_from(month).unwrap_or(1), u32::try_from(day).unwrap_or(1))
    }

    /// The day `n` days later (earlier, if negative).
    pub fn plus(self, n: i32) -> Day {
        Day(self.0 + n)
    }
}

/// `2026-12-09`.
impl fmt::Display for Day {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (y, m, d) = self.ymd();
        write!(f, "{y:04}-{m:02}-{d:02}")
    }
}

/// Tokens a session used on one day, with one model (`None`: runs billed to no model, such as
/// an account's or the simulated agent's).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DayUsage {
    pub day: Day,
    /// Provider and model.
    pub model: Option<(String, String)>,
    pub usage: Usage,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_go_to_and_from_the_calendar() {
        assert_eq!(Day::from_ymd(1970, 1, 1), Day(0));
        assert_eq!(Day::from_ymd(2000, 3, 1).ymd(), (2000, 3, 1));
        assert_eq!(Day::from_ymd(2024, 2, 29).plus(1).ymd(), (2024, 3, 1), "a leap year");
        assert_eq!(Day::from_ymd(2026, 12, 31).plus(1).ymd(), (2027, 1, 1));
        assert_eq!(Day(-1).ymd(), (1969, 12, 31));
        for n in -800_000..800_000 {
            let (y, m, d) = Day(n).ymd();
            assert_eq!(Day::from_ymd(y, m, d), Day(n));
        }
        assert_eq!(Day::from_ymd(2026, 12, 9).to_string(), "2026-12-09");
    }
}
