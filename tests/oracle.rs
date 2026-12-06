//! The record reader against an independent parser: quick-xml reads the same generated
//! documents, and both must yield the same records. A third check compares both with what
//! the generator meant to write.
#![allow(clippy::unwrap_used, clippy::panic)]

use mastr::xml::RecordReader;
use quick_xml::Reader;
use quick_xml::events::Event;

type Records = Vec<Vec<(String, String)>>;

/// xorshift64*: deterministic, no dependency.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn pick<'a, T>(&mut self, xs: &'a [T]) -> &'a T {
        &xs[self.below(xs.len() as u64) as usize]
    }
}

const NAMES: &[&str] = &[
    "EinheitMastrNummer",
    "Ort",
    "Plz",
    "Bemerkung",
    "A",
    "x_y",
    "Feld.1",
    "Feld-2",
    "Nettonennleistung_nv",
];
const PIECES: &[&str] = &["a", "Süd", "ß", "𝄞", "€", " ", "  ", "\t", "\n", "0", "123.456", "Straße 1", "Ä"];

/// One field's wire text and the value it means.
fn text(rng: &mut Rng) -> (String, String) {
    let (mut wire, mut value) = (String::new(), String::new());
    for _ in 0..rng.below(8) {
        match rng.below(12) {
            0 => {
                let (w, v) = *rng.pick(&[
                    ("&amp;", "&"),
                    ("&lt;", "<"),
                    ("&gt;", ">"),
                    ("&quot;", "\""),
                    ("&apos;", "'"),
                ]);
                wire.push_str(w);
                value.push_str(v);
            }
            1 => {
                let c = *rng.pick(&['\r', '\n', 'ä', '🙂', '\t', 'x']);
                let code = c as u32;
                wire.push_str(&if rng.below(2) == 0 {
                    format!("&#x{code:X};")
                } else {
                    format!("&#{code};")
                });
                value.push(c);
            }
            2 => {
                wire.push_str("\r\n");
                value.push('\n');
            }
            3 => {
                wire.push_str("<![CDATA[<&>]]>");
                value.push_str("<&>");
            }
            4 => wire.push_str("<!-- note -->"),
            5 => {
                wire.push('>');
                value.push('>');
            }
            _ => {
                let p = rng.pick(PIECES);
                wire.push_str(p);
                value.push_str(p);
            }
        }
    }
    (wire, value)
}

fn document(rng: &mut Rng) -> (String, Records) {
    let mut xml = String::from("<?xml version='1.0' encoding='UTF-16'?>");
    if rng.below(3) == 0 {
        xml.push_str("\n<!-- export -->\n");
    }
    xml.push_str("<EinheitenWind>");
    let mut expected = Vec::new();
    for _ in 0..rng.below(6) {
        xml.push_str(if rng.below(4) == 0 { "\n  <EinheitWind>" } else { "<EinheitWind>" });
        let mut fields = Vec::new();
        let mut used = Vec::new();
        for _ in 0..rng.below(7) {
            let name = *rng.pick(NAMES);
            if used.contains(&name) {
                continue;
            }
            used.push(name);
            match rng.below(5) {
                0 => {
                    xml.push_str(&format!("<{name}/>"));
                    fields.push((name.to_string(), String::new()));
                }
                1 => {
                    xml.push_str(&format!("<{name}></{name}>"));
                    fields.push((name.to_string(), String::new()));
                }
                _ => {
                    let (wire, value) = text(rng);
                    xml.push_str(&format!("<{name}>{wire}</{name}>"));
                    fields.push((name.to_string(), value));
                }
            }
            if rng.below(5) == 0 {
                xml.push_str(" \n");
            }
        }
        xml.push_str("</EinheitWind>");
        expected.push(fields);
    }
    xml.push_str("</EinheitenWind>");
    (xml, expected)
}

fn ours(xml: &str) -> Records {
    let mut bytes = vec![0xFF, 0xFE];
    bytes.extend(xml.encode_utf16().flat_map(u16::to_le_bytes));
    RecordReader::new(&bytes[..])
        .map(|r| r.unwrap().iter().map(|(k, v)| (k.to_string(), v.to_string())).collect())
        .collect()
}

fn quick(xml: &str) -> Records {
    let mut reader = Reader::from_str(xml);
    let mut depth = 0;
    let mut records = Vec::new();
    let mut fields: Vec<(String, String)> = Vec::new();
    loop {
        match reader.read_event().unwrap() {
            Event::Start(e) => {
                depth += 1;
                match depth {
                    2 => fields = Vec::new(),
                    3 => fields.push((e.name().as_ref().to_string(), String::new())),
                    _ => {}
                }
            }
            Event::Empty(e) => match depth {
                1 => records.push(Vec::new()),
                2 => fields.push((e.name().as_ref().to_string(), String::new())),
                _ => {}
            },
            Event::End(_) => {
                if depth == 2 {
                    records.push(std::mem::take(&mut fields));
                }
                depth -= 1;
            }
            Event::Text(t) if depth == 3 => fields.last_mut().unwrap().1.push_str(&t.xml10_content()),
            Event::CData(t) if depth == 3 => fields.last_mut().unwrap().1.push_str(&t.xml10_content()),
            Event::GeneralRef(r) if depth == 3 => {
                let c = match r.resolve_char_ref().unwrap() {
                    Some(c) => c,
                    None => match &*r.into_inner() {
                        "amp" => '&',
                        "lt" => '<',
                        "gt" => '>',
                        "quot" => '"',
                        "apos" => '\'',
                        other => panic!("entity {other}"),
                    },
                };
                fields.last_mut().unwrap().1.push(c);
            }
            Event::Eof => break,
            _ => {}
        }
    }
    records
}

#[test]
fn agrees_with_quick_xml_on_generated_documents() {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    for i in 0..3000 {
        let (xml, expected) = document(&mut rng);
        let (a, b) = (ours(&xml), quick(&xml));
        assert_eq!(a, b, "document {i} differs from quick-xml");
        assert_eq!(a, expected, "document {i} differs from the generator");
    }
}
