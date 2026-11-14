//! Cron expressions, as a routine's schedule gives them: five fields,
//! minute (0-59), hour (0-23), day of the month (1-31), month (1-12) and
//! day of the week (0-7, where 0 and 7 are Sunday). A field is `*`, or a
//! list of values and ranges (`1,5-9`), each optionally stepped (`*/15`,
//! `1-30/2`). As in Vixie cron, if both day fields are restricted, a day
//! that matches either matches.

use std::str::FromStr;

use jiff::{
    Timestamp,
    civil::{Date, DateTime},
    tz::TimeZone,
};

/// A parsed cron expression.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Cron {
    /// Bit `i` set if value `i` matches.
    minutes: u64,
    hours: u64,
    days: u64,
    months: u64,
    weekdays: u64,
    /// Whether each day field is `*`.
    any_day: bool,
    any_weekday: bool,
}

/// Not a cron expression.
#[derive(Debug, Eq, PartialEq, thiserror::Error)]
#[error("Invalid cron expression: {0}")]
pub struct InvalidCron(&'static str);

impl Cron {
    /// How far ahead to look for a match before giving up, as for an
    /// expression that names the 31st of February.
    const HORIZON_DAYS: usize = 4 * 366;

    /// The first time after `after` that the expression matches in `tz`.
    /// A time that a change of offset skips is taken as the time after the
    /// gap, and one it repeats as the first.
    pub fn next(&self, after: Timestamp, tz: &TimeZone) -> Option<Timestamp> {
        self.nearest(after, tz, true)
    }

    /// The last time at or before `until` that the expression matches in
    /// `tz`, taking times as [`Self::next`] does.
    pub fn last(&self, until: Timestamp, tz: &TimeZone) -> Option<Timestamp> {
        self.nearest(until, tz, false)
    }

    /// The nearest match after `from` if `later`, else at or before it.
    fn nearest(
        &self,
        from: Timestamp,
        tz: &TimeZone,
        later: bool,
    ) -> Option<Timestamp> {
        let mut date = from.to_zoned(tz.clone()).date();
        for _ in 0..Self::HORIZON_DAYS {
            if self.matches_day(date) {
                let minutes = self.minutes;
                let mut times = Self::bits(self.hours).flat_map(|hour| {
                    Self::bits(minutes).map(move |minute| (hour, minute))
                });
                let matches = |(hour, minute): (u32, u32)| {
                    let time =
                        jiff::civil::time(hour as i8, minute as i8, 0, 0);
                    let zoned = DateTime::from_parts(date, time)
                        .to_zoned(tz.clone())
                        .ok()?;
                    let at = zoned.timestamp();
                    let fits = if later { at > from } else { at <= from };
                    fits.then_some(at)
                };
                let found = match later {
                    true => times.find_map(matches),
                    false => times.rev().find_map(matches),
                };
                if found.is_some() {
                    return found;
                }
            }
            date = match later {
                true => date.tomorrow(),
                false => date.yesterday(),
            }
            .ok()?;
        }
        None
    }

    fn matches_day(&self, date: Date) -> bool {
        let month = Self::has(self.months, date.month() as u32);
        let day = Self::has(self.days, date.day() as u32);
        let weekday = Self::has(
            self.weekdays,
            date.weekday().to_sunday_zero_offset() as u32,
        );
        let day = match (self.any_day, self.any_weekday) {
            (false, false) => day || weekday,
            _ => day && weekday,
        };
        month && day
    }

    /// A field's values from `min` to `max`, as bits.
    fn field(s: &str, min: u32, max: u32) -> Result<u64, InvalidCron> {
        let mut bits = 0u64;
        for part in s.split(',') {
            let (range, step) = match part.split_once('/') {
                Some((range, step)) => {
                    let step = step
                        .parse::<u32>()
                        .map_err(|_| InvalidCron("Bad step"))?;
                    if step == 0 {
                        return Err(InvalidCron("A step of zero"));
                    }
                    (range, step)
                }
                None => (part, 1),
            };
            let (start, end) = match range {
                "*" => (min, max),
                range => {
                    let value = |s: &str| {
                        s.parse::<u32>().map_err(|_| InvalidCron("Bad value"))
                    };
                    match range.split_once('-') {
                        Some((start, end)) => (value(start)?, value(end)?),
                        None => (value(range)?, value(range)?),
                    }
                }
            };
            if start < min || end > max || start > end {
                return Err(InvalidCron("A value out of range"));
            }
            for value in (start..=end).step_by(step as usize) {
                bits |= 1 << value;
            }
        }
        Ok(bits)
    }

    fn has(bits: u64, value: u32) -> bool {
        bits & (1 << value) != 0
    }

    /// The values whose bits are set, in order.
    fn bits(bits: u64) -> impl DoubleEndedIterator<Item = u32> {
        (0..64).filter(move |value| Self::has(bits, *value))
    }
}

impl FromStr for Cron {
    type Err = InvalidCron;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let fields = s.split_whitespace().collect::<Vec<_>>();
        let [minutes, hours, days, months, weekdays] = fields[..] else {
            return Err(InvalidCron("Not five fields"));
        };
        let mut weekday_bits = Self::field(weekdays, 0, 7)?;
        // Sunday is 0 and 7.
        if Self::has(weekday_bits, 7) {
            weekday_bits |= 1;
        }
        Ok(Self {
            minutes: Self::field(minutes, 0, 59)?,
            hours: Self::field(hours, 0, 23)?,
            days: Self::field(days, 1, 31)?,
            months: Self::field(months, 1, 12)?,
            weekdays: weekday_bits & 0x7f,
            any_day: days == "*",
            any_weekday: weekdays == "*",
        })
    }
}

#[cfg(test)]
mod test {
    use super::*;

    fn next(expr: &str, after: &str, tz: &str) -> String {
        let cron = Cron::from_str(expr).unwrap();
        let tz = TimeZone::get(tz).unwrap();
        let after = after.parse::<Timestamp>().unwrap();
        let next = cron.next(after, &tz).unwrap();
        next.to_zoned(tz).to_string()
    }

    #[test]
    fn next_matches() {
        let berlin = "Europe/Berlin";
        // Every day at 9:00, from before and after it.
        assert_eq!(
            next("0 9 * * *", "2026-11-13T07:00:00Z", berlin),
            "2026-11-13T09:00:00+01:00[Europe/Berlin]",
        );
        assert_eq!(
            next("0 9 * * *", "2026-11-13T08:00:00Z", berlin),
            "2026-11-14T09:00:00+01:00[Europe/Berlin]",
        );
        // Every 15 minutes; strictly after.
        assert_eq!(
            next("*/15 * * * *", "2026-11-13T08:15:00Z", "UTC"),
            "2026-11-13T08:30:00+00:00[UTC]",
        );
        // Weekdays at 8:30: from a Friday evening to Monday.
        assert_eq!(
            next("30 8 * * 1-5", "2026-11-13T20:00:00Z", "UTC"),
            "2026-11-16T08:30:00+00:00[UTC]",
        );
        // Sunday as 7.
        assert_eq!(
            next("0 12 * * 7", "2026-11-13T20:00:00Z", "UTC"),
            "2026-11-15T12:00:00+00:00[UTC]",
        );
        // Both day fields: the 1st, or any Monday.
        assert_eq!(
            next("0 0 1 * 1", "2026-11-13T20:00:00Z", "UTC"),
            "2026-11-16T00:00:00+00:00[UTC]",
        );
        // 2:30 on the night clocks spring forward is taken after the gap.
        assert_eq!(
            next("30 2 * * *", "2027-03-28T00:00:00Z", berlin),
            "2027-03-28T03:30:00+02:00[Europe/Berlin]",
        );
        // The 31st of February never comes.
        let cron = Cron::from_str("0 0 31 2 *").unwrap();
        let after = "2026-01-01T00:00:00Z".parse().unwrap();
        assert_eq!(cron.next(after, &TimeZone::UTC), None);
    }

    #[test]
    fn last_matches() {
        let last = |expr: &str, until: &str| {
            let cron = Cron::from_str(expr).unwrap();
            let until = until.parse::<Timestamp>().unwrap();
            let last = cron.last(until, &TimeZone::UTC).unwrap();
            last.to_string()
        };
        // Every day at 9:00: from after it, at it, and from before it.
        let daily = "0 9 * * *";
        assert_eq!(last(daily, "2026-11-13T10:00:00Z"), "2026-11-13T09:00:00Z");
        assert_eq!(last(daily, "2026-11-13T09:00:00Z"), "2026-11-13T09:00:00Z");
        assert_eq!(last(daily, "2026-11-13T08:59:59Z"), "2026-11-12T09:00:00Z");
        // Every 15 minutes.
        let quarters = "*/15 * * * *";
        assert_eq!(
            last(quarters, "2026-11-13T08:44:00Z"),
            "2026-11-13T08:30:00Z",
        );
        // Weekdays at 8:30: from a Sunday back to Friday.
        let weekdays = "30 8 * * 1-5";
        assert_eq!(
            last(weekdays, "2026-11-15T20:00:00Z"),
            "2026-11-13T08:30:00Z",
        );
        // The 31st of February never came.
        let cron = Cron::from_str("0 0 31 2 *").unwrap();
        let until = "2026-01-01T00:00:00Z".parse().unwrap();
        assert_eq!(cron.last(until, &TimeZone::UTC), None);
    }

    #[test]
    fn invalid_expressions() {
        for expr in [
            "",
            "* * * *",
            "* * * * * *",
            "60 * * * *",
            "* 24 * * *",
            "* * 0 * *",
            "* * * 13 *",
            "* * * * 8",
            "*/0 * * * *",
            "5-1 * * * *",
            "a * * * *",
        ] {
            Cron::from_str(expr).unwrap_err();
        }
    }
}
