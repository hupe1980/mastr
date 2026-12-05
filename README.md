# mastr

The Bundesnetzagentur's Marktstammdatenregister (MaStR) for Rust: the register of every
power and gas generation unit, storage, large consumer and market actor in Germany. The
goal is a typed, streaming reader for the public full export (Gesamtdatenexport) and,
later, a read-only client for the MaStR web services, for grid operators, direct
marketers, project developers and anyone who works with the register's data.

This first release holds one rule, the export's file name (Gesamtdatenexport
documentation, revision 26.2.1, section 3.2):

```rust
use mastr::parse_export_name;

let name = parse_export_name("Gesamtdatenexport_20230705_V2.0.0.zip").unwrap();
assert_eq!((name.year, name.month, name.day), (2023, 7, 5));
assert_eq!((name.major, name.minor, name.patch), (2, 0, 0));
```

The register's data are published by the Bundesnetzagentur; whoever republishes them
follows its terms of use. This crate only reads them.

Dual-licensed under MIT or Apache-2.0.
