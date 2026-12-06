+++
title = "Reading at scale"
description = "Read all 42.6 million records in 15 seconds on every core, or in one pass through a pipe in 4 MB of memory: parallel parts, streaming, record reuse and limits."
weight = 50
+++

## Measured

The export of 5 December 2026 (3.3 GB zip, 68 GB of XML, 42,595,275 records), counted with
the `count` example on a 14-core Apple M4 Pro:

| How | Time | Peak memory |
|---|---|---|
| `Export::open`, parts on all cores | 15.3 s | 10 MB |
| `Export::stream` from a pipe, one core | 2 min 11 s | 4.4 MB |

Both give identical counts for every kind. Memory does not grow with the export: a record
is decoded, handed over and replaced.

## Every core: `Export::open`

`Export::open` reads only the zip's central directory. Every `Part` then opens its own
reader on the file, so parts read independently, on as many threads as you like:

```rust
use std::sync::atomic::{AtomicUsize, Ordering};

let export = mastr::Export::open("Gesamtdatenexport_20261205_26.2.zip")?;
let parts: Vec<&mastr::Part> = export.kinds().iter().flat_map(|k| k.parts()).collect();
let next = AtomicUsize::new(0);

std::thread::scope(|s| {
    for _ in 0..std::thread::available_parallelism().map_or(4, |n| n.get()) {
        s.spawn(|| -> mastr::Result<()> {
            while let Some(part) = parts.get(next.fetch_add(1, Ordering::Relaxed)) {
                for record in part.records()? {
                    let record = record?;
                    // … one record of `part.kind()`
                }
            }
            Ok(())
        });
    }
});
```

Hand out parts one at a time (as above) rather than splitting the list in advance: the
largest kinds have 60 to 70 parts and the smallest one, so the work is uneven.

`Export::open` also accepts the directory the zip was unpacked into, and
`Export::from_bytes` a zip already in memory.

## One pass: `Export::stream`

`Export::stream` reads the zip forward-only from any `std::io::Read`, so you can read an
export while it downloads, without storing it:

```rust
let mut stream = mastr::Export::stream(std::io::stdin().lock());
while let Some(part) = stream.next_part()? {
    let kind = part.kind().to_string();
    for record in part.records() {
        let record = record?;
        // … one record of `kind`
    }
}
// Here the archive's directory has been checked against every entry read.
```

```sh
curl -s https://download.marktstammdatenregister.de/Gesamtdatenexport_20261205_26.2.zip \
  | cargo run --release --example count -- -
```

What to know about a stream:

- **Order.** Parts arrive in archive order. In the published export each kind's parts are
  adjacent but sorted as text: `_1`, `_10`, `_11`, … `_19`, `_2`, `_20`. Use
  `part.number()` if your output must follow the numbering.
- **Checks.** An entry read to its end has its size and CRC-32 checked. `Ok(None)` comes
  only after the central directory at the end of the zip has been read and matched every
  entry seen; a stream cut short ends in an error, never in a quiet `None`.
- **Skipping.** Dropping a part unread is fine: `next_part` skips the rest of its
  compressed bytes without inflating them, which is fast, but leaves that entry's CRC
  unchecked.
- **One core.** Deflate is sequential, so a stream runs on one core. If the file is on
  disk, `Export::open` is about 8× faster on 14 cores.

## One file: `RecordReader`

`xml::RecordReader` reads one XML file of the export from any reader, such as a file you
unpacked yourself:

```rust
let file = std::io::BufReader::new(std::fs::File::open("EinheitenWind.xml")?);
for record in mastr::xml::RecordReader::new(file) {
    let record = record?;
}
```

## Reusing a record

Iterating allocates a fresh `Record` for each record. In a hot loop, reuse one: `read_into`
overwrites it in place and keeps its buffers.

```rust
let mut record = mastr::xml::Record::default();
let mut reader = part.records()?;
while reader.read_into(&mut record)? {
    // … use `record`
}
```

## Errors and recovery

Every error says where it happened: `error.location()` gives the entry, the record number
and the field, and `Display` prints them. An error ends the part it happened in.
`Export::records` then continues with the kind's next part, so you can log the error and
carry on, or stop at the first one with `?`.

## Limits

Every quantity the input controls has a limit, far above what the export needs and far
below what would exhaust a machine:

| Limit | Default | Largest in the export |
|---|---|---|
| `max_entry_size` | 2 GiB | about 380 MB |
| `max_entries` | 4,096 | 455 |
| `max_field_bytes` | 1 MiB | 13,088 bytes |
| `max_fields_per_record` | 512 | 77 |
| `max_name_bytes` | 256 | 60 |

Exceeding one is `Error::Limit`, naming it. Change them with `Export::open_with`,
`Export::stream_with` or `RecordReader::with_limits`:

```rust
let mut limits = mastr::Limits::default();
limits.max_field_bytes = 64 * 1024;
let export = mastr::Export::open_with("Gesamtdatenexport_20261205_26.2.zip", limits)?;
```
