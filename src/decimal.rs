//! Exact decimals.

use crate::error::{ParseError, Reason, ValueKind};
use core::cmp::Ordering;
use core::fmt;
use core::hash::{Hash, Hasher};
use core::str::FromStr;

/// An exact decimal number, as the export writes power, energy and coordinates.
///
/// The schemas declare these fields `xs:float`, but the export writes up to ten significant
/// digits, which a `f32` cannot hold. `Decimal` keeps the digits: a mantissa and the number
/// of digits after the point, so `2935.600` displays `2935.600`. Equality and order are by
/// value (`1.50 == 1.5`).
///
/// The form is `-?[0-9]+(\.[0-9]+)?` with at most 18 fractional digits and a mantissa that
/// fits an `i64`. Exponents, a leading `+` and a bare `.5` or `5.` are refused. Every value
/// of the published export displays byte-identically; redundant leading zeros (`007.5`) and
/// negative zero display canonically (`7.5`, `0`).
///
/// ```
/// use mastr::Decimal;
///
/// let p: Decimal = "2935.600".parse()?;
/// assert_eq!(p.to_string(), "2935.600");
/// assert_eq!((p.mantissa(), p.scale()), (2935600, 3));
/// assert_eq!(p.to_f64(), 2935.6);
/// assert_eq!(p, "2935.6".parse()?);
/// # Ok::<(), mastr::ParseError>(())
/// ```
#[derive(Clone, Copy)]
pub struct Decimal {
    mantissa: i64,
    scale: u8,
}

const MAX_SCALE: u8 = 18;

impl Decimal {
    /// The value `mantissa × 10^-scale`, or `None` for a scale above 18.
    pub const fn new(mantissa: i64, scale: u8) -> Option<Decimal> {
        if scale > MAX_SCALE { None } else { Some(Decimal { mantissa, scale }) }
    }

    /// The digits as an integer: `2935.600` → `2935600`.
    pub const fn mantissa(&self) -> i64 {
        self.mantissa
    }

    /// The number of digits after the point: `2935.600` → 3.
    pub const fn scale(&self) -> u8 {
        self.scale
    }

    /// The nearest `f64`.
    pub fn to_f64(&self) -> f64 {
        let mut buf = [0u8; 24];
        // The canonical text parses to the correctly rounded f64.
        self.write(&mut buf).parse().unwrap_or(f64::NAN)
    }

    /// The canonical text, written into `buf`.
    fn write<'a>(&self, buf: &'a mut [u8; 24]) -> &'a str {
        let mut digits = [0u8; 20];
        let mut n = self.mantissa.unsigned_abs();
        let mut len = 0;
        loop {
            if let Some(d) = digits.get_mut(len) {
                *d = b'0' + (n % 10) as u8;
            }
            len += 1;
            n /= 10;
            if n == 0 {
                break;
            }
        }
        let scale = usize::from(self.scale);
        // Pad with zeros so there is at least one digit before the point.
        while len <= scale {
            if let Some(d) = digits.get_mut(len) {
                *d = b'0';
            }
            len += 1;
        }
        let mut out = 0;
        let mut push = |b: u8| {
            if let Some(slot) = buf.get_mut(out) {
                *slot = b;
                out += 1;
            }
        };
        if self.mantissa < 0 {
            push(b'-');
        }
        for i in (0..len).rev() {
            push(digits.get(i).copied().unwrap_or(b'0'));
            if i == scale && scale > 0 {
                push(b'.');
            }
        }
        core::str::from_utf8(buf.get(..out).unwrap_or(&[])).unwrap_or("")
    }

    /// Mantissa and scale with trailing fractional zeros removed: the value's identity.
    fn normal(&self) -> (i64, u8) {
        let (mut m, mut s) = (self.mantissa, self.scale);
        while s > 0 && m % 10 == 0 {
            m /= 10;
            s -= 1;
        }
        (m, s)
    }
}

impl PartialEq for Decimal {
    fn eq(&self, other: &Self) -> bool {
        self.normal() == other.normal()
    }
}

impl Eq for Decimal {}

impl Hash for Decimal {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.normal().hash(state);
    }
}

impl Ord for Decimal {
    fn cmp(&self, other: &Self) -> Ordering {
        // Scale both to the larger scale in i128: 19 digits × 10^18 fits.
        let s = self.scale.max(other.scale);
        let a = i128::from(self.mantissa) * 10i128.pow(u32::from(s - self.scale));
        let b = i128::from(other.mantissa) * 10i128.pow(u32::from(s - other.scale));
        a.cmp(&b)
    }
}

impl PartialOrd for Decimal {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl FromStr for Decimal {
    type Err = ParseError;

    fn from_str(s: &str) -> Result<Self, ParseError> {
        let shape = ParseError::new(ValueKind::Decimal, Reason::Shape);
        let overflow = ParseError::new(ValueKind::Decimal, Reason::Overflow);
        let (negative, body) = match s.strip_prefix('-') {
            Some(rest) => (true, rest),
            None => (false, s),
        };
        let (int, frac) = match body.split_once('.') {
            Some((i, f)) => (i, Some(f)),
            None => (body, None),
        };
        let all_digits = |x: &str| !x.is_empty() && x.bytes().all(|b| b.is_ascii_digit());
        if !all_digits(int) || frac.is_some_and(|f| !all_digits(f)) {
            return Err(shape);
        }
        let frac = frac.unwrap_or("");
        if frac.len() > usize::from(MAX_SCALE) {
            return Err(overflow);
        }
        let mut m: i64 = 0;
        for b in int.bytes().chain(frac.bytes()) {
            let d = i64::from(b - b'0');
            // Accumulate negatively so i64::MIN is reachable.
            m = m.checked_mul(10).and_then(|m| m.checked_sub(d)).ok_or(overflow)?;
        }
        let mantissa = if negative { m } else { m.checked_neg().ok_or(overflow)? };
        Ok(Decimal { mantissa, scale: frac.len() as u8 })
    }
}

impl fmt::Display for Decimal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut buf = [0u8; 24];
        f.pad(self.write(&mut buf))
    }
}

impl fmt::Debug for Decimal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Decimal({self})")
    }
}

#[cfg(feature = "serde")]
impl serde::Serialize for Decimal {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut buf = [0u8; 24];
        s.serialize_str(self.write(&mut buf))
    }
}

#[cfg(feature = "serde")]
impl<'de> serde::Deserialize<'de> for Decimal {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        d.deserialize_str(crate::serde_str::Visitor::<Decimal>::new())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    extern crate std;
    use std::string::ToString;

    fn d(s: &str) -> Decimal {
        s.parse().unwrap()
    }

    #[test]
    fn round_trips() {
        for s in [
            "0",
            "2935.600",
            "-12.5",
            "0.005",
            "-0.005",
            "9223372036854775807",
            "-9223372036854775808",
            "0.000000000000000001",
            "51.123456789",
            "100",
        ] {
            assert_eq!(d(s).to_string(), s);
        }
    }

    #[test]
    fn canonical_display() {
        assert_eq!(d("007.5").to_string(), "7.5");
        assert_eq!(d("-0").to_string(), "0");
        assert_eq!(d("-0.00").to_string(), "0.00");
    }

    #[test]
    fn refused() {
        for s in [
            "",
            "+1",
            "1.",
            ".5",
            "1e5",
            "1,5",
            "--1",
            "- 1",
            "1.2.3",
            "9223372036854775808",
            "0.0000000000000000001",
            " 1",
        ] {
            assert!(s.parse::<Decimal>().is_err(), "{s}");
        }
    }

    #[test]
    fn value_semantics() {
        assert_eq!(d("1.50"), d("1.5"));
        assert!(d("1.05") < d("1.5"));
        assert!(d("-2") < d("-1.999"));
        assert_eq!(d("2935.600").to_f64(), 2935.6);
        assert_eq!(d("-9223372036854775808").to_f64(), i64::MIN as f64);
    }
}
