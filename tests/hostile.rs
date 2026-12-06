//! Hostile input: one test per acceptance scenario of the security requirements, plus the
//! archive shapes the reader must handle. Archives are built in memory.
#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use common::{Opts, Zip, utf16, xml};
use mastr::{Error, Export, Limit, Limits};

fn wind(records: &[&[(&str, &str)]]) -> Vec<u8> {
    xml("EinheitenWind", "EinheitWind", records)
}

fn count(export: &Export, kind: &str) -> Result<usize, Error> {
    export.records(kind)?.try_fold(0, |n, r| r.map(|_| n + 1))
}

fn stream_all(bytes: &[u8]) -> Result<usize, Error> {
    let mut stream = Export::stream(bytes);
    let mut n = 0;
    while let Some(part) = stream.next_part()? {
        for r in part.records() {
            r?;
            n += 1;
        }
    }
    Ok(n)
}

#[test]
fn an_honest_archive_reads_three_ways() {
    let mut z = Zip::new();
    z.add("EinheitenWind_1.xml", &wind(&[&[("A", "1")], &[("A", "2")]]));
    z.add("EinheitenWind_2.xml", &wind(&[&[("A", "3")]]));
    z.add_with(
        "Netze.xml",
        &xml("Netze", "Netz", &[&[("B", "x")]]),
        Opts { stored: true, ..Opts::default() },
    );
    z.add("NOTICE", b"not a kind");
    let bytes = z.finish();
    let export = Export::from_bytes(bytes.clone()).unwrap();
    assert_eq!(export.kinds().iter().map(|k| k.name()).collect::<Vec<_>>(), ["EinheitenWind", "Netze"]);
    assert_eq!(export.ignored(), ["NOTICE"]);
    assert_eq!(count(&export, "EinheitenWind").unwrap(), 3);
    assert_eq!(stream_all(&bytes).unwrap(), 4);
    // Unpacked into a directory.
    let dir = std::env::temp_dir().join(format!("mastr-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("EinheitenWind_1.xml"), wind(&[&[("A", "1")], &[("A", "2")]])).unwrap();
    std::fs::write(dir.join("EinheitenWind_2.xml"), wind(&[&[("A", "3")]])).unwrap();
    let from_dir = Export::open(&dir).unwrap();
    assert_eq!(count(&from_dir, "EinheitenWind").unwrap(), 3);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn parts_are_ordered_numerically() {
    let mut z = Zip::new();
    for i in [10, 2, 1, 3, 4, 5, 6, 7, 8, 9] {
        z.add(&format!("EinheitenWind_{i}.xml"), &wind(&[&[("N", &i.to_string())]]));
    }
    let export = Export::from_bytes(z.finish()).unwrap();
    let order: Vec<String> =
        export.records("EinheitenWind").unwrap().map(|r| r.unwrap().get("N").unwrap().into()).collect();
    assert_eq!(order, ["1", "2", "3", "4", "5", "6", "7", "8", "9", "10"]);
}

#[test]
fn a_missing_part_or_a_mixed_kind_is_refused() {
    let mut z = Zip::new();
    z.add("EinheitenWind_1.xml", &wind(&[])).add("EinheitenWind_3.xml", &wind(&[]));
    assert!(matches!(
        Export::from_bytes(z.finish()),
        Err(Error::Archive { what: "a numbered part is missing", .. })
    ));
    let mut z = Zip::new();
    z.add("EinheitenWind.xml", &wind(&[])).add("EinheitenWind_1.xml", &wind(&[]));
    assert!(matches!(Export::from_bytes(z.finish()), Err(Error::Archive { .. })));
}

#[test]
fn zip64_reads_like_any_archive() {
    let mut z = Zip::zip64();
    z.add("EinheitenWind_1.xml", &wind(&[&[("A", "1")]])).add("EinheitenWind_2.xml", &wind(&[&[("A", "2")]]));
    let bytes = z.finish();
    assert_eq!(count(&Export::from_bytes(bytes.clone()).unwrap(), "EinheitenWind").unwrap(), 2);
    assert_eq!(stream_all(&bytes).unwrap(), 2);
}

#[test]
fn an_empty_kind_has_no_records() {
    let mut z = Zip::new();
    z.add("Netze.xml", &utf16("<?xml version='1.0'?><Netze/>"));
    assert_eq!(count(&Export::from_bytes(z.finish()).unwrap(), "Netze").unwrap(), 0);
}

// ── entry limits ─────────────────────────────────────────────────────────────────────────

#[test]
fn an_entry_larger_than_declared_stops_at_its_declared_size() {
    // The header declares 1 KiB; the data unpack to 1 MiB.
    let big = vec![b'x'; 1 << 20];
    let mut z = Zip::new();
    z.add_with("EinheitenWind.xml", &big, Opts { size: Some(1024), ..Opts::default() });
    let export = Export::from_bytes(z.finish()).unwrap();
    let mut reader = export.parts("EinheitenWind").unwrap()[0].records().unwrap();
    match reader.next() {
        Some(Err(Error::Checksum { entry })) => assert_eq!(entry, "EinheitenWind.xml"),
        Some(Err(Error::Syntax { .. })) => panic!("read past the declared size"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn an_entry_declared_beyond_the_limit_is_refused() {
    let mut z = Zip::new();
    z.add("EinheitenWind.xml", &wind(&[&[("A", "1")]]));
    let mut limits = Limits::default();
    limits.max_entry_size = 16;
    match Export::from_bytes_with(z.finish(), limits) {
        Err(e @ Error::Limit { limit: Limit::EntrySize, .. }) => {
            assert!(e.to_string().contains("max_entry_size"))
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn encrypted_and_unknown_methods_are_refused() {
    let mut z = Zip::new();
    z.add_with("EinheitenWind.xml", &wind(&[]), Opts { flags: 1, ..Opts::default() });
    match Export::from_bytes(z.finish()) {
        Err(e @ Error::Unsupported { .. }) => assert!(e.to_string().contains("encryption")),
        other => panic!("{other:?}"),
    }
    let mut z = Zip::new();
    z.add_with("EinheitenWind.xml", &wind(&[]), Opts { method: Some(12), ..Opts::default() }); // Bzip2
    match Export::from_bytes(z.finish()) {
        Err(e @ Error::Unsupported { .. }) => assert!(e.to_string().contains("compression method")),
        other => panic!("{other:?}"),
    }
    // In a stream too.
    let mut z = Zip::new();
    z.add_with("EinheitenWind.xml", &wind(&[]), Opts { method: Some(12), ..Opts::default() });
    assert!(matches!(stream_all(&z.finish()), Err(Error::Unsupported { .. })));
}

#[test]
fn too_many_entries_are_refused() {
    let mut z = Zip::new();
    for i in 1..=5 {
        z.add(&format!("EinheitenWind_{i}.xml"), &wind(&[]));
    }
    let mut limits = Limits::default();
    limits.max_entries = 4;
    let bytes = z.finish();
    assert!(matches!(
        Export::from_bytes_with(bytes.clone(), limits),
        Err(Error::Limit { limit: Limit::Entries, .. })
    ));
    let mut stream = Export::stream_with(&bytes[..], limits);
    let err = loop {
        match stream.next_part() {
            Ok(Some(_)) => {}
            Ok(None) => panic!("accepted"),
            Err(e) => break e,
        }
    };
    assert!(matches!(err, Error::Limit { limit: Limit::Entries, .. }));
}

#[test]
fn overlapping_entries_are_refused() {
    // Two directory records pointing at the same data: the non-recursive zip bomb.
    let mut z = Zip::new();
    z.add("EinheitenWind_1.xml", &wind(&[&[("A", "1")]]));
    let mut bytes = z.finish();
    // Duplicate the single central-directory record under another name.
    let eocd = bytes.len() - 22;
    let cd_offset = u32::from_le_bytes(bytes[eocd + 16..eocd + 20].try_into().unwrap()) as usize;
    let mut record = bytes[cd_offset..eocd].to_vec();
    let name_at = 46;
    record[name_at + 14] = b'2'; // EinheitenWind_2.xml
    bytes.splice(eocd..eocd, record.iter().copied());
    let eocd = bytes.len() - 22;
    bytes[eocd + 8..eocd + 10].copy_from_slice(&2u16.to_le_bytes());
    bytes[eocd + 10..eocd + 12].copy_from_slice(&2u16.to_le_bytes());
    let cd_size = (eocd - cd_offset) as u32;
    bytes[eocd + 12..eocd + 16].copy_from_slice(&cd_size.to_le_bytes());
    assert!(matches!(Export::from_bytes(bytes), Err(Error::Archive { what: "overlapping entries", .. })));
}

// ── token limits ─────────────────────────────────────────────────────────────────────────

#[test]
fn a_field_beyond_the_limit_names_the_limit_and_the_record() {
    let long = "x".repeat(2 << 20);
    let mut z = Zip::new();
    z.add("EinheitenWind.xml", &wind(&[&[("A", "1")], &[("Bemerkung", &long)]]));
    let export = Export::from_bytes(z.finish()).unwrap();
    let err = export.records("EinheitenWind").unwrap().find_map(Result::err).unwrap();
    match &err {
        Error::Limit { limit: Limit::FieldBytes, at } => {
            assert_eq!(at.record, Some(1));
            assert_eq!(at.field.as_deref(), Some("Bemerkung"));
            assert_eq!(at.entry.as_deref(), Some("EinheitenWind.xml"));
        }
        other => panic!("{other:?}"),
    }
    assert!(err.to_string().contains("max_field_bytes"));
}

#[test]
fn a_record_that_never_closes_ends_at_a_limit() {
    let mut s = String::from("<?xml version='1.0'?><EinheitenWind><EinheitWind>");
    for i in 0..10_000 {
        s.push_str(&format!("<F{i}>v</F{i}>"));
    }
    let mut z = Zip::new();
    z.add("EinheitenWind.xml", &utf16(&s));
    let export = Export::from_bytes(z.finish()).unwrap();
    let err = export.records("EinheitenWind").unwrap().find_map(Result::err).unwrap();
    assert!(matches!(err, Error::Limit { limit: Limit::FieldsPerRecord, .. }), "{err:?}");
}

// ── strict shape ─────────────────────────────────────────────────────────────────────────

#[test]
fn a_doctype_with_entities_is_refused_before_expansion() {
    let bomb = "<?xml version='1.0'?><!DOCTYPE EinheitenWind [<!ENTITY a 'aaaaaaaaaa'><!ENTITY b '&a;&a;&a;&a;&a;&a;&a;&a;&a;&a;'>]>\
                <EinheitenWind><EinheitWind><A>&b;</A></EinheitWind></EinheitenWind>";
    let mut z = Zip::new();
    z.add("EinheitenWind.xml", &utf16(bomb));
    let export = Export::from_bytes(z.finish()).unwrap();
    let err = export.records("EinheitenWind").unwrap().next().unwrap().unwrap_err();
    assert!(matches!(err, Error::Syntax { what: "DOCTYPE", .. }), "{err:?}");
}

#[test]
fn an_element_inside_a_field_ends_the_part() {
    let mut z = Zip::new();
    z.add("EinheitenWind.xml", &wind(&[&[("A", "1")], &[("A", "<X>1</X>")], &[("A", "3")]]));
    let export = Export::from_bytes(z.finish()).unwrap();
    let results: Vec<_> = export.records("EinheitenWind").unwrap().collect();
    assert_eq!(results.len(), 2, "the part ends at the error");
    assert!(matches!(&results[1], Err(Error::Syntax { what: "element nested in a field", .. })));
}

// ── the root must be the kind the file name gives ────────────────────────────────────────

#[test]
fn a_root_differing_from_the_file_name_is_refused() {
    let mut z = Zip::new();
    z.add("EinheitenWind_1.xml", &wind(&[]));
    z.add("EinheitenWind_2.xml", &xml("EinheitenSolar", "EinheitSolar", &[&[("A", "1")]]));
    let bytes = z.finish();
    let export = Export::from_bytes(bytes.clone()).unwrap();
    let err = export.records("EinheitenWind").unwrap().find_map(Result::err).unwrap();
    let text = err.to_string();
    assert!(matches!(err, Error::Mismatch { .. }));
    assert!(text.contains("EinheitenWind_2.xml") && text.contains("EinheitenSolar"), "{text}");
    assert!(matches!(stream_all(&bytes), Err(Error::Mismatch { .. })));
}

// ── strict UTF-16 ────────────────────────────────────────────────────────────────────────

#[test]
fn a_lone_surrogate_is_refused_at_its_offset() {
    let head = "<?xml version='1.0'?><EinheitenWind><EinheitWind><A>";
    let mut data = utf16(head);
    while data.len() < 1000 {
        data.extend("x".encode_utf16().flat_map(u16::to_le_bytes));
    }
    assert_eq!(data.len(), 1000);
    data.extend([0x00, 0xD8]);
    data.extend(utf16("</A></EinheitWind></EinheitenWind>").split_off(2));
    let mut z = Zip::new();
    z.add("EinheitenWind.xml", &data);
    let export = Export::from_bytes(z.finish()).unwrap();
    let err = export.records("EinheitenWind").unwrap().find_map(Result::err).unwrap();
    assert!(matches!(err, Error::Encoding { offset: 1000, .. }), "{err:?}");
}

// ── a stream's directory must agree ──────────────────────────────────────────────────────

#[test]
fn a_local_name_differing_from_the_directory_is_the_last_error() {
    let mut z = Zip::new();
    z.add("EinheitenWind_1.xml", &wind(&[&[("A", "1")]]));
    z.add_with(
        "EinheitenWind_2.xml",
        &wind(&[&[("A", "2")]]),
        Opts { cd_name: Some("EinheitenWind_9.xml".into()), ..Opts::default() },
    );
    match stream_all(&z.finish()) {
        Err(e @ Error::Directory { .. }) => assert!(e.to_string().contains("EinheitenWind_2.xml"), "{e}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_crc_or_size_differing_from_the_directory_is_an_error() {
    let mut z = Zip::new();
    z.add_with("EinheitenWind.xml", &wind(&[&[("A", "1")]]), Opts { cd_crc: Some(1), ..Opts::default() });
    assert!(matches!(stream_all(&z.finish()), Err(Error::Directory { .. })));
    let mut z = Zip::new();
    z.add_with("EinheitenWind.xml", &wind(&[&[("A", "1")]]), Opts { cd_size: Some(3), ..Opts::default() });
    assert!(matches!(stream_all(&z.finish()), Err(Error::Directory { .. })));
}

#[test]
fn a_stream_cut_before_its_directory_ends_in_an_error() {
    let mut z = Zip::new();
    z.add("EinheitenWind.xml", &wind(&[&[("A", "1")]]));
    match stream_all(&z.entries_only()) {
        Err(e @ Error::Directory { .. }) => assert!(e.to_string().contains("missing"), "{e}"),
        other => panic!("{other:?}"),
    }
    // Cut inside the entry's data.
    let bytes = z.finish();
    assert!(stream_all(&bytes[..60]).is_err());
}

#[test]
fn a_wrong_crc_is_detected_when_an_entry_is_read_to_its_end() {
    let mut z = Zip::new();
    z.add_with(
        "EinheitenWind.xml",
        &wind(&[&[("A", "1")]]),
        Opts { crc: Some(0xDEAD_BEEF), ..Opts::default() },
    );
    let bytes = z.finish();
    assert!(matches!(
        count(&Export::from_bytes(bytes.clone()).unwrap(), "EinheitenWind"),
        Err(Error::Checksum { .. })
    ));
    assert!(matches!(stream_all(&bytes), Err(Error::Checksum { .. })));
}

#[test]
fn a_data_descriptor_is_refused_in_a_stream() {
    let mut z = Zip::new();
    z.add_with("EinheitenWind.xml", &wind(&[]), Opts { flags: 0x08, ..Opts::default() });
    assert!(matches!(stream_all(&z.finish()), Err(Error::Unsupported { .. })));
}

// ── CRC is not authenticity ──────────────────────────────────────────────────────────────

#[test]
fn altered_data_with_a_recomputed_crc_reads_as_documented() {
    // Anyone can rewrite an entry and its CRC: it reads without error.
    let mut z = Zip::new();
    z.add("EinheitenWind.xml", &wind(&[&[("Nettonennleistung", "99999")]]));
    let export = Export::from_bytes(z.finish()).unwrap();
    assert_eq!(count(&export, "EinheitenWind").unwrap(), 1);
}

#[test]
fn no_public_name_claims_authenticity() {
    for file in ["src/lib.rs", "src/export.rs", "src/catalogue.rs", "src/xml/mod.rs", "src/error.rs"] {
        let text = std::fs::read_to_string(file).unwrap();
        for line in text.lines().filter(|l| l.trim_start().starts_with("pub fn")) {
            let lower = line.to_lowercase();
            for word in ["verif", "authentic", "signed", "trusted"] {
                assert!(!lower.contains(word), "{file}: {line}");
            }
        }
    }
}

// ── errors carry no values ───────────────────────────────────────────────────────────────

#[test]
fn an_error_inside_a_personal_field_shows_none_of_it() {
    let head = "<?xml version='1.0'?><Marktakteure><Marktakteur><MastrNummer>ABR912345678901</MastrNummer><Email>max.mustermann@";
    let mut data = utf16(head);
    data.extend([0x00, 0xD8]); // invalid UTF-16 after the first characters
    data.extend(utf16("example.org</Email></Marktakteur></Marktakteure>").split_off(2));
    let mut z = Zip::new();
    z.add("Marktakteure.xml", &data);
    let export = Export::from_bytes(z.finish()).unwrap();
    let err = export.records("Marktakteure").unwrap().find_map(Result::err).unwrap();
    let text = err.to_string();
    assert!(
        text.contains("Marktakteure.xml") && text.contains("record 0") && text.contains("Email"),
        "{text}"
    );
    for secret in ["max", "mustermann", "example", "ABR912345678901"] {
        assert!(!text.contains(secret), "{text}");
        assert!(!format!("{err:?}").contains(secret), "{err:?}");
    }
}

#[test]
fn a_value_that_does_not_parse_is_not_quoted() {
    let mut z = Zip::new();
    z.add("EinheitenWind.xml", &wind(&[&[("Inbetriebnahmedatum", "205-12-06")]]));
    let export = Export::from_bytes(z.finish()).unwrap();
    let record = export.records("EinheitenWind").unwrap().next().unwrap().unwrap();
    let err = record.parse::<mastr::Date>("Inbetriebnahmedatum").unwrap_err();
    let text = err.to_string();
    assert!(text.contains("Inbetriebnahmedatum") && text.contains("EinheitenWind.xml"), "{text}");
    assert!(!text.contains("205-12-06"), "{text}");
    assert!(!format!("{record:?}").contains("205-12-06"));
}

#[test]
fn control_characters_in_names_are_escaped() {
    let mut z = Zip::new();
    z.add("EinheitenWind.xml", &wind(&[]));
    z.add_with(
        "clean.xml",
        &wind(&[]),
        Opts { local_name: Some("x\u{1b}[31m\n.xml".into()), ..Opts::default() },
    );
    let bytes = z.finish();
    let mut stream = Export::stream(&bytes[..]);
    let err = loop {
        match stream.next_part() {
            Ok(Some(_)) => {}
            Ok(None) => panic!("accepted"),
            Err(e) => break e,
        }
    };
    let text = err.to_string();
    assert!(matches!(err, Error::Directory { .. }), "{err:?}");
    assert!(text.contains("\\u{1b}") && text.contains("\\n"), "{text}");
    assert!(!text.contains('\u{1b}') && !text.contains('\n'), "{text:?}");
}
