//! The MaStR number: the register's key for every object and actor.

use crate::error::{ParseError, Reason, ValueKind};
use core::fmt;
use core::str::FromStr;

/// A MaStR number: three letters naming the object type, twelve digits, and for a market
/// actor's role an optional two-letter suffix.
///
/// `SEE912345678901` is a power generation unit; `SNB982046657236UN` is a grid operator in
/// the role `UN` (Übertragungsnetzbetreiber). The twelve digits are a version digit, ten
/// random digits and an EAN check digit. The check digit is reported by
/// [`has_valid_check_digit`](Self::has_valid_check_digit) and never enforced: the register
/// holds keys whose check digit fails.
///
/// ```
/// use mastr::{MastrNumber, Object};
///
/// let n: MastrNumber = "SNB982046657236UN".parse()?;
/// assert_eq!(n.prefix(), "SNB");
/// assert_eq!(n.object(), Some(Object::PowerGridOperator));
/// assert_eq!(n.role(), Some("UN"));
/// assert_eq!(n.without_role().to_string(), "SNB982046657236");
/// assert!("SNB91234567890".parse::<MastrNumber>().is_err()); // 11 digits
/// # Ok::<(), mastr::ParseError>(())
/// ```
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MastrNumber {
    bytes: [u8; 17],
    len: u8,
}

const ERR: ParseError = ParseError::new(ValueKind::MastrNumber, Reason::Shape);

impl MastrNumber {
    fn as_str(&self) -> &str {
        // Only ASCII letters and digits are ever stored.
        let bytes = self.bytes.get(..usize::from(self.len)).unwrap_or(&[]);
        core::str::from_utf8(bytes).unwrap_or("")
    }

    /// The three-letter prefix, e.g. `SEE`.
    pub fn prefix(&self) -> &str {
        self.as_str().get(..3).unwrap_or("")
    }

    /// The twelve digits.
    pub fn digits(&self) -> &str {
        self.as_str().get(3..15).unwrap_or("")
    }

    /// The object or market function the prefix names, or `None` for a prefix the
    /// *Nummernkonzept* does not list.
    pub fn object(&self) -> Option<Object> {
        Object::from_prefix(self.prefix())
    }

    /// The market-role suffix, e.g. `UN`, if any.
    pub fn role(&self) -> Option<&str> {
        self.as_str().get(15..17)
    }

    /// The same number without its role suffix.
    pub fn without_role(&self) -> MastrNumber {
        let mut n = *self;
        n.len = 15;
        if let Some(tail) = n.bytes.get_mut(15..) {
            tail.fill(0);
        }
        n
    }

    /// Whether the last digit is the EAN check digit (weights 3 and 1 from the right) of the
    /// eleven before it.
    pub fn has_valid_check_digit(&self) -> bool {
        let digits = self.digits().as_bytes();
        let Some((&check, body)) = digits.split_last() else { return false };
        let sum: u32 = body
            .iter()
            .rev()
            .enumerate()
            .map(|(i, d)| u32::from(d - b'0') * if i % 2 == 0 { 3 } else { 1 })
            .sum();
        (10 - sum % 10) % 10 == u32::from(check - b'0')
    }
}

impl FromStr for MastrNumber {
    type Err = ParseError;

    fn from_str(s: &str) -> Result<Self, ParseError> {
        let b = s.as_bytes();
        if b.len() != 15 && b.len() != 17 {
            return Err(ERR);
        }
        let upper =
            |r: core::ops::Range<usize>| b.get(r).is_some_and(|x| x.iter().all(u8::is_ascii_uppercase));
        let digits = b.get(3..15).is_some_and(|x| x.iter().all(u8::is_ascii_digit));
        if !upper(0..3) || !digits || (b.len() == 17 && !upper(15..17)) {
            return Err(ERR);
        }
        let mut bytes = [0; 17];
        bytes.get_mut(..b.len()).ok_or(ERR)?.copy_from_slice(b);
        Ok(MastrNumber { bytes, len: b.len() as u8 })
    }
}

impl fmt::Display for MastrNumber {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.pad(self.as_str())
    }
}

impl fmt::Debug for MastrNumber {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "MastrNumber({})", self.as_str())
    }
}

macro_rules! objects {
    ($($prefix:literal => $variant:ident: $doc:literal,)*) => {
        /// The object or market function a MaStR number's prefix names (*MaStR-Nummernkonzept*,
        /// 2019).
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        #[non_exhaustive]
        pub enum Object {
            $(#[doc = $doc] $variant,)*
        }

        impl Object {
            /// The object for a prefix, if the *Nummernkonzept* lists it.
            pub fn from_prefix(prefix: &str) -> Option<Object> {
                match prefix {
                    $($prefix => Some(Object::$variant),)*
                    _ => None,
                }
            }

            /// The prefix, e.g. `SEE`.
            pub fn prefix(self) -> &'static str {
                match self {
                    $(Object::$variant => $prefix,)*
                }
            }

            /// Every object, in prefix order.
            pub const ALL: &'static [Object] = &[$(Object::$variant,)*];
        }
    };
}

objects! {
    "ABR" => PlantOperator: "Anlagenbetreiber: a plant operator.",
    "BVI" => AuthorityAssociationInstitution: "Behörde, Verband, Institution.",
    "EEG" => EegPlant: "EEG-Anlage: a plant under the Renewable Energy Sources Act.",
    "GAN" => GasGridConnectionPoint: "Netzanschlusspunkt Gas.",
    "GEE" => GasGenerationUnit: "Gaserzeugungseinheit.",
    "GEL" => GasGenerationLocation: "Gaserzeugungslokation.",
    "GEM" => GasMarketActor: "Marktakteur Gas.",
    "GME" => MigratedGasUnit: "A gas unit migrated from an earlier register.",
    "GNB" => GasGridOperator: "Netzbetreiber Gas.",
    "GNE" => GasGrid: "Gasnetz.",
    "GSE" => GasStorageUnit: "Gasspeichereinheit.",
    "GVE" => GasConsumptionUnit: "Gasverbrauchseinheit.",
    "GVL" => GasConsumptionLocation: "Gasverbrauchslokation.",
    "KWK" => ChpPlant: "KWK-Anlage: a combined heat and power plant.",
    "OMP" => OrganisedMarketPlace: "Organisierter Marktplatz.",
    "SAN" => PowerGridConnectionPoint: "Netzanschlusspunkt Strom.",
    "SEE" => PowerGenerationUnit: "Stromerzeugungseinheit.",
    "SEL" => PowerGenerationLocation: "Stromerzeugungslokation.",
    "SEM" => PowerMarketActor: "Marktakteur Strom.",
    "SGE" => PowerPermit: "Genehmigung Strom.",
    "SME" => MigratedPowerUnit: "A power unit migrated from an earlier register.",
    "SNB" => PowerGridOperator: "Netzbetreiber Strom.",
    "SNE" => PowerGrid: "Stromnetz.",
    "SOM" => OtherMarketActor: "Sonstiger Marktakteur.",
    "SSE" => PowerStorageUnit: "Stromspeichereinheit.",
    "SVE" => PowerConsumptionUnit: "Stromverbrauchseinheit.",
    "SVL" => PowerConsumptionLocation: "Stromverbrauchslokation.",
}

#[cfg(feature = "serde")]
impl serde::Serialize for MastrNumber {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.as_str())
    }
}

#[cfg(feature = "serde")]
impl<'de> serde::Deserialize<'de> for MastrNumber {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        d.deserialize_str(crate::serde_str::Visitor::<MastrNumber>::new())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn n(s: &str) -> MastrNumber {
        s.parse().unwrap()
    }

    #[test]
    fn parts() {
        let x = n("SNB982046657236UN");
        assert_eq!((x.prefix(), x.digits(), x.role()), ("SNB", "982046657236", Some("UN")));
        assert_eq!(x.object(), Some(Object::PowerGridOperator));
        assert_eq!(x.without_role(), n("SNB982046657236"));
        assert_eq!(n("SEE912345678901").role(), None);
        assert_eq!(n("ADM912345678901").object(), None);
    }

    #[test]
    fn check_digit() {
        assert!(!n("ABR111222333123").has_valid_check_digit());
        // 9 2 0 0 8 3 7 7 1 0 6 | 5: weights from the right 3,1,3,…
        assert!(n("EEG920083771065").has_valid_check_digit());
    }

    #[test]
    fn shapes() {
        for bad in [
            "",
            "SNB91234567890",
            "snb982046657236",
            "SNB98204665723X",
            "SNB982046657236U",
            "SNB982046657236un",
            "SNB982046657236UNX",
            " SNB982046657236",
            "SÜB98204665723",
        ] {
            assert!(bad.parse::<MastrNumber>().is_err(), "{bad}");
        }
    }

    #[test]
    fn objects_are_27_and_round_trip() {
        assert_eq!(Object::ALL.len(), 27);
        for o in Object::ALL {
            assert_eq!(Object::from_prefix(o.prefix()), Some(*o));
        }
    }
}
