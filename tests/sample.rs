//! The pinned sample of the 2026-12-05 export, end to end: every kind, three ways in, every
//! value type, the catalogue. See `tests/fixtures/NOTICE` for its source and licence.
#![allow(clippy::unwrap_used, clippy::panic)]

use mastr::xml::Record;
use mastr::{Code, Date, DateTime, Decimal, Export, MastrNumber};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;

const SAMPLE: &str = "tests/fixtures/Gesamtdatenexport_20261205_26.2.sample.zip";

type Kinds = BTreeMap<String, Vec<Vec<(String, String)>>>;

fn rows(records: impl Iterator<Item = mastr::Result<Record>>) -> Vec<Vec<(String, String)>> {
    records.map(|r| r.unwrap().iter().map(|(k, v)| (k.into(), v.into())).collect()).collect()
}

fn all(export: &Export) -> Kinds {
    export.kinds().iter().map(|k| (k.name().to_string(), rows(export.records(k.name()).unwrap()))).collect()
}

#[test]
fn the_sample_is_the_one_recorded() {
    // A changed fixture fails here, naming it, before anything else is believed.
    let bytes = std::fs::read(SAMPLE).unwrap();
    let digest: String = Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect();
    let recorded = std::fs::read_to_string("tests/fixtures/SOURCE.sha256").unwrap();
    let line = recorded.lines().find(|l| l.ends_with(".sample.zip")).unwrap();
    assert!(line.starts_with(&digest), "{SAMPLE} differs from tests/fixtures/SOURCE.sha256");
}

#[test]
fn every_kind_reads_the_same_three_ways() {
    let export = Export::open(SAMPLE).unwrap();
    assert_eq!(export.kinds().len(), 38);
    assert_eq!(export.ignored(), ["NOTICE"]);
    let from_zip = all(&export);
    assert!(from_zip.values().all(|r| !r.is_empty()));

    let dir = std::env::temp_dir().join(format!("mastr-sample-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut stream = Export::stream(std::fs::File::open(SAMPLE).unwrap());
    let mut from_stream = Kinds::new();
    while let Some(part) = stream.next_part().unwrap() {
        let kind = part.kind().to_string();
        let records = rows(part.records());
        from_stream.entry(kind).or_default().extend(records);
    }
    assert_eq!(from_stream, from_zip);
    assert_eq!(stream.ignored(), ["NOTICE"]);

    // Unpacked into a directory.
    unzip(SAMPLE, &dir);
    let from_dir = all(&Export::open(&dir).unwrap());
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(from_dir, from_zip);
}

/// Unpacks the sample: each entry inflated straight from its local header, independently
/// of the crate's archive reader.
fn unzip(zip: &str, dir: &std::path::Path) {
    let bytes = std::fs::read(zip).unwrap();
    let mut at = 0;
    while bytes[at..at + 4] == 0x0403_4b50u32.to_le_bytes() {
        let u16_at = |i: usize| u16::from_le_bytes([bytes[at + i], bytes[at + i + 1]]) as usize;
        let u32_at = |i: usize| u32::from_le_bytes(bytes[at + i..at + i + 4].try_into().unwrap()) as usize;
        let (method, csize, name_len, extra_len) = (u16_at(8), u32_at(18), u16_at(26), u16_at(28));
        let name = std::str::from_utf8(&bytes[at + 30..at + 30 + name_len]).unwrap().to_string();
        let data = &bytes[at + 30 + name_len + extra_len..at + 30 + name_len + extra_len + csize];
        let mut out = Vec::new();
        if method == 8 {
            flate2::read::DeflateDecoder::new(data).read_to_end(&mut out).unwrap();
        } else {
            out.extend_from_slice(data);
        }
        std::fs::write(dir.join(&name), out).unwrap();
        at += 30 + name_len + extra_len + csize;
    }
}

#[test]
fn a_split_kind_reads_in_order() {
    let export = Export::open(SAMPLE).unwrap();
    let parts = export.parts("EinheitenSolar").unwrap();
    assert_eq!(parts.iter().map(|p| p.number()).collect::<Vec<_>>(), [Some(1), Some(2)]);
    assert_eq!(export.records("EinheitenSolar").unwrap().count(), 300);
}

#[test]
fn the_name_and_the_attribution() {
    let export = Export::open(SAMPLE).unwrap();
    // The sample's name is not an export's name.
    assert!(export.name().is_none());
    assert!(export.attribution().contains("Bundesnetzagentur"));
    assert!(export.attribution().contains("dl-de/by-2-0"));
}

/// Values that round-trip: every one that parses displays as its text, unless its text is
/// not canonical (leading zeros, as in postcodes and house numbers, are not decimals).
#[test]
fn every_value_round_trips() {
    let export = Export::open(SAMPLE).unwrap();
    let (mut numbers, mut decimals, mut dates, mut stamps) = (0, 0, 0, 0);
    for kind in export.kinds() {
        for record in export.records(kind.name()).unwrap() {
            let record = record.unwrap();
            for (name, value) in record.iter() {
                if name.to_ascii_lowercase().contains("mastrnummer") {
                    for token in value.split([',', ';', ' ']).map(str::trim).filter(|t| !t.is_empty()) {
                        let n: MastrNumber =
                            token.parse().unwrap_or_else(|e| panic!("{}.{name}: {e}", kind.name()));
                        assert_eq!(n.to_string(), token);
                        numbers += 1;
                    }
                }
                if let Ok(d) = value.parse::<Decimal>() {
                    let canonical = !(value.starts_with('0') && value.len() > 1 && !value.starts_with("0."));
                    if canonical {
                        assert_eq!(d.to_string(), value, "{}.{name}", kind.name());
                        decimals += 1;
                    }
                }
                if value.len() == 10 && shaped(value, "9999-99-99") {
                    let d: Date = value.parse().unwrap_or_else(|e| panic!("{}.{name}: {e}", kind.name()));
                    assert_eq!(d.to_string(), value);
                    dates += 1;
                }
                if is_timestamp_shaped(value) {
                    let t: DateTime = value.parse().unwrap_or_else(|e| panic!("{}.{name}: {e}", kind.name()));
                    assert_eq!(t.to_string(), value);
                    stamps += 1;
                }
            }
        }
    }
    assert!(
        numbers > 1000 && decimals > 1000 && dates > 1000 && stamps > 1000,
        "{numbers} {decimals} {dates} {stamps}"
    );
}

/// Whether `value` has the form of `pattern`, where `9` stands for any digit.
fn shaped(value: &str, pattern: &str) -> bool {
    value.len() == pattern.len()
        && value
            .bytes()
            .zip(pattern.bytes())
            .all(|(v, p)| if p == b'9' { v.is_ascii_digit() } else { v == p })
}

fn is_timestamp_shaped(value: &str) -> bool {
    value.get(..19).is_some_and(|head| shaped(head, "9999-99-99T99:99:99"))
}

#[test]
fn every_role_suffixed_key_parses() {
    let export = Export::open(SAMPLE).unwrap();
    let mut roles = BTreeSet::new();
    for record in export.records("MarktakteureUndRollen").unwrap() {
        // `MastrNummer` is the actor in a role; `MarktakteurMastrNummer` the actor alone.
        let record = record.unwrap();
        let n: MastrNumber = record.parse("MastrNummer").unwrap().unwrap();
        let actor: MastrNumber = record.parse("MarktakteurMastrNummer").unwrap().unwrap();
        assert_eq!(n.without_role(), actor);
        roles.insert(n.role().unwrap().to_string());
        assert!(n.object().is_some());
    }
    assert!(roles.len() >= 2, "{roles:?}");
}

#[test]
fn the_catalogue_resolves_every_code() {
    let export = Export::open(SAMPLE).unwrap();
    let catalogue = export.catalogue().unwrap();
    assert_eq!(catalogue.len(), 1741);
    assert_eq!(catalogue.categories().count(), 124);
    assert_eq!(catalogue.label(Code(699)), Some("Süd"));
    assert_eq!(catalogue.category(Code(699)), Some("Solarausrichtung"));
    let angles: Vec<u32> = catalogue.values("Solarneigungswinkel").map(|(c, _)| c.get()).collect();
    assert!([806, 807, 808, 809, 810, 811, 3179].iter().all(|c| angles.contains(c)), "{angles:?}");
    assert!(catalogue.label(Code(806)).unwrap().ends_with(' '), "labels keep their trailing space");
    assert_eq!(catalogue.label(Code(4_000_000)), None);

    // Fields that hold codes: every value resolves, and within one kind all to one category.
    // (One name can use different categories in different kinds: `Bundesland` is
    // "Bundesland" for market actors and "BundeslaenderEinheiten" for units and grids.)
    for field in [
        "EinheitBetriebsstatus",
        "Land",
        "Bundesland",
        "Energietraeger",
        "Hauptausrichtung",
        "Rechtsform",
        "Spannungsebene",
    ] {
        let mut n = 0;
        for kind in export.kinds() {
            let mut categories = BTreeSet::new();
            for record in export.records(kind.name()).unwrap() {
                // Some code fields hold lists (`Netze.Bundesland`: "1401 1402").
                let record = record.unwrap();
                for token in record.get(field).unwrap_or("").split([',', ';', ' ']).filter(|t| !t.is_empty())
                {
                    let code: Code = token.parse().unwrap();
                    let category =
                        catalogue.category(code).unwrap_or_else(|| panic!("{field} = {code} unknown"));
                    categories.insert(category.to_string());
                    n += 1;
                }
            }
            assert!(categories.len() <= 1, "{}.{field}: {categories:?}", kind.name());
        }
        assert!(n > 0, "{field} never occurs");
    }
}

#[test]
fn not_available_flags_are_their_own_state() {
    let export = Export::open(SAMPLE).unwrap();
    let mut flagged = 0;
    for record in export.records("EinheitenWind").unwrap() {
        let record = record.unwrap();
        for (name, value) in record.iter() {
            if let Some(field) = name.strip_suffix("_nv") {
                assert_eq!(record.not_available(field), value == "1");
                flagged += usize::from(value == "1");
            }
        }
    }
    assert!(flagged > 0);
}
