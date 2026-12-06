//! Catalogue codes.

use crate::error::{ParseError, Reason, ValueKind};
use core::fmt;
use core::str::FromStr;

/// A catalogue code: the id of a value in the export's catalogue (`Katalogwerte`).
///
/// Fields such as `Hauptausrichtung` or `Energietraeger` hold codes, not labels. Ids are
/// unique across all categories, so a code alone resolves to its label and category through
/// [`Catalogue`](crate::Catalogue).
///
/// ```
/// let c: mastr::Code = "699".parse()?;
/// assert_eq!(c, mastr::Code(699));
/// # Ok::<(), mastr::ParseError>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Code(pub u32);

impl Code {
    /// The id.
    pub const fn get(self) -> u32 {
        self.0
    }
}

impl FromStr for Code {
    type Err = ParseError;

    fn from_str(s: &str) -> Result<Self, ParseError> {
        if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
            return Err(ParseError::new(ValueKind::Code, Reason::Shape));
        }
        s.parse().map(Code).map_err(|_| ParseError::new(ValueKind::Code, Reason::Overflow))
    }
}

impl fmt::Display for Code {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0, f)
    }
}

#[cfg(feature = "serde")]
impl serde::Serialize for Code {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_u32(self.0)
    }
}

#[cfg(feature = "serde")]
impl<'de> serde::Deserialize<'de> for Code {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        u32::deserialize(d).map(Code)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes() {
        assert_eq!("699".parse(), Ok(Code(699)));
        assert_eq!("4294967295".parse(), Ok(Code(u32::MAX)));
        for s in ["", "-1", "+1", "4294967296", "6 99", "0x10"] {
            assert!(s.parse::<Code>().is_err(), "{s}");
        }
    }
}
