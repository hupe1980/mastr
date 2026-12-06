//! Typed records against the untyped reader: on the pinned sample, every kind, every field;
//! leniency, errors and `Reported` on hand-written records; the full export, ignored by
//! default (`MASTR_EXPORT=… cargo test --release --all-features --test typed -- --ignored`).
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use mastr::records::*;
use mastr::xml::{Record, RecordReader};
use mastr::{Code, Error, Export, Reason, ValueKind};

const SAMPLE: &str = "tests/fixtures/Gesamtdatenexport_20261205_26.2.sample.zip";

/// Calls `$m!(Type)` for every typed record.
macro_rules! each_kind {
    ($m:ident) => {
        $m!(EegBiomassPlant);
        $m!(EegGgdPlant);
        $m!(EegSolarPlant);
        $m!(EegStoragePlant);
        $m!(EegHydroPlant);
        $m!(EegWindPlant);
        $m!(GasStoragePlant);
        $m!(KwkPlant);
        $m!(PowerStoragePlant);
        $m!(BalancingArea);
        $m!(GridOperatorChange);
        $m!(BiomassUnit);
        $m!(GasProducerUnit);
        $m!(GasStorageUnit);
        $m!(GasConsumerUnit);
        $m!(Permit);
        $m!(GgdUnit);
        $m!(NuclearUnit);
        $m!(SolarUnit);
        $m!(PowerStorageUnit);
        $m!(PowerConsumerUnit);
        $m!(CombustionUnit);
        $m!(HydroUnit);
        $m!(WindUnit);
        $m!(UnitType);
        $m!(Retrofit);
        $m!(DeletedUnit);
        $m!(DeletedMarketActor);
        $m!(CatalogueCategory);
        $m!(CatalogueValue);
        $m!(Location);
        $m!(LocationType);
        $m!(MarketActor);
        $m!(MarketActorRole);
        $m!(MarketFunction);
        $m!(MarketRole);
        $m!(GridConnectionPoint);
        $m!(Grid);
    };
}

fn record(xml: &str) -> Record {
    RecordReader::new(xml.as_bytes()).next().unwrap().unwrap()
}

#[test]
fn every_kind_of_the_sample_has_a_type() {
    let export = Export::open(SAMPLE).unwrap();
    let mut kinds = Vec::new();
    macro_rules! push {
        ($t:ident) => {
            kinds.push(<$t as FromRecord>::KIND);
        };
    }
    each_kind!(push);
    kinds.sort_unstable();
    let names: Vec<&str> = export.kinds().iter().map(|k| k.name()).collect();
    assert_eq!(kinds, names);
}

#[test]
fn every_sample_record_types_without_unknown_fields() {
    let export = Export::open(SAMPLE).unwrap();
    macro_rules! check {
        ($t:ident) => {
            let (mut n, untyped) = (0, export.records(<$t>::KIND).unwrap().count());
            for unit in export.read::<$t>().unwrap() {
                let unit = unit.unwrap_or_else(|e| panic!("{}: {e}", stringify!($t)));
                assert!(unit.unknown_fields().is_empty(), "{}: {:?}", stringify!($t), unit.unknown_fields());
                n += 1;
            }
            assert_eq!(n, untyped, "{}", stringify!($t));
        };
    }
    each_kind!(check);
}

/// Every typed field, serialized, equals the untyped text of its wire name.
#[cfg(feature = "serde")]
#[test]
fn every_typed_field_equals_the_untyped_text() {
    use serde_json::Value;

    fn tokens(text: &str) -> Vec<&str> {
        text.split([',', ';', ' ']).map(str::trim).filter(|t| !t.is_empty()).collect()
    }
    fn same(typed: &Value, text: &str) -> bool {
        match typed {
            Value::String(s) => s == text,
            Value::Number(n) => n.to_string() == text,
            Value::Bool(b) => text == if *b { "1" } else { "0" },
            Value::Array(items) => {
                let t = tokens(text);
                t.len() == items.len() && items.iter().zip(t).all(|(i, t)| same(i, t))
            }
            _ => false,
        }
    }

    let export = Export::open(SAMPLE).unwrap();
    let mut fields = 0;
    macro_rules! compare {
        ($t:ident) => {
            for record in export.records(<$t>::KIND).unwrap() {
                let record = record.unwrap();
                let typed = serde_json::to_value(<$t>::from_record(&record).unwrap()).unwrap();
                let Value::Object(map) = typed else { panic!() };
                for (wire, value) in &map {
                    let text = record.get(wire).unwrap_or("");
                    let flagged = record.not_available(wire);
                    let ok = match value {
                        Value::Null => text.is_empty() || flagged,
                        Value::Array(a) if a.is_empty() => text.is_empty(),
                        v => !flagged && same(v, text),
                    };
                    assert!(ok, "{}.{wire}: record {}", <$t>::KIND, record.index());
                    fields += 1;
                }
                // Every written field is a struct field or a flag of one.
                for (wire, _) in record.iter() {
                    let stem = wire.strip_suffix("_nv").or_else(|| wire.strip_suffix("_Na")).unwrap_or(wire);
                    assert!(map.contains_key(stem), "{}.{wire} is not typed", <$t>::KIND);
                }
            }
        };
    }
    each_kind!(compare);
    assert!(fields > 250_000, "{fields}");
}

#[test]
fn codes_are_told_apart_from_ids_by_the_catalogue() {
    // Lokationtyp enumerates ids of Lokationstypen (1–4) that collide with low catalogue
    // ids; Hersteller has no enumeration and every value is a catalogue id.
    let location =
        record("<A><B><MastrNummer>SEL900000000001</MastrNummer><Lokationtyp>1</Lokationtyp></B></A>");
    let location = Location::from_record(&location).unwrap();
    let id: Option<u32> = location.lokationtyp;
    assert_eq!(id, Some(1));
    let wind = record(
        "<A><B><EinheitMastrNummer>SEE900000000001</EinheitMastrNummer><Hersteller>1586</Hersteller></B></A>",
    );
    let code: Option<Code> = WindUnit::from_record(&wind).unwrap().hersteller;
    assert_eq!(code, Some(Code(1586)));
}

#[test]
fn reported_is_three_states_whatever_the_order() {
    let unit = |fields: &str| {
        let r = record(&format!(
            "<A><B><EinheitMastrNummer>SEE900000000001</EinheitMastrNummer>{fields}</B></A>"
        ));
        SolarUnit::from_record(&r).unwrap().hausnummer
    };
    assert_eq!(
        unit("<Hausnummer>12a</Hausnummer><Hausnummer_nv>0</Hausnummer_nv>"),
        Reported::Value("12a".into())
    );
    assert_eq!(unit("<Hausnummer>12a</Hausnummer><Hausnummer_nv>1</Hausnummer_nv>"), Reported::NotAvailable);
    assert_eq!(unit("<Hausnummer_nv>1</Hausnummer_nv><Hausnummer>12a</Hausnummer>"), Reported::NotAvailable);
    assert_eq!(unit("<Hausnummer></Hausnummer>"), Reported::Missing);
    assert_eq!(unit(""), Reported::Missing);
    assert!(unit("<Hausnummer_nv>1</Hausnummer_nv>").is_not_available());
    assert_eq!(unit("<Hausnummer>7</Hausnummer>").value().map(String::as_str), Some("7"));
}

#[test]
fn lists_split_on_every_separator_the_export_uses() {
    let r = record(
        "<A><B><MastrNummer>SEL900000000001</MastrNummer>\
         <VerknuepfteEinheitenMaStRNummern>SEE900000000001, SEE900000000002;SEE900000000003</VerknuepfteEinheitenMaStRNummern></B></A>",
    );
    let location = Location::from_record(&r).unwrap();
    let numbers: Vec<String> =
        location.verknuepfte_einheiten_mastr_nummern.iter().map(|n| n.to_string()).collect();
    assert_eq!(numbers, ["SEE900000000001", "SEE900000000002", "SEE900000000003"]);
    let grid =
        record("<A><B><MastrNummer>SNB900000000001</MastrNummer><Bundesland>1405 1406</Bundesland></B></A>");
    assert_eq!(Grid::from_record(&grid).unwrap().bundesland, [Code(1405), Code(1406)]);
}

#[test]
fn an_unknown_field_is_named_and_the_record_still_types() {
    let r = record(
        "<A><B><EinheitMastrNummer>SEE900000000001</EinheitMastrNummer><Neu>geheim</Neu>\
         <Bruttoleistung>9.5</Bruttoleistung><Neuer>geheim</Neuer></B></A>",
    );
    let unit = SolarUnit::from_record(&r).unwrap();
    assert_eq!(unit.unknown_fields(), ["Neu", "Neuer"]);
    assert_eq!(unit.bruttoleistung.unwrap().to_string(), "9.5");
    let debug = format!("{unit:?}");
    assert!(debug.contains("bruttoleistung") && debug.contains("Neu"), "{debug}");
    assert!(!debug.contains("9.5") && !debug.contains("geheim") && !debug.contains("SEE9"), "{debug}");
}

#[test]
fn errors_name_the_field_and_never_the_value() {
    let bad = record(
        "<A><B><EinheitMastrNummer>SEE900000000001</EinheitMastrNummer><Bruttoleistung>GEHEIM-42</Bruttoleistung></B></A>",
    );
    let e = SolarUnit::from_record(&bad).unwrap_err();
    let (text, debug) = (e.to_string(), format!("{e:?}"));
    assert!(
        text.contains("Bruttoleistung") && !text.contains("GEHEIM") && !debug.contains("GEHEIM"),
        "{text}"
    );
    assert!(matches!(&e, Error::Field { source, .. } if source.kind() == ValueKind::Decimal));

    let flag = record(
        "<A><B><EinheitMastrNummer>SEE900000000001</EinheitMastrNummer><Hausnummer_nv>2</Hausnummer_nv></B></A>",
    );
    let e = SolarUnit::from_record(&flag).unwrap_err();
    assert!(matches!(&e, Error::Field { source, .. } if source.kind() == ValueKind::Flag), "{e}");

    let keyless = record("<A><B><Bruttoleistung>9.5</Bruttoleistung></B></A>");
    let e = SolarUnit::from_record(&keyless).unwrap_err();
    assert!(e.to_string().contains("EinheitMastrNummer"), "{e}");
    assert!(matches!(&e, Error::Field { source, .. } if source.reason() == Reason::Missing), "{e}");
}

#[test]
fn a_part_of_another_kind_is_refused() {
    let export = Export::open(SAMPLE).unwrap();
    let part = &export.parts("EinheitenWind").unwrap()[0];
    assert!(part.read::<WindUnit>().is_ok());
    let e = part.read::<SolarUnit>().unwrap_err();
    assert!(matches!(e, Error::WrongKind { expected: "EinheitenSolar", .. }), "{e}");
}

#[test]
fn a_split_kind_reads_typed_in_order_and_from_a_stream() {
    let export = Export::open(SAMPLE).unwrap();
    let typed: Vec<_> =
        export.read::<SolarUnit>().unwrap().map(|u| u.unwrap().einheit_mastr_nummer).collect();
    let untyped: Vec<_> = export
        .records("EinheitenSolar")
        .unwrap()
        .map(|r| r.unwrap().get("EinheitMastrNummer").unwrap().to_string())
        .collect();
    assert_eq!(typed.iter().map(|n| n.to_string()).collect::<Vec<_>>(), untyped);

    let mut stream = Export::stream(std::fs::File::open(SAMPLE).unwrap());
    let mut streamed = Vec::new();
    while let Some(part) = stream.next_part().unwrap() {
        if part.kind() == SolarUnit::KIND {
            streamed.extend(part.read::<SolarUnit>().unwrap().map(|u| u.unwrap().einheit_mastr_nummer));
        }
    }
    // A stream yields parts in archive order; the same records arrive.
    streamed.sort_by_key(|n| n.to_string());
    let mut sorted = typed.clone();
    sorted.sort_by_key(|n| n.to_string());
    assert_eq!(streamed, sorted);
}

/// SC-001: every record of a full export types, with zero unknown fields.
#[test]
#[ignore = "needs a full export in MASTR_EXPORT"]
fn the_full_export_types() {
    let path = std::env::var("MASTR_EXPORT").expect("MASTR_EXPORT");
    let export = Export::open(path).unwrap();
    let started = std::time::Instant::now();
    let parts: Vec<&mastr::Part> = export.kinds().iter().flat_map(|k| k.parts()).collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let total = std::sync::atomic::AtomicU64::new(0);
    std::thread::scope(|s| {
        for _ in 0..std::thread::available_parallelism().map_or(4, |n| n.get()) {
            s.spawn(|| {
                while let Some(part) = parts.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                    let mut n = 0;
                    macro_rules! typed {
                        ($t:ident) => {
                            if part.kind() == <$t>::KIND {
                                for unit in part.read::<$t>().unwrap() {
                                    let unit = unit.unwrap_or_else(|e| panic!("{e}"));
                                    assert!(
                                        unit.unknown_fields().is_empty(),
                                        "{}: {:?}",
                                        part.file_name(),
                                        unit.unknown_fields()
                                    );
                                    n += 1;
                                }
                            }
                        };
                    }
                    each_kind!(typed);
                    assert!(n > 0, "{} not typed", part.file_name());
                    total.fetch_add(n, std::sync::atomic::Ordering::Relaxed);
                }
            });
        }
    });
    let total = total.into_inner();
    eprintln!("{total} records typed in {:.1?}", started.elapsed());
    assert_eq!(total, 42_595_275);
}

#[test]
fn last_updated_reads_either_spelling() {
    let export = Export::open(SAMPLE).unwrap();
    let record = export.records("Marktakteure").unwrap().next().unwrap().unwrap();
    let wire: Option<mastr::DateTime> = record.parse("DatumLetzeAktualisierung").unwrap();
    assert!(wire.is_some());
    assert_eq!(MarketActor::from_record(&record).unwrap().last_updated(), wire);
    let deleted = export.read::<DeletedMarketActor>().unwrap().next().unwrap().unwrap();
    assert!(deleted.last_updated().is_some(), "a timestamp the schema calls a string");
    let category = export.read::<CatalogueCategory>().unwrap().next().unwrap().unwrap();
    assert_eq!(category.last_updated(), None);
}
