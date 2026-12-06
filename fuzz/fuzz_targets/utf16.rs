//! The UTF-16 decoder against `String::from_utf16`: arbitrary code units inside a field.
#![no_main]

use libfuzzer_sys::fuzz_target;
use mastr::xml::RecordReader;

fuzz_target!(|data: &[u8]| {
    let mut doc: Vec<u8> = vec![0xFF, 0xFE];
    doc.extend("<R><E><F>".encode_utf16().flat_map(u16::to_le_bytes));
    doc.extend_from_slice(data);
    doc.extend("</F></E></R>".encode_utf16().flat_map(u16::to_le_bytes));
    let result = RecordReader::new(&doc[..]).next();
    let units: Vec<u16> = data.chunks(2).map(|c| u16::from_le_bytes([c[0], *c.get(1).unwrap_or(&0)])).collect();
    let std = if data.len().is_multiple_of(2) { String::from_utf16(&units).ok() } else { None };
    match std {
        // Text without markup, references or CR must come back unchanged.
        Some(text) if !text.contains(['<', '&', '\r', ']', '>']) => {
            let record = result.expect("a record").expect("valid UTF-16 reads");
            assert_eq!(record.get("F"), Some(text.as_str()));
        }
        // Invalid UTF-16 must be refused, never replaced.
        None => assert!(matches!(result, Some(Err(_))), "malformed UTF-16 accepted"),
        Some(_) => {}
    }
});
