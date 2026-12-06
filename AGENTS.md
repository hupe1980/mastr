# AGENTS.md

Guidance for coding agents (and people) working on `mastr`.

## What this is

A Rust reader for the Bundesnetzagentur's Marktstammdatenregister full export
(*Gesamtdatenexport*): a 3.3 GB zip of UTF-16 XML, read as a stream with bounded memory. One
published crate at the repository root; `xtask/` holds maintainer tools; `fuzz/` is a
separate cargo-fuzz crate.

| Path | What |
|---|---|
| `src/number.rs`, `decimal.rs`, `date.rs`, `code.rs`, `name.rs` | Value types: `no_std`, no allocation |
| `src/xml/` | UTF-16 decoder and the strict flat XML parser (`RecordReader`, `Record`, `Limits`) |
| `src/archive/` | Zip reader: central directory, ZIP64, checked entries, forward-only stream |
| `src/export.rs`, `src/catalogue.rs` | `Export`, `Kind`, `Part`, `Stream`, `Catalogue` |
| `src/records/` | Typed records: `FromRecord`, `Reported`; `generated.rs` is written by `just codegen`, never by hand |
| `tests/hostile.rs` | Hostile archives and documents: limits, strict shape, checksums, redaction |
| `tests/oracle.rs` | The parser against quick-xml on generated documents |
| `tests/sample.rs` | The pinned real sample, end to end |
| `tests/typed.rs` | Typed records against the untyped reader; the full export with `--ignored` |
| `tests/fixtures/` | The sample zip, its `NOTICE`, `SOURCE.sha256`, the survey JSON |
| `oracle/` | open-MaStR (AGPL-3.0) as a separate process, for `just oracle` |
| `site/` | The documentation site (Zola): landing page, docs, `llms.txt` |

## Commands

```sh
just doctor      # missing tools, with install commands
just test        # all tests
just lint        # fmt, clippy, rustdoc, all with warnings denied
just ci          # everything CI runs: test, lint, no-std, deny, msrv
just fuzz 60     # each fuzz target for 60 s (nightly)
just count       # count a full export, from the file and through a pipe
just survey      # regenerate tests/fixtures/survey-*.json from a full export
just codegen     # regenerate src/records/generated.rs from the XSDs and the survey
just sample      # regenerate the pinned sample from a full export
just oracle      # per-kind counts against open-MaStR
just site        # the documentation site, with live reload
```

A full export is not in the repository. Download one with one connection (`curl -C - -O`:
the Bundesnetzagentur blocks download managers and parallel requests) and point
`MASTR_EXPORT` at it, or save it as `export/Gesamtdatenexport.zip` (ignored by git). The
XSDs for `just codegen` come from the documentation zip on the same download page: point
`MASTR_XSD` at them, or unpack them to `export/xsd-26.2`.

## Rules

1. **Real data win.** Every format rule comes from the published export or its
   documentation, cited by revision and section. When they disagree, the export wins; write
   down the difference with an example.
2. **Hostile input is normal.** Every input-controlled quantity has a limit; no panic on any
   input (`unwrap`, `expect`, indexing and `panic!` are linted outside tests); every parser has
   a fuzz target.
3. **No field value in an error, a log line or `Debug` output.** Records hold personal data.
4. **No network I/O in the library.** Downloading belongs to the CLI.
5. **No stack vocabulary in the crate.** It knows the register, not its consumers.
6. **Dependencies are a cost.** The library depends on `flate2` (with `zlib-rs`) and,
   optionally, `serde`. `cargo deny` refuses any AGPL or GPL crate. open-MaStR is never a
   dependency.
7. Published text (code comments, README, the site) stands on its own: it never cites
   local working notes, their file paths or their identifiers.
8. MSRV is 1.85. Before release a breaking change is a hard cut with a CHANGELOG entry.

## Do not touch

- `tests/fixtures/` by hand: regenerate with `just sample` and `just survey`, and commit the
  zip, `NOTICE`, `SOURCE.sha256` and the survey together.
- `src/records/generated.rs` by hand: run `just codegen` (after `just survey` when the export
  changed) and commit the survey and the module together.
- `.github/workflows/release.yml` (trusted publishing).
- Paths listed in `.gitignore` as local working notes: they are not part of the
  repository and nothing published refers to them.
