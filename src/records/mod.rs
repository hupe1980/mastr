//! Typed records: one struct per kind of the export, generated from its schemas and checked
//! against a full export.
//!
//! Every struct implements [`FromRecord`]. Read a whole kind with
//! [`Export::read`](crate::Export::read), one part with [`Part::read`](crate::Part::read),
//! or convert a single [`Record`] with [`FromRecord::from_record`]:
//!
//! ```no_run
//! use mastr::records::SolarUnit;
//!
//! let export = mastr::Export::open("Gesamtdatenexport_20261205_26.2.zip")?;
//! for unit in export.read::<SolarUnit>()? {
//!     let unit = unit?;
//!     println!("{} {:?} kW", unit.einheit_mastr_nummer, unit.nettonennleistung);
//! }
//! # Ok::<(), mastr::Error>(())
//! ```
//!
//! # Field types
//!
//! Field names are the wire names in snake case (`EinheitMastrNummer` is
//! `einheit_mastr_nummer`); each field's documentation names its wire name, which is also
//! a doc alias. Types follow the schema, corrected by what the export actually contains:
//!
//! | Wire | Rust |
//! |---|---|
//! | a MaStR number, or a list of them (comma, semicolon or space) | [`MastrNumber`], `Vec<MastrNumber>` |
//! | `xs:float` | [`Decimal`] |
//! | `xs:date`, `xs:dateTime` | [`Date`], [`DateTime`] |
//! | an integer whose every value is a catalogue id | [`Code`], `Vec<Code>` |
//! | any other integer: an id of another kind, a count | `u32`, `Vec<u32>` |
//! | a `0`/`1` flag | `bool` |
//! | text | `String` |
//!
//! Every field is an `Option` (a list is empty when absent) except a kind's key, which
//! every record has. A field with a "not available" flag (`X_nv`) is a [`Reported`].
//!
//! [`FromRecord::last_updated`] gives the record's last change for every kind that has one,
//! whichever way the kind spells the field.
//!
//! # Newer exports
//!
//! A field the struct does not know does not fail the record: its name is listed by
//! [`FromRecord::unknown_fields`]. A value that does not parse as its field's type is
//! [`Error::Field`](crate::Error::Field), naming the field and never the value.

use crate::error::{ParseError, Reason, ValueKind};
use crate::xml::Record;
use crate::{Code, Date, DateTime, Decimal, MastrNumber, Result};
use core::fmt;
use std::string::String;
use std::vec::Vec;

mod generated;

pub use generated::*;

/// A kind's record as a typed struct.
pub trait FromRecord: Sized {
    /// The kind's name in the export, e.g. `EinheitenSolar`.
    const KIND: &'static str;

    /// Types one record of this kind, reading its fields once.
    fn from_record(record: &Record) -> Result<Self>;

    /// When the record last changed (`DatumLetzteAktualisierung`, spelt
    /// `DatumLetzeAktualisierung` in `Marktakteure`); `None` for kinds without it, such as
    /// the catalogue.
    fn last_updated(&self) -> Option<DateTime> {
        None
    }

    /// Wire names of the fields this version of the crate does not know, in file order.
    /// Empty for every record of the export this crate was generated from.
    fn unknown_fields(&self) -> &[String];
}

/// A field the register can flag as "not available" (`X_nv = 1`): the owner states that
/// no value exists, which is not the same as a value never given.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub enum Reported<T> {
    /// A value, not flagged.
    Value(T),
    /// Flagged as not available; any value written beside the flag is ignored.
    NotAvailable,
    /// Neither a value nor the flag.
    #[default]
    Missing,
}

impl<T> Reported<T> {
    /// The value, if there is one.
    pub fn value(&self) -> Option<&T> {
        match self {
            Reported::Value(v) => Some(v),
            _ => None,
        }
    }

    /// The value, if there is one.
    pub fn into_value(self) -> Option<T> {
        match self {
            Reported::Value(v) => Some(v),
            _ => None,
        }
    }

    /// Whether the field is flagged as not available.
    pub fn is_not_available(&self) -> bool {
        matches!(self, Reported::NotAvailable)
    }
}

/// `Value` or `null`: the flag itself is lost, as in any format without a third state.
#[cfg(feature = "serde")]
impl<T: serde::Serialize> serde::Serialize for Reported<T> {
    fn serialize<S: serde::Serializer>(&self, s: S) -> core::result::Result<S::Ok, S::Error> {
        self.value().serialize(s)
    }
}

/// A field's value type.
pub(crate) trait Value: Sized {
    const KIND: ValueKind;
    fn parse(text: &str) -> core::result::Result<Self, ParseError>;
}

macro_rules! value_from_str {
    ($($t:ty => $k:ident),*) => {$(
        impl Value for $t {
            const KIND: ValueKind = ValueKind::$k;
            fn parse(text: &str) -> core::result::Result<Self, ParseError> {
                text.parse()
            }
        }
    )*};
}
value_from_str!(MastrNumber => MastrNumber, Decimal => Decimal, Date => Date, DateTime => DateTime, Code => Code);

impl Value for u32 {
    const KIND: ValueKind = ValueKind::Integer;
    fn parse(text: &str) -> core::result::Result<Self, ParseError> {
        if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
            return Err(ParseError::new(ValueKind::Integer, Reason::Shape));
        }
        text.parse().map_err(|_| ParseError::new(ValueKind::Integer, Reason::Overflow))
    }
}

impl Value for bool {
    const KIND: ValueKind = ValueKind::Flag;
    fn parse(text: &str) -> core::result::Result<Self, ParseError> {
        match text {
            "0" => Ok(false),
            "1" => Ok(true),
            _ => Err(ParseError::new(ValueKind::Flag, Reason::Shape)),
        }
    }
}

impl Value for String {
    const KIND: ValueKind = ValueKind::Integer; // never fails, never reported
    fn parse(text: &str) -> core::result::Result<Self, ParseError> {
        Ok(text.into())
    }
}

/// An optional field: `None` when empty.
pub(crate) fn opt<T: Value>(r: &Record, name: &str, text: &str) -> Result<Option<T>> {
    if text.is_empty() {
        return Ok(None);
    }
    T::parse(text).map(Some).map_err(|e| r.field_error(name, e))
}

/// A list: items separated by commas, semicolons or whitespace, trimmed, empty ones skipped.
pub(crate) fn list<T: Value>(r: &Record, name: &str, text: &str) -> Result<Vec<T>> {
    text.split([',', ';', ' ', '\t', '\r', '\n'])
        .filter(|t| !t.is_empty())
        .map(|t| T::parse(t).map_err(|e| r.field_error(name, e)))
        .collect()
}

/// A value of a `Reported` field; a flag already set wins.
pub(crate) fn reported<T: Value>(slot: &mut Reported<T>, r: &Record, name: &str, text: &str) -> Result<()> {
    if let (false, Some(v)) = (slot.is_not_available(), opt(r, name, text)?) {
        *slot = Reported::Value(v);
    }
    Ok(())
}

/// The not-available flag of a `Reported` field.
pub(crate) fn flag<T>(slot: &mut Reported<T>, r: &Record, name: &str, text: &str) -> Result<()> {
    if opt::<bool>(r, name, text)? == Some(true) {
        *slot = Reported::NotAvailable;
    }
    Ok(())
}

/// The kind's key: present and non-empty in every record.
pub(crate) fn key<T: Value>(r: &Record, name: &str) -> Result<T> {
    match r.get(name) {
        None | Some("") => Err(r.field_error(name, ParseError::new(T::KIND, Reason::Missing))),
        Some(text) => T::parse(text).map_err(|e| r.field_error(name, e)),
    }
}

/// Whether a field holds something, for `Debug`.
pub(crate) trait Set {
    fn is_set(&self) -> bool;
}

impl<T> Set for Option<T> {
    fn is_set(&self) -> bool {
        self.is_some()
    }
}

impl<T> Set for Vec<T> {
    fn is_set(&self) -> bool {
        !self.is_empty()
    }
}

impl<T> Set for Reported<T> {
    fn is_set(&self) -> bool {
        !matches!(self, Reported::Missing)
    }
}

macro_rules! always_set {
    ($($t:ty),*) => {$(impl Set for $t { fn is_set(&self) -> bool { true } })*};
}
always_set!(MastrNumber, Code, u32);

pub(crate) fn is_set<T: Set>(value: &T) -> bool {
    value.is_set()
}

/// `Debug` of a typed record: the names of the fields that are set, never their values
/// (records hold personal data), and the unknown fields' names.
pub(crate) fn debug(
    f: &mut fmt::Formatter<'_>,
    name: &str,
    fields: &[(&str, bool)],
    unknown: &[String],
) -> fmt::Result {
    struct Redacted;
    impl fmt::Debug for Redacted {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("..")
        }
    }
    let mut s = f.debug_struct(name);
    for (field, set) in fields {
        if *set {
            s.field(field, &Redacted);
        }
    }
    if !unknown.is_empty() {
        s.field("unknown_fields", &unknown);
    }
    s.finish()
}
