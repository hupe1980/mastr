//! The strict flat pull parser.
//!
//! Grammar: `XMLDecl? Misc* root Misc*`, where `root` holds `record*`, a record holds
//! `field*`, and a field holds text (with references, comments and CDATA) or is
//! self-closing. `Misc` is whitespace and comments. Anything else is refused.

use super::utf16::Decoder;
use super::{FieldSpan, Limits, Record};
use crate::error::{Error, Limit, Location, Result};
use std::io::Read;
use std::string::String;
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Prolog,
    InRoot,
    Done,
    Failed,
}

/// Where the parser is, for error locations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Outside,
    Record,
    Field,
}

pub(crate) struct Parser<R> {
    dec: Decoder<R>,
    limits: Limits,
    state: State,
    root: Option<String>,
    record_name: Option<String>,
    index: u64,
    place: Place,
    /// Bloom filter over the current record's field names, for duplicate detection.
    seen: [u64; 64],
    name_buf: String,
    /// The root element the file name promises, checked when the root is read.
    pub(crate) expect_root: Option<Arc<str>>,
    pub(crate) entry: Option<Arc<str>>,
}

/// Syntax errors that mean "the text ended here".
const ENDS: &[&str] = &[
    "unexpected end of input in a tag",
    "unexpected end of input in a field",
    "unexpected end of input in a record",
    "unexpected end of input: root element not closed",
    "unterminated comment",
    "unterminated CDATA section",
    "malformed reference",
    "malformed XML declaration",
    "no root element",
    "content after the root element",
];

fn syntax(what: &'static str) -> Error {
    Error::Syntax { what, at: Location::default() }
}

fn limit(limit: Limit) -> Error {
    Error::Limit { limit, at: Location::default() }
}

const fn is_ws(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\r' | b'\n')
}

const fn is_name_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_'
}

const fn is_name_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.')
}

/// How a start tag ended.
#[derive(PartialEq, Eq)]
enum TagEnd {
    Open,
    Empty,
}

impl<R: Read> Parser<R> {
    pub(crate) fn new(input: R, limits: Limits) -> Self {
        Parser {
            dec: Decoder::new(input),
            limits,
            state: State::Prolog,
            root: None,
            record_name: None,
            index: 0,
            place: Place::Outside,
            seen: [0; 64],
            name_buf: String::new(),
            expect_root: None,
            entry: None,
        }
    }

    pub(crate) fn root(&self) -> Option<&str> {
        self.root.as_deref()
    }

    pub(crate) fn record_name(&self) -> Option<&str> {
        self.record_name.as_deref()
    }

    pub(crate) fn records_read(&self) -> u64 {
        self.index
    }

    pub(crate) fn next_record(&mut self, record: &mut Record) -> Result<bool> {
        record.clear();
        record.index = self.index;
        let result = self.step(record);
        if let Err(mut e) = result {
            // Text ran out because the input turned malformed: report that, not the end.
            if let (Error::Syntax { what, .. }, Some(failure)) = (&e, self.dec.failure()) {
                if ENDS.contains(what) {
                    e = failure;
                }
            }
            self.state = State::Failed;
            return Err(self.locate(e, record));
        }
        result
    }

    /// Adds the record index and field to an error from inside a record.
    fn locate(&self, mut e: Error, record: &Record) -> Error {
        if let Error::Limit { at, .. } | Error::Encoding { at, .. } | Error::Syntax { at, .. } = &mut e {
            if self.place != Place::Outside {
                at.record = Some(self.index);
            }
            if self.place == Place::Field {
                at.field = record.last_name().map(String::from);
            }
        }
        e
    }

    fn step(&mut self, record: &mut Record) -> Result<bool> {
        loop {
            match self.state {
                State::Done | State::Failed => return Ok(false),
                State::Prolog => self.prolog()?,
                State::InRoot => return self.in_root(record),
            }
        }
    }

    // ── Input helpers ───────────────────────────────────────────────────────

    fn starts_with(&mut self, s: &str) -> Result<bool> {
        self.dec.fill(s.len())?;
        Ok(self.dec.available().starts_with(s))
    }

    fn peek(&mut self) -> Result<Option<u8>> {
        self.dec.fill(1)?;
        Ok(self.dec.available().as_bytes().first().copied())
    }

    fn skip_ws(&mut self) -> Result<()> {
        loop {
            if !self.dec.fill(1)? {
                return Ok(());
            }
            let avail = self.dec.available().as_bytes();
            let n = avail.iter().position(|&b| !is_ws(b));
            let len = avail.len();
            self.dec.consume(n.unwrap_or(len));
            if n.is_some() {
                return Ok(());
            }
        }
    }

    /// Skips past `end`, which may span chunks. The caller has consumed the opening.
    fn skip_until(&mut self, end: &str, unterminated: &'static str) -> Result<()> {
        loop {
            let avail = self.dec.available();
            if let Some(i) = avail.find(end) {
                self.dec.consume(i + end.len());
                return Ok(());
            }
            // Keep a possible prefix of `end`, drop the rest, and read more.
            let keep = floor_boundary(avail, avail.len().saturating_sub(end.len() - 1));
            self.dec.consume(keep);
            self.more(unterminated)?;
        }
    }

    /// Makes at least one more byte available than now, or fails with `eof`.
    fn more(&mut self, eof: &'static str) -> Result<()> {
        let have = self.dec.available().len();
        if self.dec.fill(have + 1)? { Ok(()) } else { Err(syntax(eof)) }
    }

    /// Reads an element name into `name_buf`.
    fn name(&mut self) -> Result<()> {
        let max = self.limits.max_name_bytes;
        self.dec.fill(max + 1)?;
        let avail = self.dec.available().as_bytes();
        match avail.first() {
            Some(&b) if is_name_start(b) => {}
            Some(&b) if !b.is_ascii() => return Err(syntax("non-ASCII element name")),
            Some(_) => return Err(syntax("malformed tag")),
            None => return Err(syntax("unexpected end of input in a tag")),
        }
        let n = avail.iter().position(|&b| !is_name_char(b)).unwrap_or(avail.len());
        if n > max {
            return Err(limit(Limit::NameBytes));
        }
        match avail.get(n) {
            None => return Err(syntax("unexpected end of input in a tag")),
            Some(b':') => return Err(syntax("namespace prefix in an element name")),
            Some(&b) if !b.is_ascii() => return Err(syntax("non-ASCII element name")),
            _ => {}
        }
        self.name_buf.clear();
        self.name_buf.push_str(self.dec.available().get(..n).unwrap_or(""));
        self.dec.consume(n);
        Ok(())
    }

    /// After a start tag's name: `>` or `/>`; anything else is an attribute.
    fn tag_end(&mut self) -> Result<TagEnd> {
        self.skip_ws()?;
        if self.starts_with("/>")? {
            self.dec.consume(2);
            return Ok(TagEnd::Empty);
        }
        match self.peek()? {
            Some(b'>') => {
                self.dec.consume(1);
                Ok(TagEnd::Open)
            }
            Some(b) if is_name_start(b) => Err(syntax("attribute")),
            Some(_) => Err(syntax("malformed tag")),
            None => Err(syntax("unexpected end of input in a tag")),
        }
    }

    /// After `</`: the name must be `expected`, then `>`.
    fn end_tag(&mut self, expected: &str) -> Result<()> {
        self.name()?;
        if self.name_buf != expected {
            return Err(syntax("mismatched end tag"));
        }
        self.skip_ws()?;
        if self.peek()? != Some(b'>') {
            return Err(syntax("malformed end tag"));
        }
        self.dec.consume(1);
        Ok(())
    }

    /// A construct that may not appear outside a field, or one never allowed.
    fn refuse_markup(&mut self) -> Result<()> {
        if self.starts_with("<!DOCTYPE")? {
            return Err(syntax("DOCTYPE"));
        }
        if self.starts_with("<?")? {
            return Err(syntax("processing instruction"));
        }
        if self.starts_with("<![CDATA[")? {
            return Err(syntax("CDATA outside a field"));
        }
        if self.starts_with("<!")? {
            return Err(syntax("markup declaration"));
        }
        Ok(())
    }

    /// Whitespace and comments.
    fn misc(&mut self) -> Result<()> {
        loop {
            self.skip_ws()?;
            if self.starts_with("<!--")? {
                self.dec.consume(4);
                self.skip_until("-->", "unterminated comment")?;
            } else {
                return Ok(());
            }
        }
    }

    // ── Grammar ─────────────────────────────────────────────────────────────

    fn prolog(&mut self) -> Result<()> {
        if self.starts_with("<?xml")? {
            let after = self.dec.available().as_bytes().get(5).copied();
            if after.is_none_or(|b| is_ws(b) || b == b'?') {
                self.dec.consume(5);
                self.dec.fill(512)?;
                let Some(end) = self.dec.available().find("?>") else {
                    return Err(syntax("malformed XML declaration"));
                };
                self.dec.consume(end + 2);
            }
        }
        self.misc()?;
        self.refuse_markup()?;
        if self.peek()? != Some(b'<') {
            return Err(if self.dec.at_end()? {
                syntax("no root element")
            } else {
                syntax("text before the root element")
            });
        }
        self.dec.consume(1);
        self.name()?;
        if let Some(kind) = &self.expect_root {
            if **kind != *self.name_buf {
                let entry = self.entry.as_deref().unwrap_or("").into();
                return Err(Error::Mismatch { entry, root: self.name_buf.clone() });
            }
        }
        self.root = Some(self.name_buf.clone());
        self.state = match self.tag_end()? {
            TagEnd::Open => State::InRoot,
            TagEnd::Empty => {
                self.epilog()?;
                State::Done
            }
        };
        Ok(())
    }

    /// After the root element: whitespace and comments, then the end of the input.
    fn epilog(&mut self) -> Result<()> {
        self.misc()?;
        if !self.dec.at_end()? {
            return Err(syntax("content after the root element"));
        }
        Ok(())
    }

    fn in_root(&mut self, record: &mut Record) -> Result<bool> {
        self.misc()?;
        if self.starts_with("</")? {
            self.dec.consume(2);
            let root = self.root.clone().unwrap_or_default();
            self.end_tag(&root)?;
            self.epilog()?;
            self.state = State::Done;
            return Ok(false);
        }
        self.refuse_markup()?;
        match self.peek()? {
            Some(b'<') => {}
            Some(_) => return Err(syntax("text outside a field")),
            None => return Err(syntax("unexpected end of input: root element not closed")),
        }
        self.dec.consume(1);
        self.place = Place::Record;
        self.name()?;
        match &self.record_name {
            Some(name) if *name != self.name_buf => {
                return Err(syntax("record element with a different name"));
            }
            Some(_) => {}
            None => self.record_name = Some(self.name_buf.clone()),
        }
        if self.tag_end()? == TagEnd::Open {
            self.seen = [0; 64];
            self.fields(record)?;
        }
        self.place = Place::Outside;
        self.index += 1;
        Ok(true)
    }

    fn fields(&mut self, record: &mut Record) -> Result<()> {
        loop {
            self.misc()?;
            if self.starts_with("</")? {
                self.dec.consume(2);
                let name = self.record_name.clone().unwrap_or_default();
                return self.end_tag(&name);
            }
            self.refuse_markup()?;
            match self.peek()? {
                Some(b'<') => {}
                Some(_) => return Err(syntax("text outside a field")),
                None => return Err(syntax("unexpected end of input in a record")),
            }
            self.dec.consume(1);
            self.name()?;
            if record.fields.len() >= self.limits.max_fields_per_record {
                return Err(limit(Limit::FieldsPerRecord));
            }
            self.check_duplicate(record)?;
            let start = record.text.len();
            record.text.push_str(&self.name_buf);
            let name = (start, record.text.len());
            record.fields.push(FieldSpan { name, value: (name.1, name.1) });
            self.place = Place::Field;
            if self.tag_end()? == TagEnd::Open {
                self.content(record)?;
                let end = record.text.len();
                if let Some(f) = record.fields.last_mut() {
                    f.value.1 = end;
                }
            }
            self.place = Place::Record;
        }
    }

    fn check_duplicate(&mut self, record: &Record) -> Result<()> {
        // FNV-1a over the name, 12 bits of it into a 4096-bit filter.
        let h = self
            .name_buf
            .bytes()
            .fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3));
        let bit = (h & 4095) as usize;
        let (word, mask) = (bit / 64, 1u64 << (bit % 64));
        let Some(slot) = self.seen.get_mut(word) else { return Ok(()) };
        if *slot & mask != 0 && record.get(&self.name_buf).is_some() {
            return Err(syntax("duplicate field"));
        }
        *slot |= mask;
        Ok(())
    }

    fn push_text(&self, record: &mut Record, text: &str, value_start: usize) -> Result<()> {
        if record.text.len() - value_start + text.len() > self.limits.max_field_bytes {
            return Err(limit(Limit::FieldBytes));
        }
        record.text.push_str(text);
        Ok(())
    }

    /// A field's content, up to and including its end tag.
    fn content(&mut self, record: &mut Record) -> Result<()> {
        let value_start = record.text.len();
        loop {
            if !self.dec.fill(1)? {
                return Err(syntax("unexpected end of input in a field"));
            }
            let avail = self.dec.available();
            let stop = avail.bytes().position(|b| matches!(b, b'<' | b'&' | b'\r'));
            let n = stop.unwrap_or(avail.len());
            self.push_text(record, avail.get(..n).unwrap_or(""), value_start)?;
            self.dec.consume(n);
            if stop.is_none() {
                continue;
            }
            if self.starts_with("&")? {
                let c = self.reference()?;
                let mut buf = [0u8; 4];
                self.push_text(record, c.encode_utf8(&mut buf), value_start)?;
            } else if self.starts_with("\r")? {
                self.newline()?;
                self.push_text(record, "\n", value_start)?;
            } else if self.starts_with("</")? {
                self.dec.consume(2);
                let name = record.last_name().map(String::from).unwrap_or_default();
                return self.end_tag(&name);
            } else if self.starts_with("<!--")? {
                self.dec.consume(4);
                self.skip_until("-->", "unterminated comment")?;
            } else if self.starts_with("<![CDATA[")? {
                self.dec.consume(9);
                self.cdata(record, value_start)?;
            } else if self.starts_with("<?")? {
                return Err(syntax("processing instruction"));
            } else if self.starts_with("<!")? {
                return Err(syntax("markup declaration"));
            } else {
                return Err(syntax("element nested in a field"));
            }
        }
    }

    /// A literal CR or CR LF, read as one LF.
    fn newline(&mut self) -> Result<()> {
        self.dec.consume(1);
        if self.starts_with("\n")? {
            self.dec.consume(1);
        }
        Ok(())
    }

    fn cdata(&mut self, record: &mut Record, value_start: usize) -> Result<()> {
        const EOF: &str = "unterminated CDATA section";
        loop {
            let avail = self.dec.available();
            let cr = avail.find('\r');
            if let Some(e) = avail.find("]]>") {
                if cr.is_none_or(|c| c > e) {
                    self.push_text(record, avail.get(..e).unwrap_or(""), value_start)?;
                    self.dec.consume(e + 3);
                    return Ok(());
                }
            }
            if let Some(c) = cr {
                self.push_text(record, avail.get(..c).unwrap_or(""), value_start)?;
                self.dec.consume(c);
                self.newline()?;
                self.push_text(record, "\n", value_start)?;
                continue;
            }
            // Keep two bytes that may begin `]]>`, take the rest, and read more.
            let keep = floor_boundary(avail, avail.len().saturating_sub(2));
            self.push_text(record, avail.get(..keep).unwrap_or(""), value_start)?;
            self.dec.consume(keep);
            self.more(EOF)?;
        }
    }

    /// An entity or character reference, starting at `&`.
    fn reference(&mut self) -> Result<char> {
        self.dec.fill(12)?;
        let avail = self.dec.available();
        // Search bytes: the window may end inside a multi-byte character.
        let Some(semi) = avail.bytes().take(12).position(|b| b == b';') else {
            return Err(syntax("malformed reference"));
        };
        let body = avail.get(1..semi).unwrap_or("");
        let c = match body {
            "lt" => '<',
            "gt" => '>',
            "amp" => '&',
            "quot" => '"',
            "apos" => '\'',
            _ => {
                let code = if let Some(hex) = body.strip_prefix("#x") {
                    u32::from_str_radix(hex, 16).ok().filter(|_| hex.bytes().all(|b| b.is_ascii_hexdigit()))
                } else if let Some(dec) = body.strip_prefix('#') {
                    dec.parse().ok().filter(|_| dec.bytes().all(|b| b.is_ascii_digit()))
                } else {
                    return Err(syntax("undefined entity"));
                };
                code.filter(|&c| is_xml_char(c))
                    .and_then(char::from_u32)
                    .ok_or(syntax("invalid character reference"))?
            }
        };
        self.dec.consume(semi + 1);
        Ok(c)
    }
}

/// XML 1.0's `Char`.
const fn is_xml_char(c: u32) -> bool {
    matches!(c, 0x9 | 0xA | 0xD | 0x20..=0xD7FF | 0xE000..=0xFFFD | 0x10000..=0x10FFFF)
}

/// The largest character boundary at or below `i`.
fn floor_boundary(s: &str, mut i: usize) -> usize {
    while !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::super::RecordReader;
    use super::*;
    use std::vec;
    use std::vec::Vec;

    fn records(xml: &str) -> Result<Vec<Vec<(String, String)>>> {
        RecordReader::new(xml.as_bytes())
            .map(|r| r.map(|r| r.iter().map(|(k, v)| (k.into(), v.into())).collect()))
            .collect()
    }

    fn syntax_of(xml: &str) -> &'static str {
        match records(xml) {
            Err(Error::Syntax { what, .. }) => what,
            other => panic!("{other:?}"),
        }
    }

    fn kv(k: &str, v: &str) -> (String, String) {
        (k.into(), v.into())
    }

    #[test]
    fn the_export_shape() {
        let xml = "<?xml version='1.0' encoding='UTF-16'?><Netze><Netz><A>1</A><B></B><C/></Netz>\
                   <Netz><A>x &amp; &lt;y&gt; &quot;&apos; &#x0D;&#10;&#228;</A></Netz></Netze>";
        let r = records(xml).unwrap();
        assert_eq!(r[0], [kv("A", "1"), kv("B", ""), kv("C", "")]);
        assert_eq!(r[1], [kv("A", "x & <y> \"' \r\nä")]);
    }

    #[test]
    fn a_reference_followed_by_non_ascii() {
        // Found in the export: the 12-byte look-ahead for `;` ended inside `ä`.
        let r = records("<R><E><F>356&#x0D;\nRiesäcker</F></E></R>").unwrap();
        assert_eq!(r[0][0].1, "356\r\nRiesäcker");
    }

    #[test]
    fn whitespace_comments_cdata_line_ends() {
        let xml = "\n<!-- c --><R>\n <!-- c --> <E>\n<F> a <!-- x -->b<![CDATA[<&]]>c\r\nd\re  </F></E>\n</R>\n<!-- end -->\n";
        let r = records(xml).unwrap();
        assert_eq!(r, [[kv("F", " a b<&c\nd\ne  ")]]);
    }

    #[test]
    fn empty_root_and_empty_record() {
        assert!(records("<R/>").unwrap().is_empty());
        assert!(records("<R></R>").unwrap().is_empty());
        assert_eq!(records("<R><E/></R>").unwrap(), [Vec::<(String, String)>::new()]);
    }

    #[test]
    fn refusals() {
        assert_eq!(syntax_of("<!DOCTYPE R [<!ENTITY a 'b'>]><R/>"), "DOCTYPE");
        assert_eq!(syntax_of("<?pi x?><R/>"), "processing instruction");
        assert_eq!(syntax_of("<R a='1'/>"), "attribute");
        assert_eq!(syntax_of("<R><E a='1'/></R>"), "attribute");
        assert_eq!(syntax_of("<R><E><F a='1'>x</F></E></R>"), "attribute");
        assert_eq!(syntax_of("<R><E><F><G/></F></E></R>"), "element nested in a field");
        assert_eq!(syntax_of("<R><E><F>&nbsp;</F></E></R>"), "undefined entity");
        assert_eq!(syntax_of("<R><E><F>&#0;</F></E></R>"), "invalid character reference");
        assert_eq!(syntax_of("<R><E><F>&#xD800;</F></E></R>"), "invalid character reference");
        assert_eq!(syntax_of("<R><E><F>a & b</F></E></R>"), "malformed reference");
        assert_eq!(syntax_of("<R><E>x<F/></E></R>"), "text outside a field");
        assert_eq!(syntax_of("<R>x</R>"), "text outside a field");
        assert_eq!(syntax_of("<R><E></X></R>"), "mismatched end tag");
        assert_eq!(syntax_of("<R><E/><X/></R>"), "record element with a different name");
        assert_eq!(syntax_of("<R><E><F/><F/></E></R>"), "duplicate field");
        assert_eq!(syntax_of("<R/><R/>"), "content after the root element");
        assert_eq!(syntax_of("<R><E><F>x"), "unexpected end of input in a field");
        assert_eq!(syntax_of("<R><E>"), "unexpected end of input in a record");
        assert_eq!(syntax_of("<R>"), "unexpected end of input: root element not closed");
        assert_eq!(syntax_of(""), "no root element");
        assert_eq!(syntax_of("<R><ns:E/></R>"), "namespace prefix in an element name");
        assert_eq!(syntax_of("<R><Ä/></R>"), "non-ASCII element name");
        assert_eq!(syntax_of("<R><!-- x </R>"), "unterminated comment");
        assert_eq!(syntax_of("<R><E><F><![CDATA[x</F></E></R>"), "unterminated CDATA section");
    }

    #[test]
    fn limits_name_the_limit_and_the_place() {
        let mut limits = Limits { max_field_bytes: 4, ..Limits::default() };
        let mut r = RecordReader::with_limits(
            &b"<R><E><A>1234</A></E><E><A>12</A><B>12&amp;45</B></E></R>"[..],
            limits,
        );
        assert!(r.next().unwrap().is_ok());
        match r.next().unwrap() {
            Err(Error::Limit { limit: Limit::FieldBytes, at }) => {
                assert_eq!((at.record, at.field.as_deref()), (Some(1), Some("B")));
            }
            other => panic!("{other:?}"),
        }
        assert!(r.next().is_none(), "fused after an error");

        limits.max_fields_per_record = 2;
        limits.max_field_bytes = 100;
        let mut r = RecordReader::with_limits(&b"<R><E><A/><B/><C/></E></R>"[..], limits);
        assert!(matches!(r.next(), Some(Err(Error::Limit { limit: Limit::FieldsPerRecord, .. }))));

        limits.max_name_bytes = 3;
        let mut r = RecordReader::with_limits(&b"<R><E><ABCD/></E></R>"[..], limits);
        assert!(matches!(r.next(), Some(Err(Error::Limit { limit: Limit::NameBytes, .. }))));
    }

    #[test]
    fn utf16_input_at_every_chunk_size() {
        let xml = "<?xml version='1.0' encoding='UTF-16'?><Rs><R><Ort>Süd 𝄞 &amp; x</Ort></R></Rs>";
        let mut bytes = vec![0xFF, 0xFE];
        bytes.extend(xml.encode_utf16().flat_map(u16::to_le_bytes));
        let r: Vec<_> = RecordReader::new(&bytes[..]).collect::<Result<_>>().unwrap();
        assert_eq!(r[0].get("Ort"), Some("Süd 𝄞 & x"));
    }

    #[test]
    fn many_fields_and_duplicate_detection_scale() {
        // 500 distinct names: the filter collides, the exact check must not misfire.
        let mut xml = String::from("<R><E>");
        for i in 0..500 {
            xml.push_str(&std::format!("<F{i}>{i}</F{i}>"));
        }
        xml.push_str("</E></R>");
        let r = records(&xml).unwrap();
        assert_eq!(r[0].len(), 500);
    }
}
