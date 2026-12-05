# mastr

The Bundesnetzagentur's Marktstammdatenregister (MaStR) for Rust: the register of every
power and gas generation unit, storage, large consumer and market actor in Germany. The
goal is a typed, streaming reader for the public full export (Gesamtdatenexport) and,
later, a read-only client for the MaStR web services, for grid operators, direct
marketers, project developers and anyone who works with the register's data.

This release holds one rule, the export's file name, in the form the download server
publishes (`…_26.2.zip`) and the form of the Gesamtdatenexport documentation's examples
(`…_V2.0.0.zip`, revision 26.2.1, section 3.2):

```rust
use mastr::parse_export_name;

let name = parse_export_name("Gesamtdatenexport_20261205_26.2.zip").unwrap();
assert_eq!((name.year, name.month, name.day), (2026, 12, 5));
assert_eq!((name.major, name.minor, name.patch), (26, 2, None));
```

The register's data are published by the Bundesnetzagentur under the Datenlizenz
Deutschland – Namensnennung – Version 2.0 (dl-de/by-2-0,
<https://www.govdata.de/dl-de/by-2-0>), downloadable at
<https://www.marktstammdatenregister.de/MaStR/Datendownload>. Whoever republishes them
names the source as that licence requires. This crate only reads them.

Dual-licensed under MIT or Apache-2.0.
