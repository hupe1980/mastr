//! Read the German Marktstammdatenregister's full export (MaStR *Gesamtdatenexport*).
//!
//! The Bundesnetzagentur publishes the register every day as one zip of 3.3 GB: 455 XML
//! files, 68 GB unpacked, UTF-16, one line each, split into parts of 100 000 records. This
//! crate reads it as it is published, as a stream, with memory independent of its size.
//!
//! Background, the export's format and measured numbers: <https://hupe1980.github.io/mastr/>.
//!
//! ```no_run
//! use mastr::records::WindUnit;
//!
//! let export = mastr::Export::open("Gesamtdatenexport_20261205_26.2.zip")?;
//! for unit in export.read::<WindUnit>()? {
//!     let unit = unit?;
//!     println!("{} {:?} kW", unit.einheit_mastr_nummer, unit.nettonennleistung);
//! }
//! # Ok::<(), mastr::Error>(())
//! ```
//!
//! # Three ways in
//!
//! - [`Export::open`] takes the zip as published, or the directory it was unpacked into.
//!   Kinds and their parts are listed up front; each [`Part`] opens its own reader, so parts
//!   can be read on several threads.
//! - [`Export::stream`] reads the zip forward-only from any [`std::io::Read`], such as a
//!   download in progress or a pipe, and checks the archive's directory at the end.
//! - [`xml::RecordReader`] reads one XML file of the export from any reader.
//!
//! # Typed records
//!
//! [`records`] has one struct per kind (`WindUnit`, `SolarUnit`, `MarketActor`, … 38 in
//! all), generated from the export's schemas and checked against every record of a full
//! export. Fields are the wire names in snake case, typed: MaStR numbers, decimals, dates,
//! catalogue codes, flags, lists, and [`Reported`](records::Reported) where the register
//! can flag a value as not available. A field a newer export adds does not fail the
//! record; [`unknown_fields`](records::FromRecord::unknown_fields) names it.
//!
//! # Untyped records and values
//!
//! A [`Record`](xml::Record) is the field names and texts of one element, in file order,
//! unescaped and untrimmed: it reads every release of the export, past and future. A field
//! can be absent (`get` is `None`), empty (`Some("")`), text, or flagged as not available
//! ([`not_available`](xml::Record::not_available)). The value types parse exactly what the
//! register writes:
//!
//! - [`MastrNumber`]: the register's key, with its object type and an optional role suffix.
//! - [`Decimal`]: power, energy and coordinates without rounding.
//! - [`Date`] and [`DateTime`]: without an invented time zone.
//! - [`Code`]: a catalogue id, resolved by the export's own [`Catalogue`].
//!
//! ```no_run
//! # let export = mastr::Export::open("export.zip")?;
//! use mastr::{Decimal, MastrNumber};
//!
//! let catalogue = export.catalogue()?;
//! for record in export.records("EinheitenSolar")? {
//!     let record = record?;
//!     let unit: Option<MastrNumber> = record.parse("EinheitMastrNummer")?;
//!     let power: Option<Decimal> = record.parse("Nettonennleistung")?;
//!     let facing = record.parse("Hauptausrichtung")?.and_then(|c| catalogue.label(c));
//!     println!("{unit:?} {power:?} {facing:?}");
//! }
//! # Ok::<(), mastr::Error>(())
//! ```
//!
//! # Hostile input
//!
//! Every quantity the input controls is limited ([`Limits`]); the XML reader accepts the
//! export's flat shape and nothing else (no DTD, no entities beyond the five predefined, no
//! attributes, no nesting); malformed UTF-16 is an error, never a replacement character.
//! Errors never contain field values. CRC-32 checks detect corruption, not tampering: the
//! export is not signed, and this crate cannot tell an authentic export from a forged one.
//!
//! # Features
//!
//! - `std` (default): everything above. Without it the crate is the value types alone:
//!   `no_std`, no allocation, no dependencies.
//! - `serde`: `Serialize`/`Deserialize` for the value types and `Serialize` for records,
//!   typed (keys are the wire names) and untyped.
//!
//! # Licence of the data
//!
//! The register's data are published under the Datenlizenz Deutschland – Namensnennung – 2.0.
//! Whoever republishes them must name the source; [`Export::attribution`] gives the text.
#![no_std]
#![forbid(unsafe_code)]
#![cfg_attr(docsrs, feature(doc_cfg))]
#![cfg_attr(
    not(test),
    warn(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)
)]

#[cfg(feature = "std")]
extern crate std;

mod code;
mod date;
mod decimal;
mod error;
mod name;
mod number;

#[cfg(feature = "std")]
mod archive;
#[cfg(feature = "std")]
mod catalogue;
#[cfg(feature = "std")]
mod export;
#[cfg(feature = "std")]
pub mod records;
#[cfg(feature = "std")]
pub mod xml;

pub use code::Code;
pub use date::{Date, DateTime};
pub use decimal::Decimal;
pub use error::{ParseError, Reason, ValueKind};
pub use name::{ExportName, parse_export_name};
pub use number::{MastrNumber, Object};

#[cfg(feature = "std")]
pub use catalogue::Catalogue;
#[cfg(feature = "std")]
pub use error::{Error, Limit, Location, Result};
#[cfg(feature = "std")]
pub use export::{Export, Kind, Part, PartReader, Records, Stream, StreamPart, StreamReader, Typed};
#[cfg(feature = "std")]
pub use xml::Limits;

#[cfg(feature = "serde")]
mod serde_str {
    use crate::ParseError;
    use core::fmt;
    use core::marker::PhantomData;
    use core::str::FromStr;

    pub(crate) struct Visitor<T>(PhantomData<T>);

    impl<T> Visitor<T> {
        pub(crate) fn new() -> Self {
            Visitor(PhantomData)
        }
    }

    impl<T: FromStr<Err = ParseError>> serde::de::Visitor<'_> for Visitor<T> {
        type Value = T;

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("a string")
        }

        fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<T, E> {
            v.parse().map_err(E::custom)
        }
    }

    /// Serializes a value's `Display` text through a stack buffer of `N` bytes.
    pub(crate) fn serialize_display<T: fmt::Display, const N: usize, S: serde::Serializer>(
        value: &T,
        s: S,
    ) -> Result<S::Ok, S::Error> {
        struct Buf<const N: usize> {
            bytes: [u8; N],
            len: usize,
        }
        impl<const N: usize> fmt::Write for Buf<N> {
            fn write_str(&mut self, part: &str) -> fmt::Result {
                let end = self.len + part.len();
                self.bytes.get_mut(self.len..end).ok_or(fmt::Error)?.copy_from_slice(part.as_bytes());
                self.len = end;
                Ok(())
            }
        }
        let mut buf = Buf::<N> { bytes: [0; N], len: 0 };
        fmt::write(&mut buf, format_args!("{value}")).map_err(serde::ser::Error::custom)?;
        let text = core::str::from_utf8(buf.bytes.get(..buf.len).unwrap_or(&[]))
            .map_err(serde::ser::Error::custom)?;
        s.serialize_str(text)
    }
}
