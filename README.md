# mastr

**Read the German Marktstammdatenregister in Rust.** `mastr` reads the Bundesnetzagentur's
full export (*Gesamtdatenexport*) of every power and gas unit, storage, grid and market
actor in Germany: the 3.3 GB zip as published, as a stream, in constant memory, with exact
value types.

[![crates.io](https://img.shields.io/crates/v/mastr.svg)](https://crates.io/crates/mastr)
[![docs.rs](https://img.shields.io/docsrs/mastr)](https://docs.rs/mastr)
[![CI](https://github.com/hupe1980/mastr/actions/workflows/ci.yml/badge.svg)](https://github.com/hupe1980/mastr/actions/workflows/ci.yml)
[![MSRV 1.85](https://img.shields.io/badge/MSRV-1.85-blue)](https://github.com/hupe1980/mastr/blob/main/Cargo.toml)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue)](#license)

**Status:** experimental. The reader works on the full export; the API may still change
before 1.0.

**[Documentation](https://hupe1980.github.io/mastr/) · [What is the MaStR?](https://hupe1980.github.io/mastr/docs/what-is-the-mastr/) · [API reference](https://docs.rs/mastr)**

```rust
let export = mastr::Export::open("Gesamtdatenexport_20261205_26.2.zip")?;
for record in export.records("EinheitenWind")? {
    let record = record?;
    println!("{:?} {:?}", record.get("EinheitMastrNummer"), record.get("Nettonennleistung"));
}
```

No unpacking, no database, no knowledge needed that the files are UTF-16, written on one
line and split into numbered parts of 100 000 records.

## Install

```sh
cargo add mastr                                   # the reader
cargo add mastr --no-default-features             # value types only: no_std, no alloc
```

## Three ways in

| | From | Reads |
|---|---|---|
| `Export::open(path)` | the zip as downloaded, or the directory it was unpacked into | any kind; each `Part` opens its own reader, so parts read in parallel |
| `Export::stream(reader)` | any `std::io::Read`: a pipe, a download in progress | every part in archive order; at the end the archive's directory is checked against every entry |
| `xml::RecordReader::new(reader)` | one XML file of the export | its records |

```sh
cargo run --release --example count -- Gesamtdatenexport_20261205_26.2.zip      # all cores
curl -s https://download.marktstammdatenregister.de/Gesamtdatenexport_20261205_26.2.zip \
  | cargo run --release --example count -- -                                       # a pipe
cargo run --release --example csv -- Gesamtdatenexport_20261205_26.2.zip EinheitenWind > wind.csv
```

The 2026-12-05 export (42.6 million records in 38 kinds, 68 GB of XML) on a 14-core
Apple M4 Pro: 15 s from the file on all cores with 10 MB peak memory; 2 min 11 s through a
pipe on one core with 4 MB.

## Exact values

The register's fields are text. The value types parse what it actually writes, not what its
schemas claim:

| Type | Reads | Why it matters |
|---|---|---|
| `MastrNumber` | `SEE912345678901`, `SNB982046657236UN` | the role suffix of market actors' keys; the object type from the prefix; the EAN check digit reported, never enforced (real keys fail it) |
| `Decimal` | `2935.600` | the schemas say `xs:float`, the data have up to ten significant digits; `2935.600` stays `2935.600` |
| `Date`, `DateTime` | `2022-04-05T15:55:51.4288364` | seven fractional digits kept, no time zone invented |
| `Code` | `699` | resolved through the export's own catalogue: `Süd` |

```rust
use mastr::{Decimal, MastrNumber};

let catalogue = export.catalogue()?;
for record in export.records("EinheitenSolar")? {
    let record = record?;
    let unit: Option<MastrNumber> = record.parse("EinheitMastrNummer")?;
    let power: Option<Decimal> = record.parse("Nettonennleistung")?;
    let facing = record.parse("Hauptausrichtung")?.and_then(|code| catalogue.label(code));
}
```

A field can be absent (`get` returns `None`), empty (`Some("")`), text, or flagged "not
available" by the register (`record.not_available("Nettonennleistung")`): four states, all
distinguishable.

## Hostile input

The export comes from a third party over the internet and is not signed. `mastr`:

- limits every quantity the input controls (entry size, entry count, field size, fields per
  record, name length; see `Limits`), and its memory does not grow with the input;
- reads only the export's flat XML: no DTD, no entities beyond the five predefined, no
  attributes, no element inside a field; malformed UTF-16 is an error at its byte offset,
  never a replacement character;
- refuses encrypted, overlapping or oddly compressed zip entries, and checks every entry's
  CRC-32 and size; a stream ends `Ok` only after the archive's directory has matched every
  entry;
- never puts a field value into an error or `Debug` output: records hold personal data.

CRC-32 detects corruption, not tampering: no reader can tell a forged export from a real
one. Every parser has a fuzz target; the XML parser is checked against quick-xml, and the
whole export's record counts against [open-MaStR](https://github.com/OpenEnergyPlatform/open-MaStR).

## Features

| Feature | Default | Adds |
|---|---|---|
| `std` | yes | the record reader, `Export`, `Catalogue`; depends on `flate2` (inflate in safe Rust via `zlib-rs`) |
| `serde` | no | `Serialize`/`Deserialize` for the value types, `Serialize` for `Record` (a map in file order) |

Without `std` the crate is the value types alone: `no_std`, no allocation, no dependencies.

## The data's licence

The register's data are published by the Bundesnetzagentur under the Datenlizenz
Deutschland – Namensnennung – Version 2.0 (dl-de/by-2-0,
<https://www.govdata.de/dl-de/by-2-0>), downloadable at
<https://www.marktstammdatenregister.de/MaStR/Datendownload>. Whoever republishes them must
name the source; `Export::attribution()` returns the text. Download one file at a time:
the Bundesnetzagentur blocks download managers and parallel requests.

## License

The code is dual-licensed under MIT or Apache-2.0, at your option.
