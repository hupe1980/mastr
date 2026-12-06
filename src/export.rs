//! A published export: its kinds, their parts, and three ways to read them.

use crate::archive::stream::{ArchiveStream, StreamEntry};
use crate::archive::{self, Entry};
use crate::catalogue::Catalogue;
use crate::error::{Error, Limit, Location, Result};
use crate::records::FromRecord;
use crate::xml::{Limits, Record, RecordReader};
use crate::{ExportName, parse_export_name};
use std::collections::BTreeMap;
use std::fmt;
use std::fs::{self, File};
use std::io::{self, Cursor, Read};
use std::path::{Path, PathBuf};
use std::string::{String, ToString};
use std::sync::Arc;
use std::vec::{self, Vec};
use std::{boxed::Box, format};

enum Origin {
    Zip(PathBuf),
    Bytes(Arc<[u8]>),
    Dir(PathBuf),
}

/// A published full export: the zip as downloaded, or the directory it was unpacked into.
///
/// Opening reads the archive's directory (or lists the directory) and groups the files into
/// [`Kind`]s; no record is read until asked for.
///
/// ```no_run
/// let export = mastr::Export::open("Gesamtdatenexport_20261205_26.2.zip")?;
/// for kind in export.kinds() {
///     println!("{}: {} parts", kind.name(), kind.parts().len());
/// }
/// # Ok::<(), mastr::Error>(())
/// ```
pub struct Export {
    kinds: Vec<Kind>,
    ignored: Vec<String>,
    name: Option<ExportName>,
}

/// One kind of record, e.g. `EinheitenWind`: the root element of its files.
#[derive(Debug, Clone)]
pub struct Kind {
    name: Arc<str>,
    parts: Vec<Part>,
}

impl Kind {
    /// The kind's name, its files' root element.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Its files, in numeric order (`_2` before `_10`).
    pub fn parts(&self) -> &[Part] {
        &self.parts
    }
}

/// One file of a kind. Each part opens its own reader, so parts can be read on several
/// threads at once.
#[derive(Clone)]
pub struct Part {
    kind: Arc<str>,
    number: Option<u32>,
    file_name: Arc<str>,
    size: u64,
    entry: Option<Entry>,
    origin: Arc<Origin>,
    limits: Limits,
}

impl Part {
    /// The kind this part belongs to.
    pub fn kind(&self) -> &str {
        &self.kind
    }

    /// The part's number, `None` for a kind in one file.
    pub fn number(&self) -> Option<u32> {
        self.number
    }

    /// The file name, e.g. `EinheitenWind_2.xml`.
    pub fn file_name(&self) -> &str {
        &self.file_name
    }

    /// The size unpacked, in bytes.
    pub fn size(&self) -> u64 {
        self.size
    }

    /// The CRC-32 the archive records for this file; `None` in a directory.
    pub fn crc32(&self) -> Option<u32> {
        self.entry.as_ref().map(|e| e.crc)
    }

    /// Opens the part's records.
    pub fn records(&self) -> Result<RecordReader<PartReader>> {
        self.open().map_err(|e| e.in_entry(&self.file_name))
    }

    /// Opens the part's records as `T`; [`Error::WrongKind`] if the part is another kind.
    pub fn read<T: FromRecord>(&self) -> Result<Typed<RecordReader<PartReader>, T>> {
        if *self.kind != *T::KIND {
            return Err(Error::WrongKind { entry: self.file_name.to_string(), expected: T::KIND });
        }
        Ok(Typed::new(self.records()?))
    }

    fn open(&self) -> Result<RecordReader<PartReader>> {
        let name = self.file_name.clone();
        let reader: Box<dyn Read + Send> = match (&*self.origin, &self.entry) {
            (Origin::Zip(path), Some(entry)) => {
                Box::new(archive::open_entry(File::open(path)?, entry, name.clone())?)
            }
            (Origin::Bytes(bytes), Some(entry)) => {
                Box::new(archive::open_entry(Cursor::new(bytes.clone()), entry, name.clone())?)
            }
            (Origin::Dir(dir), _) => Box::new(File::open(dir.join(&*name))?.take(self.limits.max_entry_size)),
            _ => return Err(archive::archive("a part without an archive entry")),
        };
        Ok(RecordReader::with_limits(PartReader(reader), self.limits).part(name, self.kind.clone()))
    }
}

impl fmt::Debug for Part {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Part")
            .field("file_name", &self.file_name)
            .field("size", &self.size)
            .finish_non_exhaustive()
    }
}

/// The decompressed bytes of a [`Part`].
pub struct PartReader(Box<dyn Read + Send>);

impl Read for PartReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.0.read(buf)
    }
}

impl fmt::Debug for PartReader {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PartReader")
    }
}

/// The records of every part of a kind, in order. An error ends its part; the next part
/// follows.
#[derive(Debug)]
pub struct Records {
    parts: vec::IntoIter<Part>,
    current: Option<RecordReader<PartReader>>,
}

impl Iterator for Records {
    type Item = Result<Record>;

    fn next(&mut self) -> Option<Result<Record>> {
        loop {
            if let Some(reader) = &mut self.current {
                match reader.next() {
                    Some(item) => return Some(item),
                    None => self.current = None,
                }
            }
            match self.parts.next()?.records() {
                Ok(reader) => self.current = Some(reader),
                Err(e) => return Some(Err(e)),
            }
        }
    }
}

/// Records typed as `T`: [`Export::read`], [`Part::read`], [`StreamPart::read`].
pub struct Typed<I, T> {
    records: I,
    kind: core::marker::PhantomData<fn() -> T>,
}

impl<I, T> Typed<I, T> {
    fn new(records: I) -> Self {
        Typed { records, kind: core::marker::PhantomData }
    }
}

impl<I: Iterator<Item = Result<Record>>, T: FromRecord> Iterator for Typed<I, T> {
    type Item = Result<T>;

    fn next(&mut self) -> Option<Result<T>> {
        Some(self.records.next()?.and_then(|r| T::from_record(&r)))
    }
}

impl<I, T> fmt::Debug for Typed<I, T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Typed").field("kind", &core::any::type_name::<T>()).finish_non_exhaustive()
    }
}

/// `<Kind>.xml` or `<Kind>_<n>.xml` with `n ≥ 1` and no leading zero; the kind is ASCII
/// letters and digits.
fn split_name(file: &str) -> Option<(&str, Option<u32>)> {
    let stem = file.strip_suffix(".xml")?;
    let (kind, number) = match stem.rsplit_once('_') {
        Some((kind, n)) => {
            let digits = !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) && !n.starts_with('0');
            (kind, Some(n.parse().ok().filter(|_| digits)?))
        }
        None => (stem, None),
    };
    (!kind.is_empty() && kind.bytes().all(|b| b.is_ascii_alphanumeric())).then_some((kind, number))
}

struct File_ {
    name: String,
    size: u64,
    entry: Option<Entry>,
}

fn group(files: Vec<File_>, origin: &Arc<Origin>, limits: Limits) -> Result<(Vec<Kind>, Vec<String>)> {
    let mut kinds: BTreeMap<String, Vec<Part>> = BTreeMap::new();
    let mut ignored = Vec::new();
    for f in files {
        let Some((kind, number)) = split_name(&f.name) else {
            if !f.name.ends_with('/') {
                ignored.push(f.name);
            }
            continue;
        };
        let kind: Arc<str> = Arc::from(kind);
        kinds.entry(kind.to_string()).or_default().push(Part {
            kind,
            number,
            file_name: Arc::from(f.name.as_str()),
            size: f.size,
            entry: f.entry,
            origin: origin.clone(),
            limits,
        });
    }
    let mut out = Vec::with_capacity(kinds.len());
    for (name, mut parts) in kinds {
        parts.sort_by_key(|p| p.number);
        let split = parts.iter().any(|p| p.number.is_some());
        if split {
            // Numbered parts run from 1 without a gap; a missing part means a damaged export.
            for (i, part) in parts.iter().enumerate() {
                if part.number != Some(i as u32 + 1) {
                    let what = if part.number.is_none() {
                        "a kind both split and in one file"
                    } else {
                        "a numbered part is missing"
                    };
                    return Err(Error::Archive { what, entry: Some(part.file_name.to_string()) });
                }
            }
        }
        out.push(Kind { name: Arc::from(name), parts });
    }
    Ok((out, ignored))
}

impl Export {
    /// Opens an export: the zip as published, or the directory it was unpacked into.
    pub fn open(path: impl AsRef<Path>) -> Result<Export> {
        Self::open_with(path, Limits::default())
    }

    /// Opens an export with the given limits.
    pub fn open_with(path: impl AsRef<Path>, limits: Limits) -> Result<Export> {
        let path = path.as_ref();
        let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if fs::metadata(path)?.is_dir() {
            let name = parse_export_name(&format!("{file_name}.zip"));
            return Self::from_dir(path, name, limits);
        }
        let mut file = File::open(path)?;
        let len = file.metadata()?.len();
        let entries = archive::read_directory(&mut file, len, &limits)?;
        Self::from_entries(entries, Origin::Zip(path.to_path_buf()), parse_export_name(file_name), limits)
    }

    /// Reads an export held in memory, such as a small sample or a test fixture.
    pub fn from_bytes(bytes: impl Into<Arc<[u8]>>) -> Result<Export> {
        Self::from_bytes_with(bytes, Limits::default())
    }

    /// [`from_bytes`](Self::from_bytes) with the given limits.
    pub fn from_bytes_with(bytes: impl Into<Arc<[u8]>>, limits: Limits) -> Result<Export> {
        let bytes: Arc<[u8]> = bytes.into();
        let mut cursor = Cursor::new(bytes.clone());
        let entries = archive::read_directory(&mut cursor, bytes.len() as u64, &limits)?;
        Self::from_entries(entries, Origin::Bytes(bytes), None, limits)
    }

    fn from_entries(
        entries: Vec<Entry>,
        origin: Origin,
        name: Option<ExportName>,
        limits: Limits,
    ) -> Result<Export> {
        let files = entries
            .into_iter()
            .map(|e| File_ { name: e.name.clone(), size: e.size, entry: Some(e) })
            .collect();
        let (kinds, ignored) = group(files, &Arc::new(origin), limits)?;
        Ok(Export { kinds, ignored, name })
    }

    fn from_dir(dir: &Path, name: Option<ExportName>, limits: Limits) -> Result<Export> {
        let mut files = Vec::new();
        for item in fs::read_dir(dir)? {
            let path = item?.path();
            let meta = fs::metadata(&path)?;
            if !meta.is_file() {
                continue;
            }
            if files.len() >= limits.max_entries {
                return Err(Error::Limit { limit: Limit::Entries, at: Location::default() });
            }
            let file_name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            if meta.len() > limits.max_entry_size {
                let at = Location { entry: Some(file_name), ..Location::default() };
                return Err(Error::Limit { limit: Limit::EntrySize, at });
            }
            files.push(File_ { name: file_name, size: meta.len(), entry: None });
        }
        let (kinds, ignored) = group(files, &Arc::new(Origin::Dir(dir.to_path_buf())), limits)?;
        Ok(Export { kinds, ignored, name })
    }

    /// Reads a zip forward-only from any reader, such as a pipe or a download in progress.
    ///
    /// ```no_run
    /// let stdin = std::io::stdin().lock();
    /// let mut stream = mastr::Export::stream(stdin);
    /// while let Some(part) = stream.next_part()? {
    ///     let kind = part.kind().to_string();
    ///     let n = part.records().count();
    ///     println!("{kind}: {n} records");
    /// }
    /// // `None` came only after the archive's directory matched every entry read.
    /// # Ok::<(), mastr::Error>(())
    /// ```
    pub fn stream<R: Read>(input: R) -> Stream<R> {
        Self::stream_with(input, Limits::default())
    }

    /// [`stream`](Self::stream) with the given limits.
    pub fn stream_with<R: Read>(input: R, limits: Limits) -> Stream<R> {
        Stream { inner: ArchiveStream::new(input, limits), limits, ignored: Vec::new() }
    }

    /// The export's date and version, from its file name.
    pub fn name(&self) -> Option<ExportName> {
        self.name
    }

    /// The kinds, by name.
    pub fn kinds(&self) -> &[Kind] {
        &self.kinds
    }

    /// The kind called `name`.
    pub fn kind(&self, name: &str) -> Option<&Kind> {
        self.kinds.binary_search_by(|k| (*k.name).cmp(name)).ok().and_then(|i| self.kinds.get(i))
    }

    /// The parts of the kind `name`.
    pub fn parts(&self, kind: &str) -> Result<&[Part]> {
        self.kind(kind).map(Kind::parts).ok_or_else(|| Error::UnknownKind { kind: kind.into() })
    }

    /// Every record of the kind `name`, across its parts, in order.
    pub fn records(&self, kind: &str) -> Result<Records> {
        let parts = self.parts(kind)?.to_vec();
        Ok(Records { parts: parts.into_iter(), current: None })
    }

    /// Every record of `T`'s kind as `T`, across all parts, in order: the typed form of
    /// [`records`](Self::records), with the same error recovery.
    ///
    /// ```no_run
    /// use mastr::records::WindUnit;
    ///
    /// let export = mastr::Export::open("Gesamtdatenexport_20261205_26.2.zip")?;
    /// for unit in export.read::<WindUnit>()? {
    ///     let unit = unit?;
    ///     println!("{} {:?}", unit.einheit_mastr_nummer, unit.nabenhoehe);
    /// }
    /// # Ok::<(), mastr::Error>(())
    /// ```
    pub fn read<T: FromRecord>(&self) -> Result<Typed<Records, T>> {
        Ok(Typed::new(self.records(T::KIND)?))
    }

    /// The export's catalogue, from its kinds `Katalogkategorien` and `Katalogwerte`.
    pub fn catalogue(&self) -> Result<Catalogue> {
        Catalogue::load(self.records("Katalogkategorien")?, self.records("Katalogwerte")?)
    }

    /// The attribution the data licence (dl-de/by-2-0) requires of whoever republishes the
    /// data.
    pub fn attribution(&self) -> String {
        attribution(self.name.as_ref())
    }

    /// Files that are not part of any kind (their names do not follow `<Kind>[_<n>].xml`).
    pub fn ignored(&self) -> &[String] {
        &self.ignored
    }
}

impl fmt::Debug for Export {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Export")
            .field("name", &self.name)
            .field("kinds", &self.kinds.len())
            .finish_non_exhaustive()
    }
}

pub(crate) fn attribution(name: Option<&ExportName>) -> String {
    let what = match name {
        Some(n) => format!(
            ", Gesamtdatenexport vom {:04}-{:02}-{:02} (Version {}.{})",
            n.year, n.month, n.day, n.major, n.minor
        ),
        None => String::new(),
    };
    format!(
        "Datenquelle: Marktstammdatenregister der Bundesnetzagentur{what}; \
         Datenlizenz Deutschland – Namensnennung – Version 2.0 (https://www.govdata.de/dl-de/by-2-0)"
    )
}

/// A zip read forward-only. See [`Export::stream`].
pub struct Stream<R> {
    inner: ArchiveStream<R>,
    limits: Limits,
    ignored: Vec<String>,
}

impl<R: Read> Stream<R> {
    /// The next part, in archive order. `Ok(None)` comes only after the archive's central
    /// directory has been read and found to match every entry; otherwise the last result is
    /// [`Error::Directory`]. The unread rest of a part is skipped, without being inflated or
    /// CRC-checked, when the next is asked for.
    ///
    /// The published export keeps each kind's parts together but sorted as text (`_1`,
    /// `_10`, `_11`, …, `_2`): use [`StreamPart::number`] where the order matters.
    pub fn next_part(&mut self) -> Result<Option<StreamPart<'_, R>>> {
        loop {
            let Some(entry) = self.inner.next()? else { return Ok(None) };
            let Some((kind, number)) = split_name(&entry.name) else {
                if !entry.is_dir() {
                    self.ignored.push(entry.name);
                }
                continue;
            };
            let (kind, number, file_name) = (Arc::from(kind), number, Arc::from(entry.name.as_str()));
            let limits = self.limits;
            let size = entry.size;
            let body = self.inner.body(&entry);
            return Ok(Some(StreamPart { kind, number, file_name, size, body, limits }));
        }
    }

    /// Entries passed so far that are not part of any kind.
    pub fn ignored(&self) -> &[String] {
        &self.ignored
    }
}

impl<R> fmt::Debug for Stream<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Stream")
    }
}

/// One part of a streamed export. See [`Stream::next_part`].
pub struct StreamPart<'s, R> {
    kind: Arc<str>,
    number: Option<u32>,
    file_name: Arc<str>,
    size: u64,
    body: StreamEntry<'s, R>,
    limits: Limits,
}

impl<'s, R: Read> StreamPart<'s, R> {
    /// The kind.
    pub fn kind(&self) -> &str {
        &self.kind
    }

    /// The part's number, `None` for a kind in one file.
    pub fn number(&self) -> Option<u32> {
        self.number
    }

    /// The file name.
    pub fn file_name(&self) -> &str {
        &self.file_name
    }

    /// The size unpacked, in bytes.
    pub fn size(&self) -> u64 {
        self.size
    }

    /// The part's records.
    pub fn records(self) -> RecordReader<StreamReader<'s, R>> {
        RecordReader::with_limits(StreamReader(self.body), self.limits).part(self.file_name, self.kind)
    }

    /// The part's records as `T`; [`Error::WrongKind`] if the part is another kind.
    pub fn read<T: FromRecord>(self) -> Result<Typed<RecordReader<StreamReader<'s, R>>, T>> {
        if *self.kind != *T::KIND {
            return Err(Error::WrongKind { entry: self.file_name.to_string(), expected: T::KIND });
        }
        Ok(Typed::new(self.records()))
    }
}

impl<R> fmt::Debug for StreamPart<'_, R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StreamPart").field("file_name", &self.file_name).finish_non_exhaustive()
    }
}

/// The decompressed bytes of a [`StreamPart`].
pub struct StreamReader<'s, R>(StreamEntry<'s, R>);

impl<R: Read> Read for StreamReader<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.0.read(buf)
    }
}

impl<R> fmt::Debug for StreamReader<'_, R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("StreamReader")
    }
}

#[cfg(test)]
mod tests {
    use super::split_name;

    #[test]
    fn names() {
        assert_eq!(split_name("EinheitenWind.xml"), Some(("EinheitenWind", None)));
        assert_eq!(split_name("EinheitenSolar_10.xml"), Some(("EinheitenSolar", Some(10))));
        for bad in [
            "EinheitenSolar_0.xml",
            "EinheitenSolar_01.xml",
            "EinheitenSolar_.xml",
            "_1.xml",
            "a/b.xml",
            "Einheiten-Solar.xml",
            "EinheitenSolar.XML",
            "NOTICE",
            "EinheitenSolar_1_2.xml",
            "EinheitenSolar_99999999999.xml",
        ] {
            assert_eq!(split_name(bad), None, "{bad}");
        }
    }
}
