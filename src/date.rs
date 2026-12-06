//! Dates and timestamps, as written: no time zone is invented.

use crate::error::{ParseError, Reason, ValueKind};
use core::cmp::Ordering;
use core::fmt;
use core::hash::{Hash, Hasher};
use core::str::FromStr;

/// A calendar date, `YYYY-MM-DD`, years 0001 to 9999.
///
/// ```
/// let d: mastr::Date = "2024-02-29".parse()?;
/// assert_eq!((d.year(), d.month(), d.day()), (2024, 2, 29));
/// assert!("2023-02-29".parse::<mastr::Date>().is_err());
/// # Ok::<(), mastr::ParseError>(())
/// ```
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Date {
    year: u16,
    month: u8,
    day: u8,
}

impl Date {
    /// The date, if it exists.
    pub const fn new(year: u16, month: u8, day: u8) -> Option<Date> {
        if year == 0 || year > 9999 || month == 0 || month > 12 || day == 0 || day > days_in(year, month) {
            return None;
        }
        Some(Date { year, month, day })
    }

    /// The year.
    pub const fn year(&self) -> u16 {
        self.year
    }

    /// The month, 1 to 12.
    pub const fn month(&self) -> u8 {
        self.month
    }

    /// The day of the month, from 1.
    pub const fn day(&self) -> u8 {
        self.day
    }
}

const fn days_in(year: u16, month: u8) -> u8 {
    match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// `n` ASCII digits as a number, or `None`.
fn digits(b: &[u8]) -> Option<u32> {
    if b.is_empty() || !b.iter().all(u8::is_ascii_digit) {
        return None;
    }
    Some(b.iter().fold(0, |n, d| n * 10 + u32::from(d - b'0')))
}

fn parse_date(b: &[u8], kind: ValueKind) -> Result<Date, ParseError> {
    let shape = ParseError::new(kind, Reason::Shape);
    if b.len() != 10 || b.get(4) != Some(&b'-') || b.get(7) != Some(&b'-') {
        return Err(shape);
    }
    let y = b.get(0..4).and_then(digits).ok_or(shape)?;
    let m = b.get(5..7).and_then(digits).ok_or(shape)?;
    let d = b.get(8..10).and_then(digits).ok_or(shape)?;
    Date::new(y as u16, m as u8, d as u8).ok_or(ParseError::new(kind, Reason::Range))
}

impl FromStr for Date {
    type Err = ParseError;

    fn from_str(s: &str) -> Result<Self, ParseError> {
        parse_date(s.as_bytes(), ValueKind::Date)
    }
}

impl fmt::Display for Date {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

impl fmt::Debug for Date {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Date({self})")
    }
}

/// A local timestamp, `YYYY-MM-DDThh:mm:ss` with 0 to 7 fractional digits (100 ns ticks),
/// as the register writes it: without a time zone, and none is added.
///
/// The number of fractional digits is kept, so the text round-trips. Equality and order are
/// by instant (`…:51.40 == …:51.4`).
///
/// ```
/// let t: mastr::DateTime = "2022-04-05T15:55:51.4288364".parse()?;
/// assert_eq!((t.hour(), t.minute(), t.second(), t.ticks()), (15, 55, 51, 4288364));
/// assert_eq!(t.to_string(), "2022-04-05T15:55:51.4288364");
/// assert!("2022-04-05T15:55:51Z".parse::<mastr::DateTime>().is_err());
/// # Ok::<(), mastr::ParseError>(())
/// ```
#[derive(Clone, Copy)]
pub struct DateTime {
    date: Date,
    hour: u8,
    minute: u8,
    second: u8,
    ticks: u32,
    frac_digits: u8,
}

impl DateTime {
    /// The date.
    pub const fn date(&self) -> Date {
        self.date
    }

    /// The hour, 0 to 23.
    pub const fn hour(&self) -> u8 {
        self.hour
    }

    /// The minute, 0 to 59.
    pub const fn minute(&self) -> u8 {
        self.minute
    }

    /// The second, 0 to 59.
    pub const fn second(&self) -> u8 {
        self.second
    }

    /// The fraction of the second in 100 ns ticks, 0 to 9 999 999.
    pub const fn ticks(&self) -> u32 {
        self.ticks
    }

    /// The number of fractional digits written, 0 to 7.
    pub const fn frac_digits(&self) -> u8 {
        self.frac_digits
    }

    fn key(&self) -> (Date, u8, u8, u8, u32) {
        (self.date, self.hour, self.minute, self.second, self.ticks)
    }
}

impl PartialEq for DateTime {
    fn eq(&self, other: &Self) -> bool {
        self.key() == other.key()
    }
}

impl Eq for DateTime {}

impl Hash for DateTime {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.key().hash(state);
    }
}

impl Ord for DateTime {
    fn cmp(&self, other: &Self) -> Ordering {
        self.key().cmp(&other.key())
    }
}

impl PartialOrd for DateTime {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl FromStr for DateTime {
    type Err = ParseError;

    fn from_str(s: &str) -> Result<Self, ParseError> {
        let kind = ValueKind::DateTime;
        let shape = ParseError::new(kind, Reason::Shape);
        let range = ParseError::new(kind, Reason::Range);
        let b = s.as_bytes();
        if b.len() < 19 || b.get(10) != Some(&b'T') || b.get(13) != Some(&b':') || b.get(16) != Some(&b':') {
            return Err(shape);
        }
        let date = parse_date(b.get(..10).ok_or(shape)?, kind)?;
        let hour = b.get(11..13).and_then(digits).ok_or(shape)?;
        let minute = b.get(14..16).and_then(digits).ok_or(shape)?;
        let second = b.get(17..19).and_then(digits).ok_or(shape)?;
        let (ticks, frac_digits) = match b.get(19..) {
            Some([]) | None => (0, 0),
            Some([b'.', frac @ ..]) if (1..=7).contains(&frac.len()) => {
                let n = digits(frac).ok_or(shape)?;
                (n * 10u32.pow(7 - frac.len() as u32), frac.len() as u8)
            }
            Some(_) => return Err(shape),
        };
        if hour > 23 || minute > 59 || second > 59 {
            return Err(range);
        }
        Ok(DateTime {
            date,
            hour: hour as u8,
            minute: minute as u8,
            second: second as u8,
            ticks,
            frac_digits,
        })
    }
}

impl fmt::Display for DateTime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}T{:02}:{:02}:{:02}", self.date, self.hour, self.minute, self.second)?;
        if self.frac_digits > 0 {
            let shift = 10u32.pow(7 - u32::from(self.frac_digits));
            write!(f, ".{:0width$}", self.ticks / shift, width = usize::from(self.frac_digits))?;
        }
        Ok(())
    }
}

impl fmt::Debug for DateTime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "DateTime({self})")
    }
}

#[cfg(feature = "serde")]
mod serde_impls {
    use super::{Date, DateTime};
    use crate::serde_str::{Visitor, serialize_display};

    impl serde::Serialize for Date {
        fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
            serialize_display::<_, 10, _>(self, s)
        }
    }

    impl<'de> serde::Deserialize<'de> for Date {
        fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
            d.deserialize_str(Visitor::<Date>::new())
        }
    }

    impl serde::Serialize for DateTime {
        fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
            serialize_display::<_, 27, _>(self, s)
        }
    }

    impl<'de> serde::Deserialize<'de> for DateTime {
        fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
            d.deserialize_str(Visitor::<DateTime>::new())
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    extern crate std;
    use std::string::ToString;

    #[test]
    fn dates() {
        for s in ["2024-02-29", "0001-01-01", "9999-12-31", "2000-02-29"] {
            assert_eq!(s.parse::<Date>().unwrap().to_string(), s);
        }
        for s in [
            "2023-02-29",
            "1900-02-29",
            "0000-01-01",
            "2024-13-01",
            "2024-04-31",
            "205-12-06",
            "2024-1-01",
            "2024/01/01",
            "2024-01-01T00:00:00",
            "+024-01-01",
        ] {
            assert!(s.parse::<Date>().is_err(), "{s}");
        }
    }

    #[test]
    fn timestamps() {
        for s in [
            "2022-04-05T15:55:51.4288364",
            "2022-04-05T15:55:51",
            "2022-04-05T00:00:00.1",
            "2022-04-05T23:59:59.000",
        ] {
            assert_eq!(s.parse::<DateTime>().unwrap().to_string(), s);
        }
        for s in [
            "2022-04-05T24:00:00",
            "2022-04-05T15:55:51Z",
            "2022-04-05T15:55:51+01:00",
            "2022-04-05T15:55:51.",
            "2022-04-05T15:55:51.12345678",
            "2022-04-05 15:55:51",
            "2022-04-05T15:55",
        ] {
            assert!(s.parse::<DateTime>().is_err(), "{s}");
        }
        let a: DateTime = "2022-04-05T15:55:51.40".parse().unwrap();
        let b: DateTime = "2022-04-05T15:55:51.4".parse().unwrap();
        assert_eq!(a, b);
        assert_eq!(a.to_string(), "2022-04-05T15:55:51.40");
    }
}
