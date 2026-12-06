+++
title = "Security and data"
description = "How mastr treats the export as hostile input, what CRC-32 does and does not prove, personal data in the register, and the data licence with its attribution text."
weight = 60
+++

## The export is untrusted input

The export comes from a third party over the internet, is not signed, and is large enough
that a reader which trusts it can be made to exhaust memory, loop or crash. mastr assumes
every byte may be hostile:

| Threat | What mastr does |
|---|---|
| A zip bomb or an entry larger than it claims | every entry is read only up to its declared size and refused above `max_entry_size`; inflated bytes are counted, never trusted |
| Overlapping, encrypted or oddly compressed entries | refused: only stored and deflated entries that do not overlap are read |
| An entry whose bytes do not match its CRC or size | an error when the entry is read to its end |
| A stream whose central directory disagrees with what was read | `Error::Directory`; `Ok(None)` only after everything matched |
| Entity expansion ("billion laughs"), external entities | no DTD is accepted at all; only the five predefined entities and numeric references |
| Huge fields, endless records, deep or odd XML | `Limits` on field size, fields per record and name length; anything but the flat shape is an error |
| Malformed UTF-16 (lone surrogates, odd length) | an error at its byte offset, never a replacement character |
| A file whose root is not the kind its name says | `Error::Mismatch` |

No input makes mastr panic: `unwrap`, `expect`, indexing and `panic!` are linted out of the
library, and the crate forbids `unsafe`. Every parser (UTF-16, XML, zip, value types) has
a fuzz target, the XML parser is checked against quick-xml on thousands of generated
documents, and every hostile case above is a test.

## A CRC is not a signature

CRC-32 detects corruption, not tampering. Anyone who can change the file can recompute the
checksums, and mastr will read the altered data like the original. No reader can tell a
forged export from a real one; nothing in mastr's API claims otherwise.

Download the export over HTTPS from the Bundesnetzagentur's own server. If you mirror it,
record its SHA-256 when you download it and check it before you read it.

## Personal data

Many operators in the register are natural persons: every rooftop solar system and home
battery is in it, with the postcode, town and commissioning date of the unit and the key
of its operator. Linked together, such records relate to identifiable people, so treat
them as personal data under the GDPR.

mastr never puts a field value into an error message or `Debug` output, so logs and crash
reports do not leak records. `Record`'s `Debug` shows field names and value lengths only; `ParseError` says
what kind of value failed and why, never the text. Field and element names in errors are
escaped, so control characters cannot forge log lines.

What you do with the records is your responsibility: publishing, combining or profiling
data about natural persons needs a legal basis.

## The data licence

The Bundesnetzagentur publishes the register's data under the
[Datenlizenz Deutschland – Namensnennung – Version 2.0](https://www.govdata.de/dl-de/by-2-0)
(dl-de/by-2-0). You may use, share and change them, commercially too, if you name the
source. `Export::attribution()` returns the text for the export you read:

```text
Datenquelle: Marktstammdatenregister der Bundesnetzagentur, Gesamtdatenexport vom 2026-12-05 (Version 26.2); Datenlizenz Deutschland – Namensnennung – Version 2.0 (https://www.govdata.de/dl-de/by-2-0)
```

The code of mastr is licensed separately, under MIT or Apache-2.0.

## Reporting a vulnerability

Report a panic, an unbounded allocation or a silently wrong value privately through
[GitHub security advisories](https://github.com/hupe1980/mastr/security/advisories/new).
See the [security policy](https://github.com/hupe1980/mastr/blob/main/SECURITY.md).
