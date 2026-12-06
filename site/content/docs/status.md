+++
title = "Status"
description = "What mastr supports, how it is verified against the real export, and what it does not do."
weight = 70
+++

## Status

**Experimental.** mastr reads every record of the full export, and the API may still
change before 1.0. Breaking changes are listed in the
[changelog](https://github.com/hupe1980/mastr/blob/main/CHANGELOG.md).

## Supported

| Area | Support |
|---|---|
| Archive | ZIP and ZIP64; stored and deflated entries; random access from a file, a directory or memory; forward-only from any reader with the directory checked at the end |
| Export | all 38 kinds of release 26.2; parts found, ordered and joined; the file name's date and release |
| XML | UTF-16LE with a byte-order mark, and UTF-8; the export's flat shape; predefined entities, numeric references, comments, CDATA |
| Records | fields in file order; absent, empty, value and "not available" (`_nv`, `_Na`) told apart; reusable buffers |
| Values | `MastrNumber` with object type, role and check digit; `Decimal`; `Date`; `DateTime` with 100 ns ticks; `Code`; `ExportName` |
| Catalogue | all categories and values, label and category per code |
| Features | `std` (default), `serde`; without `std`: `no_std`, no allocation, no dependencies |
| Platforms | Rust 1.85 or newer; CI builds the value types for a bare-metal Cortex-M target |

## Verified against the real export

The export of 5 December 2026 is the reference:

- **Every record reads.** All 42,595,275 records of all 38 kinds, from the file, from the
  unpacked directory and through a pipe, with identical counts and the archive's directory
  verified.
- **Every value round-trips.** A pinned sample of every kind (in the repository, under
  `tests/fixtures/`) checks that every MaStR number, decimal, date and timestamp displays
  exactly as written, and that every code field resolves in the catalogue.
- **Independent counts.** The per-kind record counts match
  [open-MaStR](https://github.com/OpenEnergyPlatform/open-MaStR)'s, run as a separate
  program on the same file.
- **Measured format.** Field sizes, list separators, key prefixes and roles of the whole
  export are recorded in `tests/fixtures/survey-20261205-26.2.json`, and the limits and
  value types are set from them.

## Not included

- **Downloading.** The library does no network I/O. Use `curl` or any HTTP client, one
  connection at a time.
- **The register's web API** (SOAP) for single queries is not covered.
- **Schema validation.** The export's XSD files describe less than the data contain
  (`xs:float` for ten-digit decimals, prefixes the documentation lacks), so mastr follows
  the data instead.
- **Typed records.** A record is a list of named text fields, typed on demand with
  `parse`; there are no structs per kind.
