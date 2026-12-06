//! Decoding the export's UTF-16LE (or UTF-8) into UTF-8 text, strictly.
//!
//! The byte-order mark decides: `FF FE` is UTF-16LE, `EF BB BF` or a leading `<` or
//! whitespace is UTF-8. A lone surrogate, an odd trailing byte or malformed UTF-8 is an error
//! at its byte offset; nothing is ever replaced by U+FFFD.

use crate::error::{Error, Location, Result};
use std::io::{ErrorKind, Read};
use std::string::String;
use std::vec;
use std::vec::Vec;

const CHUNK: usize = 64 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Encoding {
    Utf16Le,
    Utf8,
}

/// A buffered UTF-8 view of the input. Text is appended by `fill` and taken by `consume`;
/// the buffer holds at most one decoded chunk beyond what the parser asks to see at once.
pub(crate) struct Decoder<R> {
    input: R,
    raw: Vec<u8>,
    raw_len: usize,
    /// The input offset of `raw[0]`.
    raw_offset: u64,
    text: String,
    pos: usize,
    encoding: Option<Encoding>,
    eof: bool,
    /// The offset of malformed input. Text before it is still served; the error is raised
    /// once the parser needs text beyond it, so it carries the parser's position.
    failed_at: Option<u64>,
}

fn encoding_error(offset: u64) -> Error {
    Error::Encoding { offset, at: Location::default() }
}

impl<R: Read> Decoder<R> {
    pub(crate) fn new(input: R) -> Self {
        Decoder {
            input,
            raw: vec![0; CHUNK],
            raw_len: 0,
            raw_offset: 0,
            text: String::new(),
            pos: 0,
            encoding: None,
            eof: false,
            failed_at: None,
        }
    }

    /// The decoded text not yet consumed.
    pub(crate) fn available(&self) -> &str {
        self.text.get(self.pos..).unwrap_or("")
    }

    /// Takes `n` bytes of the available text. `n` must end on a character boundary, which
    /// holds for every position the parser reaches by ASCII delimiters.
    pub(crate) fn consume(&mut self, n: usize) {
        self.pos = (self.pos + n).min(self.text.len());
    }

    /// Makes at least `min` bytes available, unless the input ends (or turns malformed)
    /// first. Returns whether they are. Malformed input is an error once nothing before it
    /// is left.
    pub(crate) fn fill(&mut self, min: usize) -> Result<bool> {
        while self.text.len() - self.pos < min {
            if let Some(offset) = self.failed_at {
                return if self.available().is_empty() { Err(encoding_error(offset)) } else { Ok(false) };
            }
            if self.eof && self.raw_len == 0 {
                return Ok(false);
            }
            if self.pos > 0 {
                self.text.drain(..self.pos);
                self.pos = 0;
            }
            self.decode_more()?;
        }
        Ok(true)
    }

    /// The pending error about malformed input, if the decoder has met one.
    pub(crate) fn failure(&self) -> Option<Error> {
        self.failed_at.map(encoding_error)
    }

    /// Whether the input is exhausted and every byte decoded.
    pub(crate) fn at_end(&mut self) -> Result<bool> {
        Ok(!self.fill(1)?)
    }

    fn read_raw(&mut self) -> Result<()> {
        while !self.eof && self.raw_len < self.raw.len() {
            let Some(buf) = self.raw.get_mut(self.raw_len..) else { break };
            match self.input.read(buf) {
                Ok(0) => self.eof = true,
                Ok(n) => {
                    self.raw_len += n;
                    // One read per call is enough to make progress.
                    if self.raw_len >= 4 {
                        break;
                    }
                }
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) => return Err(Error::from(e)),
            }
        }
        Ok(())
    }

    /// Drops `n` decoded raw bytes from the front of `raw`.
    fn shift_raw(&mut self, n: usize) {
        self.raw.copy_within(n..self.raw_len, 0);
        self.raw_len -= n;
        self.raw_offset += n as u64;
    }

    fn decode_more(&mut self) -> Result<()> {
        self.read_raw()?;
        let encoding = match self.encoding {
            Some(e) => e,
            None => {
                // Sniff on the first three bytes, or fewer at the end of the input.
                while self.raw_len < 3 && !self.eof {
                    self.read_raw()?;
                }
                let head = self.raw.get(..self.raw_len.min(3)).unwrap_or(&[]);
                let (encoding, bom) = match head {
                    [0xFF, 0xFE, ..] => (Encoding::Utf16Le, 2),
                    [0xEF, 0xBB, 0xBF] => (Encoding::Utf8, 3),
                    [0xFE, 0xFF, ..] => return Err(syntax("UTF-16 big-endian input")),
                    [b'<', 0, ..] => return Err(syntax("UTF-16 input without a byte-order mark")),
                    _ => (Encoding::Utf8, 0),
                };
                self.shift_raw(bom);
                self.encoding = Some(encoding);
                encoding
            }
        };
        match encoding {
            Encoding::Utf16Le => self.decode_utf16(),
            Encoding::Utf8 => self.decode_utf8(),
        }
    }

    fn decode_utf16(&mut self) -> Result<()> {
        let raw = self.raw.get(..self.raw_len).unwrap_or(&[]);
        let mut i = 0;
        let mut ascii = [0u8; 256];
        while let Some(&[lo, hi]) = raw.get(i..i + 2) {
            if hi == 0 && lo < 0x80 {
                // A run of ASCII, copied in batches.
                let mut n = 0;
                while let (Some(&[lo, 0]), Some(slot)) = (raw.get(i..i + 2), ascii.get_mut(n)) {
                    if lo >= 0x80 {
                        break;
                    }
                    *slot = lo;
                    n += 1;
                    i += 2;
                }
                let run = ascii.get(..n).unwrap_or(&[]);
                self.text.push_str(core::str::from_utf8(run).unwrap_or(""));
                continue;
            }
            let unit = u16::from_le_bytes([lo, hi]);
            let c = match unit {
                0xD800..=0xDBFF => {
                    let Some(&[lo2, hi2]) = raw.get(i + 2..i + 4) else {
                        if self.eof {
                            self.failed_at = Some(self.raw_offset + i as u64);
                        }
                        break; // or the low surrogate is in the next chunk
                    };
                    let low = u16::from_le_bytes([lo2, hi2]);
                    if !(0xDC00..=0xDFFF).contains(&low) {
                        self.failed_at = Some(self.raw_offset + i as u64);
                        break;
                    }
                    let code = 0x10000 + ((u32::from(unit) - 0xD800) << 10) + (u32::from(low) - 0xDC00);
                    i += 2;
                    char::from_u32(code)
                }
                0xDC00..=0xDFFF => None,
                _ => char::from_u32(u32::from(unit)),
            };
            let Some(c) = c else {
                self.failed_at = Some(self.raw_offset + i as u64);
                break;
            };
            self.text.push(c);
            i += 2;
        }
        if self.eof && self.raw_len - i == 1 && self.failed_at.is_none() {
            self.failed_at = Some(self.raw_offset + i as u64);
        }
        self.shift_raw(i);
        Ok(())
    }

    fn decode_utf8(&mut self) -> Result<()> {
        let raw = self.raw.get(..self.raw_len).unwrap_or(&[]);
        let (valid, rest_ok) = match core::str::from_utf8(raw) {
            Ok(s) => (s, true),
            Err(e) => {
                let valid = raw.get(..e.valid_up_to()).unwrap_or(&[]);
                // An incomplete sequence at the end of the chunk may continue in the next.
                let incomplete = e.error_len().is_none() && !self.eof;
                (core::str::from_utf8(valid).unwrap_or(""), incomplete)
            }
        };
        let n = valid.len();
        self.text.push_str(valid);
        if !rest_ok {
            self.failed_at = Some(self.raw_offset + n as u64);
            return Ok(());
        }
        self.shift_raw(n);
        Ok(())
    }
}

fn syntax(what: &'static str) -> Error {
    Error::Syntax { what, at: Location::default() }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use std::io::Read;

    /// A reader that returns at most `n` bytes per call.
    struct Trickle<'a>(&'a [u8], usize);

    impl Read for Trickle<'_> {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            let n = self.0.len().min(self.1).min(buf.len());
            buf[..n].copy_from_slice(&self.0[..n]);
            self.0 = &self.0[n..];
            Ok(n)
        }
    }

    fn decode(bytes: &[u8], step: usize) -> Result<String> {
        let mut d = Decoder::new(Trickle(bytes, step));
        let mut out = String::new();
        while d.fill(1)? {
            out.push_str(d.available());
            let n = d.available().len();
            d.consume(n);
        }
        Ok(out)
    }

    fn utf16(s: &str) -> Vec<u8> {
        let mut v = vec![0xFF, 0xFE];
        v.extend(s.encode_utf16().flat_map(u16::to_le_bytes));
        v
    }

    #[test]
    fn utf16_at_every_split() {
        let s = "<a>Süd 𝄞 &amp; \u{0D}x</a>";
        let bytes = utf16(s);
        for step in 1..bytes.len() {
            assert_eq!(decode(&bytes, step).unwrap(), s, "step {step}");
        }
    }

    #[test]
    fn utf8_with_and_without_bom() {
        let s = "<a>Süd 𝄞</a>";
        for step in 1..8 {
            assert_eq!(decode(s.as_bytes(), step).unwrap(), s);
            let mut b = vec![0xEF, 0xBB, 0xBF];
            b.extend_from_slice(s.as_bytes());
            assert_eq!(decode(&b, step).unwrap(), s);
        }
    }

    #[test]
    fn malformed_utf16_reports_the_offset() {
        // A lone high surrogate at byte offset 1000.
        let mut b = utf16(&"a".repeat(499));
        assert_eq!(b.len(), 1000);
        b.extend_from_slice(&[0x00, 0xD8, b'a', 0]);
        for step in [1, 3, 64, 4096] {
            match decode(&b, step) {
                Err(Error::Encoding { offset: 1000, .. }) => {}
                other => panic!("{other:?}"),
            }
        }
        // A lone low surrogate, an odd trailing byte, a high surrogate at the end.
        let mut lone_low = utf16("ab");
        lone_low.extend_from_slice(&[0x00, 0xDC]);
        let mut odd = utf16("ab");
        odd.push(b'c');
        let mut high_at_end = utf16("ab");
        high_at_end.extend_from_slice(&[0x00, 0xD8]);
        for b in [lone_low, odd, high_at_end] {
            assert!(matches!(decode(&b, 7), Err(Error::Encoding { offset: 6, .. })));
        }
    }

    #[test]
    fn malformed_utf8_reports_the_offset() {
        let b = b"<a>\xC3\x28</a>";
        assert!(matches!(decode(b, 2), Err(Error::Encoding { offset: 3, .. })));
        let truncated = b"<a>\xC3";
        assert!(matches!(decode(truncated, 1), Err(Error::Encoding { offset: 3, .. })));
    }

    #[test]
    fn refused_encodings() {
        assert!(matches!(decode(&[0xFE, 0xFF, 0, b'<'], 4), Err(Error::Syntax { .. })));
        assert!(matches!(decode(&[b'<', 0, b'a', 0], 4), Err(Error::Syntax { .. })));
    }
}
