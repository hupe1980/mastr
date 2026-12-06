+++
title = "Getting started"
description = "Install mastr, download the full export, and read your first records in five minutes."
weight = 20
+++

## Install

mastr needs Rust 1.85 or newer.

```sh
cargo add mastr
```

## Download an export

Download today's file from the
[Datendownload page](https://www.marktstammdatenregister.de/MaStR/Datendownload). Its name
is `Gesamtdatenexport_<YYYYMMDD>_<release>.zip`. Use one connection; `-C -` resumes an
interrupted download:

```sh
curl -C - -O https://download.marktstammdatenregister.de/Gesamtdatenexport_20261205_26.2.zip
```

The Bundesnetzagentur blocks download managers and parallel requests, so do not use them.
You do not need to unpack the file.

## Count every record

The repository's `count` example reads every kind on all cores:

```sh
cargo run --release --example count -- Gesamtdatenexport_20261205_26.2.zip
```

```text
AnlagenEegBiomasse                                        15729
…
EinheitenSolar                                          6729103
…
total                                                  42595275
```

Add a kind's name to count only that kind, or `--json` for one JSON object.

## Read one kind

`Export::open` reads the zip's directory and nothing else. `read` reads one kind across all
of its parts, in order, as its typed struct:

```rust
use mastr::records::WindUnit;

fn main() -> mastr::Result<()> {
    let export = mastr::Export::open("Gesamtdatenexport_20261205_26.2.zip")?;
    let catalogue = export.catalogue()?;
    for unit in export.read::<WindUnit>()? {
        let unit = unit?;
        let state = unit.bundesland.and_then(|code| catalogue.label(code)); // Some("Hessen")
        println!("{} {:?} kW {state:?}", unit.einheit_mastr_nummer, unit.nettonennleistung);
    }
    Ok(())
}
```

Each kind has a struct (`SolarUnit`, `MarketActor`, `Location`, …), and each field is the
wire name in snake case, so `Nettonennleistung` is `nettonennleistung`. Search the
[API reference](https://docs.rs/mastr/latest/mastr/records/) by either name.
[Typed records](@/docs/typed-records.md) lists the 38 types and how fields are typed.

## Untyped records

A `Record` is a record's fields as text, in file order. It reads every release of the
export, including fields this version of mastr does not know. `get` returns `None` when a
field is absent and `Some("")` when it is empty; `parse` turns a field into a value type and
names the field when it fails:

```rust
use mastr::Decimal;

for record in export.records("EinheitenWind")? {
    let record = record?;
    let kw: Option<Decimal> = record.parse("Nettonennleistung")?;
    for (name, text) in record.iter() {
        // every field, as written
    }
}
```

[Values](@/docs/values.md) explains each value type and why none of them is a float.

## To CSV

The `csv` example writes one kind as CSV, for DuckDB, pandas or a spreadsheet. Every field
of the kind becomes a column, the `_nv` flags included; codes stay codes. The largest
kind, `EinheitenSolar`, becomes 6.7 million rows and 2.1 GB of CSV in under two minutes,
with 4 MB of memory.

```sh
cargo run --release --example csv -- Gesamtdatenexport_20261205_26.2.zip EinheitenWind > wind.csv
```

## Other ways in

| Call | Reads from | Use it for |
|---|---|---|
| `Export::open(path)` | the zip, or the directory it was unpacked into | random access to any kind; parts in parallel |
| `Export::stream(reader)` | any `std::io::Read`: a pipe, a download in progress | one pass over everything without a file on disk |
| `xml::RecordReader::new(reader)` | one XML file of the export | a single file you already have |

[Reading at scale](@/docs/reading-at-scale.md) shows all three, with numbers.

## Value types only

Without the default `std` feature the crate is only the value types (`MastrNumber`,
`Decimal`, `Date`, `DateTime`, `Code`, `ExportName`): `no_std`, no allocation, no
dependencies. Use it to parse MaStR keys in a service that never sees the export.

```sh
cargo add mastr --no-default-features
```

The `serde` feature adds `Serialize` and `Deserialize` for the value types and `Serialize`
for `Record`, as a map in file order.
