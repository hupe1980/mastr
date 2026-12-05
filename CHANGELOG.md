# Changelog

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
