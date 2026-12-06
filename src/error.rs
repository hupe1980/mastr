//! Errors. [`ParseError`] is the value types' error and exists without `std`; [`Error`] is
//! the reader's.
//!
//! No error ever contains a field value: register records hold names, addresses and e-mail
//! addresses of natural persons, and error messages end up in logs. A name an error quotes
//! (an entry, an element, a field) is escaped, so control characters reach no terminal raw.

use core::fmt;

/// The value type a [`ParseError`] is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ValueKind {
    /// [`MastrNumber`](crate::MastrNumber)
    MastrNumber,
    /// [`Decimal`](crate::Decimal)
    Decimal,
    /// [`Date`](crate::Date)
    Date,
    /// [`DateTime`](crate::DateTime)
    DateTime,
    /// [`Code`](crate::Code)
    Code,
    /// An unsigned integer: an id or a count in a typed record.
    Integer,
    /// A `0`/`1` flag in a typed record.
    Flag,
}

/// Why a value did not parse.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Reason {
    /// The text does not have the type's form (wrong length, a wrong character).
    Shape,
    /// The form is right, a component is out of range (month 13, 30 February).
    Range,
    /// The number does not fit the type.
    Overflow,
    /// A required field (a typed record's key) is absent or empty.
    Missing,
}

/// A value that did not parse. It never contains the input.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ParseError {
    kind: ValueKind,
    reason: Reason,
}

impl ParseError {
    pub(crate) const fn new(kind: ValueKind, reason: Reason) -> Self {
        ParseError { kind, reason }
    }

    /// The type that was asked for.
    pub fn kind(&self) -> ValueKind {
        self.kind
    }

    /// Why the text is not one.
    pub fn reason(&self) -> Reason {
        self.reason
    }
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let kind = match self.kind {
            ValueKind::MastrNumber => "MaStR number",
            ValueKind::Decimal => "decimal",
            ValueKind::Date => "date",
            ValueKind::DateTime => "timestamp",
            ValueKind::Code => "catalogue code",
            ValueKind::Integer => "integer",
            ValueKind::Flag => "flag (0 or 1)",
        };
        if self.reason == Reason::Missing {
            return write!(f, "missing {kind}");
        }
        let reason = match self.reason {
            Reason::Shape => "wrong form",
            Reason::Range => "out of range",
            Reason::Overflow => "too large",
            Reason::Missing => "missing",
        };
        write!(f, "not a {kind}: {reason}")
    }
}

impl core::error::Error for ParseError {}

#[cfg(feature = "std")]
pub use self::reader::{Error, Limit, Location, Result};

#[cfg(feature = "std")]
mod reader {
    use super::ParseError;
    use std::fmt;
    use std::io;
    use std::string::String;

    /// The reader's result type.
    pub type Result<T, E = Error> = core::result::Result<T, E>;

    /// Where an error happened, as far as it is known. Every part is optional: an archive
    /// error has no record, an error before the first record has no index.
    #[derive(Debug, Clone, Default, PartialEq, Eq)]
    #[non_exhaustive]
    pub struct Location {
        /// The entry (file) name, e.g. `EinheitenWind_2.xml`.
        pub entry: Option<String>,
        /// The record's index in its entry, from 0.
        pub record: Option<u64>,
        /// The field being read.
        pub field: Option<String>,
    }

    impl fmt::Display for Location {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            let mut sep = "";
            if let Some(entry) = &self.entry {
                write!(f, "{}", entry.escape_debug())?;
                sep = ", ";
            }
            if let Some(record) = self.record {
                write!(f, "{sep}record {record}")?;
                sep = ", ";
            }
            if let Some(field) = &self.field {
                write!(f, "{sep}field {}", field.escape_debug())?;
            }
            Ok(())
        }
    }

    /// A limit from [`Limits`](crate::Limits).
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    #[non_exhaustive]
    pub enum Limit {
        /// `max_entry_size`
        EntrySize,
        /// `max_entries`
        Entries,
        /// `max_field_bytes`
        FieldBytes,
        /// `max_fields_per_record`
        FieldsPerRecord,
        /// `max_name_bytes`
        NameBytes,
    }

    impl fmt::Display for Limit {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str(match self {
                Limit::EntrySize => "max_entry_size",
                Limit::Entries => "max_entries",
                Limit::FieldBytes => "max_field_bytes",
                Limit::FieldsPerRecord => "max_fields_per_record",
                Limit::NameBytes => "max_name_bytes",
            })
        }
    }

    /// An error while reading an export.
    ///
    /// Structural errors (encoding, syntax, a limit, a checksum) end the entry being read;
    /// [`Error::Field`] concerns one value of one record and ends nothing.
    #[derive(Debug)]
    #[non_exhaustive]
    pub enum Error {
        /// The operating system's error.
        Io(io::Error),
        /// The archive is malformed: a bad signature, an inconsistent ZIP64 record, a
        /// duplicate name.
        Archive {
            /// What is wrong.
            what: &'static str,
            /// The entry, when one is concerned.
            entry: Option<String>,
        },
        /// An entry this reader refuses to read: neither Deflate nor Stored, encrypted, or
        /// written with a trailing data descriptor in a stream.
        Unsupported {
            /// The entry.
            entry: String,
            /// What it uses.
            what: &'static str,
        },
        /// A limit was exceeded.
        Limit {
            /// Which.
            limit: Limit,
            /// Where.
            at: Location,
        },
        /// Malformed UTF-16 or UTF-8.
        Encoding {
            /// The byte offset in the entry as stored (after decompression).
            offset: u64,
            /// Where.
            at: Location,
        },
        /// Input that is not the export's flat XML.
        Syntax {
            /// What was found.
            what: &'static str,
            /// Where.
            at: Location,
        },
        /// A part whose root element is not the kind its file name gives.
        Mismatch {
            /// The entry.
            entry: String,
            /// The root element found.
            root: String,
        },
        /// An entry whose CRC-32 or size differs from the archive's record of it. CRC
        /// detects corruption, not tampering.
        Checksum {
            /// The entry.
            entry: String,
        },
        /// A streamed archive's central directory does not agree with the entries read, or
        /// is missing.
        Directory {
            /// What disagrees.
            what: &'static str,
            /// The entry, when one is concerned.
            entry: Option<String>,
        },
        /// No kind of this name in the export.
        UnknownKind {
            /// The name asked for.
            kind: String,
        },
        /// A part read as a typed record of another kind.
        WrongKind {
            /// The part's entry.
            entry: String,
            /// The kind of the type asked for.
            expected: &'static str,
        },
        /// A field whose value is not the type asked for. The value is not included.
        Field {
            /// Why.
            source: ParseError,
            /// Where.
            at: Location,
        },
    }

    impl Error {
        /// Where the error happened, when it concerns a record.
        pub fn location(&self) -> Option<&Location> {
            match self {
                Error::Limit { at, .. }
                | Error::Encoding { at, .. }
                | Error::Syntax { at, .. }
                | Error::Field { at, .. } => Some(at),
                _ => None,
            }
        }

        /// Fills in the entry name where it is still missing.
        pub(crate) fn in_entry(mut self, name: &str) -> Self {
            match &mut self {
                Error::Limit { at, .. }
                | Error::Encoding { at, .. }
                | Error::Syntax { at, .. }
                | Error::Field { at, .. } => {
                    if at.entry.is_none() {
                        at.entry = Some(name.into());
                    }
                }
                Error::Archive { entry: entry @ None, .. } | Error::Directory { entry: entry @ None, .. } => {
                    *entry = Some(name.into());
                }
                _ => {}
            }
            self
        }

        /// Carries this error through an `io::Read`.
        pub(crate) fn into_io(self) -> io::Error {
            io::Error::other(self)
        }
    }

    impl From<io::Error> for Error {
        /// Unwraps an [`Error`] that travelled through an `io::Read`; anything else is
        /// [`Error::Io`].
        fn from(e: io::Error) -> Self {
            if e.get_ref().is_some_and(|inner| inner.is::<Error>()) {
                if let Some(inner) = e.into_inner() {
                    if let Ok(error) = inner.downcast::<Error>() {
                        return *error;
                    }
                }
                return Error::Io(io::Error::other("unreachable: inner error vanished"));
            }
            Error::Io(e)
        }
    }

    fn at(f: &mut fmt::Formatter<'_>, at: &Location) -> fmt::Result {
        if at.entry.is_some() || at.record.is_some() || at.field.is_some() {
            write!(f, " ({at})")?;
        }
        Ok(())
    }

    impl fmt::Display for Error {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            match self {
                Error::Io(e) => write!(f, "I/O error: {e}"),
                Error::Archive { what, entry } => {
                    write!(f, "malformed archive: {what}")?;
                    if let Some(entry) = entry {
                        write!(f, " ({})", entry.escape_debug())?;
                    }
                    Ok(())
                }
                Error::Unsupported { entry, what } => {
                    write!(f, "unsupported entry {}: {what}", entry.escape_debug())
                }
                Error::Limit { limit, at: loc } => {
                    write!(f, "limit {limit} exceeded")?;
                    at(f, loc)
                }
                Error::Encoding { offset, at: loc } => {
                    write!(f, "malformed text at byte {offset}")?;
                    at(f, loc)
                }
                Error::Syntax { what, at: loc } => {
                    write!(f, "not the export's XML: {what}")?;
                    at(f, loc)
                }
                Error::Mismatch { entry, root } => write!(
                    f,
                    "entry {} has root element {}, not the kind its name gives",
                    entry.escape_debug(),
                    root.escape_debug()
                ),
                Error::Checksum { entry } => {
                    write!(f, "entry {} does not match its CRC-32 or size", entry.escape_debug())
                }
                Error::Directory { what, entry } => {
                    write!(f, "archive directory check failed: {what}")?;
                    if let Some(entry) = entry {
                        write!(f, " ({})", entry.escape_debug())?;
                    }
                    Ok(())
                }
                Error::UnknownKind { kind } => {
                    write!(f, "no kind {} in this export", kind.escape_debug())
                }
                Error::WrongKind { entry, expected } => {
                    write!(f, "entry {} is not of kind {expected}", entry.escape_debug())
                }
                Error::Field { source, at: loc } => {
                    write!(f, "{source}")?;
                    at(f, loc)
                }
            }
        }
    }

    impl std::error::Error for Error {
        fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
            match self {
                Error::Io(e) => Some(e),
                Error::Field { source, .. } => Some(source),
                _ => None,
            }
        }
    }
}
