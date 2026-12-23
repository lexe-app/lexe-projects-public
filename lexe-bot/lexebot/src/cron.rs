//! Cron expressions, as a routine's schedule gives them: five fields,
//! minute (0-59), hour (0-23), day of the month (1-31), month (1-12) and
//! day of the week (0-7, where 0 and 7 are Sunday). A field is `*`, or a
//! list of values and ranges (`1,5-9`), each optionally stepped (`*/15`,
//! `1-30/2`). As in Vixie cron, if both day fields are restricted, a day
//! that matches either matches.

use std::{
    fmt::{self, Display, Formatter},
    num::IntErrorKind,
    str::FromStr,
};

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

/// Why a text isn't a cron expression. Its words are the whole refusal of
/// a routine's `cron`, for the model to try again by.
#[derive(Debug, Eq, PartialEq, thiserror::Error)]
pub enum InvalidCron {
    /// It has this many fields.
    Count(usize),
    /// `field`, given as `text`, is the first that is wrong.
    Field {
        field: Field,
        text: String,
        fault: Fault,
    },
}

/// One of the five fields, which takes values from `min` to `max`.
#[derive(Debug, Eq, PartialEq)]
pub struct Field {
    name: &'static str,
    min: u32,
    max: u32,
}

/// What is wrong with a field.
#[derive(Debug, Eq, PartialEq)]
pub enum Fault {
    /// This part of it isn't a number, where one is needed.
    NotANumber(String),
    /// A value is under the field's least or over its most.
    OutOfRange,
    /// A range runs from the larger number to the smaller.
    Backwards,
    /// A step isn't a number, or is zero.
    Step,
}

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
            return Err(InvalidCron::Count(fields.len()));
        };
        // In the order written, so that the first wrong field is refused.
        let minute_bits = Field::MINUTE.read(minutes)?;
        let hour_bits = Field::HOUR.read(hours)?;
        let day_bits = Field::DAY.read(days)?;
        let month_bits = Field::MONTH.read(months)?;
        let mut weekday_bits = Field::WEEKDAY.read(weekdays)?;
        // Sunday is 0 and 7.
        if Self::has(weekday_bits, 7) {
            weekday_bits |= 1;
        }
        Ok(Self {
            minutes: minute_bits,
            hours: hour_bits,
            days: day_bits,
            months: month_bits,
            weekdays: weekday_bits & 0x7f,
            any_day: days == "*",
            any_weekday: weekdays == "*",
        })
    }
}

impl Field {
    const MINUTE: Self = Self::new("minute", 0, 59);
    const HOUR: Self = Self::new("hour", 0, 23);
    const DAY: Self = Self::new("day of month", 1, 31);
    const MONTH: Self = Self::new("month", 1, 12);
    const WEEKDAY: Self = Self::new("day of week", 0, 7);

    const fn new(name: &'static str, min: u32, max: u32) -> Self {
        Self { name, min, max }
    }

    /// The values that `text` names, as bits.
    fn read(self, text: &str) -> Result<u64, InvalidCron> {
        self.bits(text).map_err(|fault| InvalidCron::Field {
            field: self,
            text: text.to_owned(),
            fault,
        })
    }

    fn bits(&self, text: &str) -> Result<u64, Fault> {
        let mut bits = 0u64;
        for part in text.split(',') {
            let (range, step) = match part.split_once('/') {
                Some((range, step)) => match step.parse::<u32>() {
                    Ok(0) | Err(_) => return Err(Fault::Step),
                    Ok(step) => (range, step),
                },
                None => (part, 1),
            };
            let (start, end) = match range.split_once('-') {
                _ if range == "*" => (self.min, self.max),
                Some((start, end)) => (self.value(start)?, self.value(end)?),
                None => {
                    let value = self.value(range)?;
                    (value, value)
                }
            };
            if start > end {
                return Err(Fault::Backwards);
            }
            for value in (start..=end).step_by(step as usize) {
                bits |= 1 << value;
            }
        }
        Ok(bits)
    }

    /// The value that `text`, one end of a range or a value alone, gives.
    fn value(&self, text: &str) -> Result<u32, Fault> {
        match text.parse::<u32>() {
            Ok(value) if (self.min..=self.max).contains(&value) => Ok(value),
            Ok(_) => Err(Fault::OutOfRange),
            Err(e) if *e.kind() == IntErrorKind::PosOverflow =>
                Err(Fault::OutOfRange),
            Err(_) => Err(Fault::NotANumber(text.to_owned())),
        }
    }
}

impl Display for InvalidCron {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let (field, text, fault) = match self {
            Self::Count(count) => {
                let fields = if *count == 1 { "field" } else { "fields" };
                return write!(
                    f,
                    "`cron` has {count} {fields}, and takes five: minute, \
                     hour, day of month, month and day of week, as in \
                     \"0 9 * * 1-5\"."
                );
            }
            Self::Field { field, text, fault } => (field, text, fault),
        };
        let Field { name, min, max } = field;
        write!(f, "`cron`'s {name} is \"{text}\"")?;
        match fault {
            Fault::NotANumber(part) => write!(
                f,
                ", and \"{part}\" isn't a number: give numbers only, {min} \
                 to {max}, as in 1-5."
            ),
            Fault::OutOfRange => write!(f, ": give {min} to {max}."),
            Fault::Backwards => write!(
                f,
                ": a range runs from the smaller number to the larger."
            ),
            Fault::Step =>
                write!(f, ": a step is a number from 1, as in */15."),
        }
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

    /// A refusal names the first wrong field in the order written, what it
    /// was given as and what to give instead.
    #[test]
    fn refusals() {
        let count = |count: &str| {
            format!(
                "`cron` has {count}, and takes five: minute, hour, day of \
                 month, month and day of week, as in \"0 9 * * 1-5\"."
            )
        };
        let field = |refusal: &str| format!("`cron`'s {refusal}");
        let step = "a step is a number from 1, as in */15.";
        let cases = [
            // A wrong count of fields.
            ("", count("0 fields")),
            ("@daily", count("1 field")),
            ("0 9 * *", count("4 fields")),
            ("0 9 * * * *", count("6 fields")),
            // A part that isn't a number.
            (
                "0 9 * * MON-FRI",
                field(
                    "day of week is \"MON-FRI\", and \"MON\" isn't a \
                     number: give numbers only, 0 to 7, as in 1-5.",
                ),
            ),
            (
                "0 9 ? * 1",
                field(
                    "day of month is \"?\", and \"?\" isn't a number: give \
                     numbers only, 1 to 31, as in 1-5.",
                ),
            ),
            (
                "0 9 * 1,,3 *",
                field(
                    "month is \"1,,3\", and \"\" isn't a number: give \
                     numbers only, 1 to 12, as in 1-5.",
                ),
            ),
            // Out of range, at each field's ends.
            ("60 * * * *", field("minute is \"60\": give 0 to 59.")),
            ("0 25 * * *", field("hour is \"25\": give 0 to 23.")),
            ("* * 0 * *", field("day of month is \"0\": give 1 to 31.")),
            ("* * * 1-13 *", field("month is \"1-13\": give 1 to 12.")),
            ("* * * * 8", field("day of week is \"8\": give 0 to 7.")),
            (
                "* 99999999999 * * *",
                field("hour is \"99999999999\": give 0 to 23."),
            ),
            // A range that runs backwards.
            (
                "0 9 20-10 * *",
                field(
                    "day of month is \"20-10\": a range runs from the \
                     smaller number to the larger.",
                ),
            ),
            // A step that isn't a number, or is zero.
            ("*/0 * * * *", field(&format!("minute is \"*/0\": {step}"))),
            ("0 */x * * *", field(&format!("hour is \"*/x\": {step}"))),
            // Of two wrong fields, the first.
            ("0 25 * * MON", field("hour is \"25\": give 0 to 23.")),
        ];
        for (expr, refusal) in cases {
            let refused = Cron::from_str(expr).unwrap_err();
            assert_eq!(refused.to_string(), refusal, "{expr}");
        }
    }
}
