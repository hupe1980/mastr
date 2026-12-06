//! The zip reader: as much of the format as the export uses, read defensively.
//!
//! Stored and Deflate entries, ZIP64, no encryption, no multi-disk archives. Every entry is
//! checked against its central-directory record: its local name, its CRC-32 and its size.
//! Entries may not overlap (the classic non-recursive zip bomb), and no entry unpacks beyond
//! its declared size, which may not exceed [`Limits::max_entry_size`](crate::Limits).

pub(crate) mod stream;

use crate::error::{Error, Limit, Location, Result};
use crate::xml::Limits;
use flate2::Crc;
use flate2::bufread::DeflateDecoder;
use std::collections::HashSet;
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom};
use std::string::String;
use std::sync::Arc;
use std::vec::Vec;

const LOCAL: u32 = 0x0403_4b50;
const CENTRAL: u32 = 0x0201_4b50;
const EOCD: u32 = 0x0605_4b50;
const ZIP64_EOCD: u32 = 0x0606_4b50;
const ZIP64_LOCATOR: u32 = 0x0706_4b50;

/// One entry as the central directory (or, in a stream, its local header) describes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Entry {
    pub(crate) name: String,
    pub(crate) method: u16,
    pub(crate) crc: u32,
    pub(crate) compressed: u64,
    pub(crate) size: u64,
    pub(crate) offset: u64,
    /// Where the entry's data must end: the next entry or the directory.
    pub(crate) end: u64,
}

impl Entry {
    pub(crate) fn is_dir(&self) -> bool {
        self.name.ends_with('/')
    }
}

pub(crate) fn archive(what: &'static str) -> Error {
    Error::Archive { what, entry: None }
}

/// A little-endian cursor over a header.
pub(crate) struct Le<'a>(pub(crate) &'a [u8]);

impl Le<'_> {
    fn take<const N: usize>(&mut self) -> Result<[u8; N]> {
        let (head, rest) = self.0.split_at_checked(N).ok_or(archive("truncated header"))?;
        self.0 = rest;
        head.try_into().map_err(|_| archive("truncated header"))
    }
    pub(crate) fn u16(&mut self) -> Result<u16> {
        self.take().map(u16::from_le_bytes)
    }
    pub(crate) fn u32(&mut self) -> Result<u32> {
        self.take().map(u32::from_le_bytes)
    }
    pub(crate) fn u64(&mut self) -> Result<u64> {
        self.take().map(u64::from_le_bytes)
    }
}

pub(crate) fn read_exact<R: Read + ?Sized>(r: &mut R, buf: &mut [u8], eof: &'static str) -> Result<()> {
    r.read_exact(buf)
        .map_err(|e| if e.kind() == io::ErrorKind::UnexpectedEof { archive(eof) } else { e.into() })
}

/// Reads `n` bytes (a name or an extra field) into a new buffer.
pub(crate) fn read_vec<R: Read + ?Sized>(r: &mut R, n: usize) -> Result<Vec<u8>> {
    let mut v = std::vec![0; n];
    read_exact(r, &mut v, "truncated header")?;
    Ok(v)
}

pub(crate) fn utf8_name(bytes: Vec<u8>) -> Result<String> {
    String::from_utf8(bytes).map_err(|_| archive("entry name is not UTF-8"))
}

/// The ZIP64 extended information extra field (0x0001): each value whose 32-bit field is
/// saturated is read from it, in the order size, compressed size, offset.
pub(crate) fn zip64_extra(
    extra: &[u8],
    size: &mut u64,
    compressed: &mut u64,
    offset: Option<&mut u64>,
) -> Result<()> {
    let mut rest = Le(extra);
    while !rest.0.is_empty() {
        let id = rest.u16()?;
        let len = usize::from(rest.u16()?);
        let (body, tail) = rest.0.split_at_checked(len).ok_or(archive("truncated extra field"))?;
        rest.0 = tail;
        if id == 0x0001 {
            let mut z = Le(body);
            if *size == u64::from(u32::MAX) {
                *size = z.u64()?;
            }
            if *compressed == u64::from(u32::MAX) {
                *compressed = z.u64()?;
            }
            if let Some(offset) = offset {
                if *offset == u64::from(u32::MAX) {
                    *offset = z.u64()?;
                }
            }
            return Ok(());
        }
    }
    if *size == u64::from(u32::MAX) || *compressed == u64::from(u32::MAX) {
        return Err(archive("ZIP64 sizes without a ZIP64 extra field"));
    }
    Ok(())
}

/// Checks what every entry must satisfy, from either kind of header.
pub(crate) fn check_entry(name: &str, flags: u16, method: u16, size: u64, limits: &Limits) -> Result<()> {
    if flags & 0x0041 != 0 {
        return Err(Error::Unsupported { entry: name.into(), what: "encryption" });
    }
    if method != 0 && method != 8 {
        return Err(Error::Unsupported {
            entry: name.into(),
            what: "a compression method other than Deflate or Stored",
        });
    }
    if size > limits.max_entry_size {
        return Err(Error::Limit {
            limit: Limit::EntrySize,
            at: Location { entry: Some(name.into()), ..Location::default() },
        });
    }
    Ok(())
}

/// The central directory's position, size and entry count.
struct Directory {
    entries: u64,
    size: u64,
    offset: u64,
    /// Where the directory must end: the (ZIP64) end record.
    end: u64,
}

fn find_directory<R: Read + Seek>(r: &mut R, len: u64) -> Result<Directory> {
    let tail_len = len.min(22 + 0xFFFF);
    r.seek(SeekFrom::Start(len - tail_len))?;
    let tail = read_vec(r, tail_len as usize)?;
    // The end record is the last signature whose comment reaches exactly to the end.
    let at = (0..tail.len().saturating_sub(21))
        .rev()
        .find(|&i| {
            let sig = tail.get(i..i + 4) == Some(&EOCD.to_le_bytes()[..]);
            let comment = tail
                .get(i + 20..i + 22)
                .and_then(|b| <[u8; 2]>::try_from(b).ok())
                .map(|b| usize::from(u16::from_le_bytes(b)));
            sig && comment == Some(tail.len() - i - 22)
        })
        .ok_or(archive("no end of central directory record"))?;
    let eocd_pos = len - tail_len + at as u64;
    let mut h = Le(tail.get(at + 4..).unwrap_or(&[]));
    let (disk, cd_disk) = (h.u16()?, h.u16()?);
    let (_on_disk, entries) = (h.u16()?, h.u16()?);
    let (size, offset) = (h.u32()?, h.u32()?);
    let saturated = entries == u16::MAX || size == u32::MAX || offset == u32::MAX;
    let locator = at.checked_sub(20).and_then(|l| tail.get(l..at));
    if let Some(loc) = locator.filter(|l| l.get(..4) == Some(&ZIP64_LOCATOR.to_le_bytes()[..])) {
        let mut l = Le(loc.get(4..).unwrap_or(&[]));
        let (_disk, z64_pos, disks) = (l.u32()?, l.u64()?, l.u32()?);
        if disks > 1 {
            return Err(archive("multi-disk archive"));
        }
        if z64_pos.checked_add(56).is_none_or(|end| end > eocd_pos - 20) {
            return Err(archive("ZIP64 end record outside the archive"));
        }
        r.seek(SeekFrom::Start(z64_pos))?;
        let rec = read_vec(r, 56)?;
        let mut z = Le(&rec);
        if z.u32()? != ZIP64_EOCD {
            return Err(archive("bad ZIP64 end record signature"));
        }
        let (_size, _made, _needed) = (z.u64()?, z.u16()?, z.u16()?);
        let (disk, cd_disk) = (z.u32()?, z.u32()?);
        let (_on_disk, entries, size, offset) = (z.u64()?, z.u64()?, z.u64()?, z.u64()?);
        if disk != 0 || cd_disk != 0 {
            return Err(archive("multi-disk archive"));
        }
        return Ok(Directory { entries, size, offset, end: z64_pos });
    }
    if saturated {
        return Err(archive("ZIP64 values without a ZIP64 end record"));
    }
    if disk != 0 || cd_disk != 0 {
        return Err(archive("multi-disk archive"));
    }
    Ok(Directory {
        entries: u64::from(entries),
        size: u64::from(size),
        offset: u64::from(offset),
        end: eocd_pos,
    })
}

/// Parses one central-directory header after its signature.
pub(crate) fn central_header<R: Read + ?Sized>(r: &mut R, limits: &Limits) -> Result<Entry> {
    let mut fixed = [0u8; 42];
    read_exact(r, &mut fixed, "truncated central directory")?;
    let mut h = Le(&fixed);
    let (_made, _needed, flags, method) = (h.u16()?, h.u16()?, h.u16()?, h.u16()?);
    let (_time, _date, crc) = (h.u16()?, h.u16()?, h.u32()?);
    let (mut compressed, mut size) = (u64::from(h.u32()?), u64::from(h.u32()?));
    let (name_len, extra_len, comment_len) = (h.u16()?, h.u16()?, h.u16()?);
    let (_disk, _int, _ext, mut offset) = (h.u16()?, h.u16()?, h.u32()?, u64::from(h.u32()?));
    let name = utf8_name(read_vec(r, usize::from(name_len))?)?;
    let extra = read_vec(r, usize::from(extra_len))?;
    io::copy(&mut r.take(u64::from(comment_len)), &mut io::sink())?;
    zip64_extra(&extra, &mut size, &mut compressed, Some(&mut offset)).map_err(|e| e.in_entry(&name))?;
    check_entry(&name, flags, method, size, limits)?;
    if method == 0 && compressed != size {
        return Err(Error::Archive { what: "stored entry whose sizes differ", entry: Some(name) });
    }
    Ok(Entry { name, method, crc, compressed, size, offset, end: u64::MAX })
}

/// Reads and checks the central directory of a seekable archive of `len` bytes.
pub(crate) fn read_directory<R: Read + Seek>(r: &mut R, len: u64, limits: &Limits) -> Result<Vec<Entry>> {
    let dir = find_directory(r, len)?;
    if dir.entries > limits.max_entries as u64 {
        return Err(Error::Limit { limit: Limit::Entries, at: Location::default() });
    }
    if dir.offset.checked_add(dir.size).is_none_or(|end| end > dir.end) {
        return Err(archive("central directory outside the archive"));
    }
    r.seek(SeekFrom::Start(dir.offset))?;
    let mut cd = BufReader::new(r.take(dir.size));
    let mut entries = Vec::with_capacity(dir.entries as usize);
    let mut names = HashSet::new();
    for _ in 0..dir.entries {
        let mut sig = [0u8; 4];
        read_exact(&mut cd, &mut sig, "truncated central directory")?;
        if u32::from_le_bytes(sig) != CENTRAL {
            return Err(archive("bad central directory signature"));
        }
        let entry = central_header(&mut cd, limits)?;
        if !names.insert(entry.name.clone()) {
            return Err(Error::Archive { what: "duplicate entry name", entry: Some(entry.name) });
        }
        entries.push(entry);
    }
    // Entries may not overlap each other or the directory: local header (30 bytes and the
    // name) plus the compressed data must end before the next entry begins.
    entries.sort_by_key(|e| e.offset);
    let nexts: Vec<u64> = entries.iter().map(|e| e.offset).skip(1).chain([dir.offset]).collect();
    for (e, next) in entries.iter_mut().zip(nexts) {
        let end = e.offset.checked_add(30 + e.name.len() as u64).and_then(|x| x.checked_add(e.compressed));
        if end.is_none_or(|end| end > next) {
            return Err(Error::Archive { what: "overlapping entries", entry: Some(e.name.clone()) });
        }
        e.end = next;
    }
    Ok(entries)
}

/// Opens an entry of a seekable archive: checks its local header against the directory's
/// record and returns its checked, decompressed bytes.
pub(crate) fn open_entry<R: Read + Seek>(
    mut r: R,
    entry: &Entry,
    name: Arc<str>,
) -> Result<EntryReader<io::Take<BufReader<R>>>> {
    r.seek(SeekFrom::Start(entry.offset))?;
    let mut r = BufReader::new(r);
    let mut fixed = [0u8; 30];
    read_exact(&mut r, &mut fixed, "truncated local header")?;
    let mut h = Le(&fixed);
    if h.u32()? != LOCAL {
        return Err(Error::Archive { what: "bad local header signature", entry: Some(entry.name.clone()) });
    }
    let (_needed, flags, method) = (h.u16()?, h.u16()?, h.u16()?);
    let (_time, _date, _crc, _c, _s) = (h.u16()?, h.u16()?, h.u32()?, h.u32()?, h.u32()?);
    let (name_len, extra_len) = (h.u16()?, h.u16()?);
    let local_name = read_vec(&mut r, usize::from(name_len))?;
    if local_name != entry.name.as_bytes() || method != entry.method {
        return Err(Error::Archive {
            what: "local header differs from the central directory",
            entry: Some(entry.name.clone()),
        });
    }
    check_entry(
        &entry.name,
        flags,
        method,
        entry.size,
        &Limits { max_entry_size: u64::MAX, ..Limits::default() },
    )?;
    io::copy(&mut (&mut r).take(u64::from(extra_len)), &mut io::sink())?;
    let data_end = entry.offset + 30 + u64::from(name_len) + u64::from(extra_len) + entry.compressed;
    if data_end > entry.end {
        return Err(Error::Archive { what: "overlapping entries", entry: Some(entry.name.clone()) });
    }
    Ok(EntryReader::new(r.take(entry.compressed), entry, name))
}

enum Body<B> {
    Stored(B),
    Deflate(DeflateDecoder<B>),
}

/// An entry's decompressed bytes, checked: never more than the declared size, and at the
/// end, the declared size and CRC-32 exactly. A mismatch is [`Error::Checksum`].
pub(crate) struct EntryReader<B> {
    body: Body<B>,
    crc: Crc,
    count: u64,
    expected_crc: u32,
    expected_size: u64,
    name: Arc<str>,
    checked: bool,
}

impl<B: BufRead> EntryReader<B> {
    pub(crate) fn new(body: B, entry: &Entry, name: Arc<str>) -> Self {
        let body =
            if entry.method == 8 { Body::Deflate(DeflateDecoder::new(body)) } else { Body::Stored(body) };
        EntryReader {
            body,
            crc: Crc::new(),
            count: 0,
            expected_crc: entry.crc,
            expected_size: entry.size,
            name,
            checked: false,
        }
    }

    fn mismatch(&self) -> io::Error {
        Error::Checksum { entry: String::from(&*self.name) }.into_io()
    }
}

impl<B: BufRead> Read for EntryReader<B> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.checked || buf.is_empty() {
            return Ok(0);
        }
        // Never ask for more than one byte beyond the declared size.
        let room = self.expected_size.saturating_sub(self.count) + 1;
        let want = buf.len().min(usize::try_from(room).unwrap_or(usize::MAX));
        let Some(buf) = buf.get_mut(..want) else { return Ok(0) };
        let n = match &mut self.body {
            Body::Stored(r) => r.read(buf),
            Body::Deflate(r) => r.read(buf),
        };
        let n = match n {
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::UnexpectedEof || e.kind() == io::ErrorKind::InvalidInput => {
                // flate2 reports a truncated or corrupt deflate stream this way.
                self.checked = true;
                let what = if e.kind() == io::ErrorKind::UnexpectedEof {
                    "truncated entry"
                } else {
                    "corrupt compressed data"
                };
                return Err(Error::Archive { what, entry: Some(String::from(&*self.name)) }.into_io());
            }
            Err(e) => return Err(e),
        };
        let Some(data) = buf.get(..n) else { return Ok(0) };
        self.crc.update(data);
        self.count += n as u64;
        let total = self.count;
        if total > self.expected_size
            || (n == 0 && (total != self.expected_size || self.crc.sum() != self.expected_crc))
        {
            self.checked = true;
            return Err(self.mismatch());
        }
        if n == 0 {
            self.checked = true;
        }
        Ok(n)
    }
}
