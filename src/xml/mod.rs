//! The record reader: one XML file of the export as a sequence of flat records.
//!
//! The export's files have one shape: a declaration, a root element named after the kind,
//! record elements, and text-only field elements. [`RecordReader`] accepts that shape and
//! nothing else: no DOCTYPE, no processing instructions, no attributes, no element inside a
//! field. Comments are skipped and CDATA sections read as text. Text is unescaped (the five
//! predefined entities and character references), line ends are normalised as XML requires
//! (a literal CR LF or CR becomes LF; `&#x0D;` stays CR), and nothing is trimmed.
//!
//! ```
//! use mastr::xml::RecordReader;
//!
//! let xml = "<?xml version='1.0'?><Netze><Netz><MaStRNummer>SNE912345678901</MaStRNummer>\
//!            <Bezeichnung>Netz &amp; Co</Bezeichnung><Sparte/></Netz></Netze>";
//! let mut records = RecordReader::new(xml.as_bytes());
//! let record = records.next().unwrap()?;
//! assert_eq!(record.get("Bezeichnung"), Some("Netz & Co"));
//! assert_eq!(record.get("Sparte"), Some(""));          // empty
//! assert_eq!(record.get("Marktgebiet"), None);         // absent
//! assert!(records.next().is_none());
//! assert_eq!(records.root(), Some("Netze"));
//! # Ok::<(), mastr::Error>(())
//! ```

mod parser;
mod utf16;

use crate::ParseError;
use crate::error::{Error, Location, Result};
use core::fmt;
use core::str::FromStr;
use std::io::Read;
use std::string::String;
use std::sync::Arc;
use std::vec::Vec;

pub(crate) use parser::Parser;

/// Limits on every quantity the input controls.
///
/// The defaults are far above the published export's measured maxima and far below what
/// would exhaust a machine. Exceeding one is [`Error::Limit`] naming it.
///
/// ```
/// let mut limits = mastr::Limits::default();
/// limits.max_field_bytes = 64 * 1024;
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct Limits {
    /// The most bytes an archive entry may unpack to. Default 2 GiB (largest published:
    /// about 380 MB).
    pub max_entry_size: u64,
    /// The most entries an archive may hold. Default 4096 (published: 455).
    pub max_entries: usize,
    /// The most UTF-8 bytes one field's text may have. Default 1 MiB.
    pub max_field_bytes: usize,
    /// The most fields one record may have. Default 512 (largest schema: 84).
    pub max_fields_per_record: usize,
    /// The longest element name, in bytes. Default 256 (longest published: 60).
    pub max_name_bytes: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            max_entry_size: 2 << 30,
            max_entries: 4096,
            max_field_bytes: 1 << 20,
            max_fields_per_record: 512,
            max_name_bytes: 256,
        }
    }
}

/// One record: its fields' names and texts, in the order they were written.
///
/// A field can be absent (`get` returns `None`), empty (`Some("")`), or text. The register's
/// "not available" flag is a field of its own, `<name>_nv`, readable with
/// [`not_available`](Self::not_available).
///
/// `Debug` shows field names and value lengths, never values: records hold personal data.
#[derive(Clone, Default)]
pub struct Record {
    text: String,
    fields: Vec<FieldSpan>,
    index: u64,
    entry: Option<Arc<str>>,
}

#[derive(Debug, Clone, Copy)]
struct FieldSpan {
    name: (usize, usize),
    value: (usize, usize),
}

impl Record {
    fn span(&self, (a, b): (usize, usize)) -> &str {
        self.text.get(a..b).unwrap_or("")
    }

    /// The text of the field `name`: `None` if absent, `Some("")` if written empty.
    pub fn get(&self, name: &str) -> Option<&str> {
        self.fields.iter().find(|f| self.span(f.name) == name).map(|f| self.span(f.value))
    }

    /// Whether the register flags `name` as not available: its `<name>_nv` field is `1`
    /// (also the misspelt `<name>_Na` of one schema).
    pub fn not_available(&self, name: &str) -> bool {
        self.fields.iter().any(|f| {
            let n = self.span(f.name);
            n.len() == name.len() + 3
                && n.starts_with(name)
                && (n.ends_with("_nv") || n.ends_with("_Na"))
                && self.span(f.value) == "1"
        })
    }

    /// The field `name` parsed as `T`: `Ok(None)` if absent or empty. A value that does not
    /// parse is [`Error::Field`] naming the field, never its value.
    ///
    /// ```
    /// # let record = mastr::xml::RecordReader::new(&b"<A><B><P>2935.600</P></B></A>"[..]).next().unwrap()?;
    /// let power: Option<mastr::Decimal> = record.parse("P")?;
    /// assert_eq!(power.map(|p| p.to_string()).as_deref(), Some("2935.600"));
    /// # Ok::<(), mastr::Error>(())
    /// ```
    pub fn parse<T: FromStr<Err = ParseError>>(&self, name: &str) -> Result<Option<T>> {
        match self.get(name) {
            None | Some("") => Ok(None),
            Some(text) => text.parse().map(Some).map_err(|source| self.field_error(name, source)),
        }
    }

    /// [`Error::Field`] for the field `name` of this record.
    pub(crate) fn field_error(&self, name: &str, source: ParseError) -> Error {
        Error::Field {
            source,
            at: Location {
                entry: self.entry.as_deref().map(String::from),
                record: Some(self.index),
                field: Some(name.into()),
            },
        }
    }

    /// The fields as `(name, text)`, in file order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> + '_ {
        self.fields.iter().map(|f| (self.span(f.name), self.span(f.value)))
    }

    /// The number of fields written (including empty ones).
    pub fn len(&self) -> usize {
        self.fields.len()
    }

    /// Whether the record has no fields.
    pub fn is_empty(&self) -> bool {
        self.fields.is_empty()
    }

    /// The record's index in its file, from 0.
    pub fn index(&self) -> u64 {
        self.index
    }

    fn clear(&mut self) {
        self.text.clear();
        self.fields.clear();
    }

    fn last_name(&self) -> Option<&str> {
        self.fields.last().map(|f| self.span(f.name))
    }
}

impl fmt::Debug for Record {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        struct Redacted(usize);
        impl fmt::Debug for Redacted {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "<{} bytes>", self.0)
            }
        }
        let mut map = f.debug_map();
        for field in &self.fields {
            map.entry(&self.span(field.name), &Redacted(field.value.1 - field.value.0));
        }
        map.finish()
    }
}

#[cfg(feature = "serde")]
impl serde::Serialize for Record {
    /// A map of field names to texts, in file order.
    fn serialize<S: serde::Serializer>(&self, s: S) -> core::result::Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut map = s.serialize_map(Some(self.len()))?;
        for (k, v) in self.iter() {
            map.serialize_entry(k, v)?;
        }
        map.end()
    }
}

/// Reads one XML file of the export as records.
///
/// It is an iterator of `Result<Record>`; [`read_into`](Self::read_into) reuses one record's
/// buffers instead. A structural error (encoding, syntax, a limit) ends the file: the
/// iterator yields it once, then `None`.
pub struct RecordReader<R> {
    parser: Parser<R>,
    entry: Option<Arc<str>>,
    capacity: (usize, usize),
}

impl<R: Read> RecordReader<R> {
    /// A reader with the default [`Limits`].
    pub fn new(input: R) -> Self {
        Self::with_limits(input, Limits::default())
    }

    /// A reader with the given limits.
    pub fn with_limits(input: R, limits: Limits) -> Self {
        RecordReader { parser: Parser::new(input, limits), entry: None, capacity: (0, 0) }
    }

    /// Names the file in errors and records, and the root element it must have.
    pub(crate) fn part(mut self, entry: Arc<str>, kind: Arc<str>) -> Self {
        self.parser.entry = Some(entry.clone());
        self.parser.expect_root = Some(kind);
        self.entry = Some(entry);
        self
    }

    /// Reads the next record into `record`, reusing its buffers. Returns `false` at the end
    /// of the file, after which the whole input has been read.
    pub fn read_into(&mut self, record: &mut Record) -> Result<bool> {
        record.entry.clone_from(&self.entry);
        self.parser.next_record(record).map_err(|e| match &self.entry {
            Some(entry) => e.in_entry(entry),
            None => e,
        })
    }

    /// The root element's name: the kind. Known once the first record (or the end) is read.
    pub fn root(&self) -> Option<&str> {
        self.parser.root()
    }

    /// The record element's name, e.g. `EinheitWind`. Known once the first record is read.
    pub fn record_name(&self) -> Option<&str> {
        self.parser.record_name()
    }

    /// The number of records read so far.
    pub fn records_read(&self) -> u64 {
        self.parser.records_read()
    }
}

impl<R: Read> Iterator for RecordReader<R> {
    type Item = Result<Record>;

    fn next(&mut self) -> Option<Result<Record>> {
        let mut record = Record {
            text: String::with_capacity(self.capacity.0),
            fields: Vec::with_capacity(self.capacity.1),
            ..Record::default()
        };
        match self.read_into(&mut record) {
            Ok(true) => {
                self.capacity = (record.text.len(), record.fields.len());
                Some(Ok(record))
            }
            Ok(false) => None,
            Err(e) => Some(Err(e)),
        }
    }
}

impl<R> fmt::Debug for RecordReader<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RecordReader").field("entry", &self.entry).finish_non_exhaustive()
    }
}
