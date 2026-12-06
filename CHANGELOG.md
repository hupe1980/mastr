# Changelog

## 0.1.0 (2026-12-06)

The reader. A hard cut from 0.0.x: the crate now reads the whole export.

- `Export`: open the zip as downloaded, the directory it was unpacked into, or bytes in
  memory; find the 38 kinds and their numbered parts; read any kind's records, its parts
  in parallel. `Export::stream` reads forward-only from any `Read` and ends `Ok` only after
  the archive's directory matched every entry.
- `xml::RecordReader` and `Record`: strict, streaming UTF-16 XML reader for one file;
  fields in file order, `get`, `parse`, `not_available`; `Limits` on every
  input-controlled quantity.
- Value types: `MastrNumber` (object type, role suffix, check digit), `Decimal`, `Date`,
  `DateTime`, `Code`; `no_std` without the default `std` feature.
- `Catalogue`: every code's label and category from the export's own catalogue.
- Errors carry the entry, record and field, never a field value.
- Own zip reader (ZIP64, checked sizes and CRCs); the only runtime dependency is `flate2`
  with `zlib-rs`. MSRV 1.85.
- Examples: `count` (every kind, on all cores or through a pipe) and `csv` (one kind as
  CSV).
- Documentation site at <https://hupe1980.github.io/mastr/>.

## 0.0.2 (2026-12-06)

- **Breaking:** `parse_export_name` reads the name the download server publishes,
  `Gesamtdatenexport_<YYYYMMDD>_<major>.<minor>.zip` (e.g. `…_20261205_26.2.zip`). 0.0.1
  accepted only the documentation's example form (`…_V1.0.0.zip`) and refused every real
  export. Both forms are read now; a mix is refused. `ExportName::patch` is an
  `Option<u16>`: `None` for a published name.
- README: the data licence (dl-de/by-2-0) and the download page.

## 0.0.1 (2026-12-05)

- `parse_export_name`: the full export's file name, date and version (Gesamtdatenexport
  documentation, revision 26.2.1, section 3.2).
