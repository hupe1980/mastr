//! Reading a zip forward-only, from a pipe or a download in progress.
//!
//! Each entry is read from its local header. At the end the central directory is read and
//! compared with every entry seen: name, method, sizes, CRC and position. Only when they
//! agree does the stream end with `Ok(None)`; a missing or disagreeing directory is
//! [`Error::Directory`]. An entry read to its end is CRC-checked; the unread rest of an entry
//! is skipped without being decompressed.

use super::{
    CENTRAL, EOCD, Entry, EntryReader, LOCAL, Le, ZIP64_EOCD, ZIP64_LOCATOR, archive, central_header,
    check_entry, read_exact, read_vec, utf8_name, zip64_extra,
};
use crate::error::{Error, Limit, Location, Result};
use crate::xml::Limits;
use std::collections::HashSet;
use std::io::{self, BufRead, BufReader, Read};
use std::string::String;
use std::sync::Arc;
use std::vec::Vec;

/// A buffered reader that knows its position.
pub(crate) struct Counting<R> {
    inner: BufReader<R>,
    pos: u64,
}

impl<R: Read> Read for Counting<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.pos += n as u64;
        Ok(n)
    }
}

impl<R: Read> BufRead for Counting<R> {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        self.inner.fill_buf()
    }

    fn consume(&mut self, n: usize) {
        self.inner.consume(n);
        self.pos += n as u64;
    }
}

/// The data of the entry being read.
pub(crate) type StreamEntry<'a, R> = EntryReader<io::Take<&'a mut Counting<R>>>;

pub(crate) struct ArchiveStream<R> {
    input: Counting<R>,
    limits: Limits,
    seen: Vec<Entry>,
    names: HashSet<String>,
    data_end: u64,
    state: State,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Entries,
    Verified,
    Failed,
}

fn directory(what: &'static str, entry: Option<&str>) -> Error {
    Error::Directory { what, entry: entry.map(String::from) }
}

impl<R: Read> ArchiveStream<R> {
    pub(crate) fn new(input: R, limits: Limits) -> Self {
        ArchiveStream {
            input: Counting { inner: BufReader::with_capacity(64 * 1024, input), pos: 0 },
            limits,
            seen: Vec::new(),
            names: HashSet::new(),
            data_end: 0,
            state: State::Entries,
        }
    }

    /// The next entry's header, or `None` once the central directory has been verified.
    /// Its data follow through [`body`](Self::body).
    pub(crate) fn next(&mut self) -> Result<Option<Entry>> {
        match self.state {
            State::Verified => return Ok(None),
            State::Failed => return Err(directory("the stream already failed", None)),
            State::Entries => {}
        }
        match self.advance() {
            Ok(Some(entry)) => Ok(Some(entry)),
            Ok(None) => {
                self.state = State::Verified;
                Ok(None)
            }
            Err(e) => {
                self.state = State::Failed;
                Err(e)
            }
        }
    }

    /// The checked data of `entry`, the entry [`next`](Self::next) just returned.
    pub(crate) fn body(&mut self, entry: &Entry) -> StreamEntry<'_, R> {
        let name: Arc<str> = Arc::from(entry.name.as_str());
        EntryReader::new((&mut self.input).take(entry.compressed), entry, name)
    }

    /// Skips the rest of the current entry and reads the next local header, or verifies the
    /// directory.
    fn advance(&mut self) -> Result<Option<Entry>> {
        if self.input.pos < self.data_end {
            let rest = self.data_end - self.input.pos;
            let skipped = io::copy(&mut (&mut self.input).take(rest), &mut io::sink())?;
            if skipped < rest {
                return Err(directory(
                    "the archive ends inside an entry",
                    self.seen.last().map(|e| e.name.as_str()),
                ));
            }
        }
        let start = self.input.pos;
        let Some(sig) = self.signature()? else {
            return Err(directory("the central directory is missing", None));
        };
        match sig {
            LOCAL => self.local(start).map(Some),
            CENTRAL => self.verify(start).map(|()| None),
            _ => Err(archive("unexpected signature between entries")),
        }
    }

    /// Four bytes, or `None` at the end of the input.
    fn signature(&mut self) -> Result<Option<u32>> {
        let mut sig = [0u8; 4];
        let mut got = 0;
        while got < 4 {
            let Some(buf) = sig.get_mut(got..) else { break };
            match self.input.read(buf) {
                Ok(0) if got == 0 => return Ok(None),
                Ok(0) => return Err(archive("truncated signature")),
                Ok(n) => got += n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e.into()),
            }
        }
        Ok(Some(u32::from_le_bytes(sig)))
    }

    fn local(&mut self, offset: u64) -> Result<Entry> {
        let mut fixed = [0u8; 26];
        read_exact(&mut self.input, &mut fixed, "truncated local header")?;
        let mut h = Le(&fixed);
        let (_needed, flags, method) = (h.u16()?, h.u16()?, h.u16()?);
        let (_time, _date, crc) = (h.u16()?, h.u16()?, h.u32()?);
        let (mut compressed, mut size) = (u64::from(h.u32()?), u64::from(h.u32()?));
        let (name_len, extra_len) = (h.u16()?, h.u16()?);
        let name = utf8_name(read_vec(&mut self.input, usize::from(name_len))?)?;
        let extra = read_vec(&mut self.input, usize::from(extra_len))?;
        if flags & 0x0008 != 0 {
            return Err(Error::Unsupported { entry: name, what: "a data descriptor (sizes after the data)" });
        }
        zip64_extra(&extra, &mut size, &mut compressed, None).map_err(|e| e.in_entry(&name))?;
        check_entry(&name, flags, method, size, &self.limits)?;
        if method == 0 && compressed != size {
            return Err(Error::Archive { what: "stored entry whose sizes differ", entry: Some(name) });
        }
        if self.seen.len() >= self.limits.max_entries {
            return Err(Error::Limit {
                limit: Limit::Entries,
                at: Location { entry: Some(name), ..Location::default() },
            });
        }
        if !self.names.insert(name.clone()) {
            return Err(Error::Archive { what: "duplicate entry name", entry: Some(name) });
        }
        self.data_end = self.input.pos + compressed;
        let entry = Entry { name, method, crc, compressed, size, offset, end: self.data_end };
        self.seen.push(entry.clone());
        Ok(entry)
    }

    /// Reads the central directory, whose first signature is consumed, and compares it with
    /// the entries seen.
    fn verify(&mut self, cd_start: u64) -> Result<()> {
        let limits = Limits { max_entry_size: u64::MAX, ..self.limits };
        let mut listed = 0usize;
        let mut sig = CENTRAL;
        while sig == CENTRAL {
            let e = central_header(&mut self.input, &limits)?;
            let Some(seen) = self.seen.get(listed) else {
                return Err(directory(
                    "the central directory lists an entry the stream did not hold",
                    Some(&e.name),
                ));
            };
            let same = e.name == seen.name
                && e.method == seen.method
                && e.crc == seen.crc
                && e.compressed == seen.compressed
                && e.size == seen.size
                && e.offset == seen.offset;
            if !same {
                return Err(directory(
                    "an entry differs from its central directory record",
                    Some(&seen.name),
                ));
            }
            listed += 1;
            sig = self.signature()?.ok_or(directory("the central directory is truncated", None))?;
        }
        if listed != self.seen.len() {
            let missing = self.seen.get(listed).map(|e| e.name.as_str());
            return Err(directory("an entry is missing from the central directory", missing));
        }
        let cd_size = self.input.pos - 4 - cd_start;
        let count = self.seen.len() as u64;
        let mut zip64 = false;
        if sig == ZIP64_EOCD {
            let mut fixed = [0u8; 52];
            read_exact(&mut self.input, &mut fixed, "truncated ZIP64 end record")?;
            let mut z = Le(&fixed);
            let record_size = z.u64()?;
            let (_made, _needed, _disk, _cd_disk) = (z.u16()?, z.u16()?, z.u32()?, z.u32()?);
            let (on_disk, total, size, offset) = (z.u64()?, z.u64()?, z.u64()?, z.u64()?);
            if on_disk != count || total != count || size != cd_size || offset != cd_start {
                return Err(directory("the ZIP64 end record disagrees with the entries read", None));
            }
            io::copy(&mut (&mut self.input).take(record_size.saturating_sub(44)), &mut io::sink())?;
            if self.signature()? != Some(ZIP64_LOCATOR) {
                return Err(directory("the ZIP64 end record has no locator", None));
            }
            let mut locator = [0u8; 16];
            read_exact(&mut self.input, &mut locator, "truncated ZIP64 locator")?;
            sig = self.signature()?.ok_or(directory("the end record is missing", None))?;
            zip64 = true;
        }
        if sig != EOCD {
            return Err(directory("the end record is missing", None));
        }
        let mut fixed = [0u8; 18];
        read_exact(&mut self.input, &mut fixed, "truncated end record")?;
        let mut h = Le(&fixed);
        let (_disk, _cd_disk, on_disk, total) = (h.u16()?, h.u16()?, h.u16()?, h.u16()?);
        let (size, offset, comment) = (h.u32()?, h.u32()?, h.u16()?);
        let agree = |v: u64, max: u64, want: u64| v == want || (zip64 && v == max);
        let ok = agree(u64::from(on_disk), 0xFFFF, count)
            && agree(u64::from(total), 0xFFFF, count)
            && agree(u64::from(size), 0xFFFF_FFFF, cd_size)
            && agree(u64::from(offset), 0xFFFF_FFFF, cd_start);
        if !ok {
            return Err(directory("the end record disagrees with the entries read", None));
        }
        io::copy(&mut (&mut self.input).take(u64::from(comment)), &mut io::sink())?;
        Ok(())
    }
}
