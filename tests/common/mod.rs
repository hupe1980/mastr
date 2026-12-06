//! A small zip writer for tests, able to write the lies a hostile archive tells.
#![allow(dead_code, clippy::unwrap_used)]

use flate2::Compression;
use flate2::write::DeflateEncoder;
use std::io::Write;

/// How to write one entry; the defaults write it honestly.
#[derive(Clone, Default)]
pub struct Opts {
    pub stored: bool,
    pub method: Option<u16>,
    pub flags: u16,
    /// Overrides for the recorded CRC and sizes (in both headers unless `local_only`).
    pub crc: Option<u32>,
    pub size: Option<u64>,
    /// A different name in the local header only.
    pub local_name: Option<String>,
    /// Override applied only to the central directory.
    pub cd_crc: Option<u32>,
    pub cd_size: Option<u64>,
    pub cd_name: Option<String>,
}

pub struct Zip {
    out: Vec<u8>,
    cd: Vec<u8>,
    count: u64,
    zip64: bool,
}

pub fn crc32(data: &[u8]) -> u32 {
    let mut c = flate2::Crc::new();
    c.update(data);
    c.sum()
}

pub fn deflate(data: &[u8]) -> Vec<u8> {
    let mut e = DeflateEncoder::new(Vec::new(), Compression::fast());
    e.write_all(data).unwrap();
    e.finish().unwrap()
}

/// `s` as the export writes it: UTF-16LE with a byte-order mark.
pub fn utf16(s: &str) -> Vec<u8> {
    let mut v = vec![0xFF, 0xFE];
    v.extend(s.encode_utf16().flat_map(u16::to_le_bytes));
    v
}

/// A kind's file as the export writes it.
pub fn xml(root: &str, record: &str, records: &[&[(&str, &str)]]) -> Vec<u8> {
    let mut s = format!("<?xml version='1.0' encoding='UTF-16'?><{root}>");
    for fields in records {
        s.push_str(&format!("<{record}>"));
        for (k, v) in *fields {
            s.push_str(&format!("<{k}>{v}</{k}>"));
        }
        s.push_str(&format!("</{record}>"));
    }
    s.push_str(&format!("</{root}>"));
    utf16(&s)
}

impl Zip {
    pub fn new() -> Self {
        Zip { out: Vec::new(), cd: Vec::new(), count: 0, zip64: false }
    }

    /// Writes ZIP64 end records and ZIP64 extra fields for every entry.
    pub fn zip64() -> Self {
        Zip { zip64: true, ..Self::new() }
    }

    pub fn add(&mut self, name: &str, data: &[u8]) -> &mut Self {
        self.add_with(name, data, Opts::default())
    }

    pub fn add_with(&mut self, name: &str, data: &[u8], o: Opts) -> &mut Self {
        let method = o.method.unwrap_or(if o.stored { 0 } else { 8 });
        let body = if method == 8 { deflate(data) } else { data.to_vec() };
        let crc = o.crc.unwrap_or_else(|| crc32(data));
        let size = o.size.unwrap_or(data.len() as u64);
        let offset = self.out.len() as u64;
        let local_name = o.local_name.clone().unwrap_or_else(|| name.to_string());
        let (c32, s32, extra) = self.sizes(size, body.len() as u64, None);
        // Local header.
        self.out.extend(0x0403_4b50u32.to_le_bytes());
        self.out.extend(45u16.to_le_bytes());
        self.out.extend(o.flags.to_le_bytes());
        self.out.extend(method.to_le_bytes());
        self.out.extend([0u8; 4]);
        self.out.extend(crc.to_le_bytes());
        self.out.extend(c32.to_le_bytes());
        self.out.extend(s32.to_le_bytes());
        self.out.extend((local_name.len() as u16).to_le_bytes());
        self.out.extend((extra.len() as u16).to_le_bytes());
        self.out.extend(local_name.as_bytes());
        self.out.extend(&extra);
        self.out.extend(&body);
        // Central directory header.
        let cd_name = o.cd_name.clone().unwrap_or_else(|| name.to_string());
        let cd_size = o.cd_size.unwrap_or(size);
        let (c32, s32, extra) = self.sizes(cd_size, body.len() as u64, Some(offset));
        let o32 = if self.zip64 { u32::MAX } else { offset as u32 };
        self.cd.extend(0x0201_4b50u32.to_le_bytes());
        self.cd.extend(45u16.to_le_bytes());
        self.cd.extend(45u16.to_le_bytes());
        self.cd.extend(o.flags.to_le_bytes());
        self.cd.extend(method.to_le_bytes());
        self.cd.extend([0u8; 4]);
        self.cd.extend(o.cd_crc.unwrap_or(crc).to_le_bytes());
        self.cd.extend(c32.to_le_bytes());
        self.cd.extend(s32.to_le_bytes());
        self.cd.extend((cd_name.len() as u16).to_le_bytes());
        self.cd.extend((extra.len() as u16).to_le_bytes());
        self.cd.extend([0u8; 10]); // comment length, disk, internal and external attributes
        self.cd.extend(o32.to_le_bytes());
        self.cd.extend(cd_name.as_bytes());
        self.cd.extend(&extra);
        self.count += 1;
        self
    }

    fn sizes(&self, size: u64, compressed: u64, offset: Option<u64>) -> (u32, u32, Vec<u8>) {
        if !self.zip64 {
            return (compressed as u32, size as u32, Vec::new());
        }
        let mut body = Vec::new();
        body.extend(size.to_le_bytes());
        body.extend(compressed.to_le_bytes());
        if let Some(offset) = offset {
            body.extend(offset.to_le_bytes());
        }
        let mut extra = Vec::new();
        extra.extend(1u16.to_le_bytes());
        extra.extend((body.len() as u16).to_le_bytes());
        extra.extend(body);
        (u32::MAX, u32::MAX, extra)
    }

    /// The archive with its central directory and end records.
    pub fn finish(&self) -> Vec<u8> {
        let mut out = self.out.clone();
        let cd_offset = out.len() as u64;
        out.extend(&self.cd);
        let cd_size = self.cd.len() as u64;
        if self.zip64 {
            let z64 = out.len() as u64;
            out.extend(0x0606_4b50u32.to_le_bytes());
            out.extend(44u64.to_le_bytes());
            out.extend(45u16.to_le_bytes());
            out.extend(45u16.to_le_bytes());
            out.extend([0u8; 8]);
            out.extend(self.count.to_le_bytes());
            out.extend(self.count.to_le_bytes());
            out.extend(cd_size.to_le_bytes());
            out.extend(cd_offset.to_le_bytes());
            out.extend(0x0706_4b50u32.to_le_bytes());
            out.extend(0u32.to_le_bytes());
            out.extend(z64.to_le_bytes());
            out.extend(1u32.to_le_bytes());
        }
        out.extend(0x0605_4b50u32.to_le_bytes());
        out.extend([0u8; 4]);
        let (n, size, offset) = if self.zip64 {
            (u16::MAX, u32::MAX, u32::MAX)
        } else {
            (self.count as u16, cd_size as u32, cd_offset as u32)
        };
        out.extend(n.to_le_bytes());
        out.extend(n.to_le_bytes());
        out.extend(size.to_le_bytes());
        out.extend(offset.to_le_bytes());
        out.extend(0u16.to_le_bytes());
        out
    }

    /// The entries without a central directory: a stream cut off before its end.
    pub fn entries_only(&self) -> Vec<u8> {
        self.out.clone()
    }
}
