+++
title = "Values"
description = "MastrNumber, Decimal, Date, DateTime and Code: exact value types for the register's text, why none of them is a float, and how they fail."
weight = 40
+++

The export's fields are text. The value types parse that text into something you can
compare, sort and compute with, without losing anything. They are `no_std`, allocate
nothing, and are available without the `std` feature.

| Type | Example | Keeps |
|---|---|---|
| `MastrNumber` | `SEE940146675093`, `SNB982046657236UN` | prefix, twelve digits, optional role suffix |
| `Decimal` | `2935.600` | every digit and the scale |
| `Date` | `2025-01-09` | the calendar date |
| `DateTime` | `2024-12-13T10:28:30.8118541` | up to seven fractional digits, no time zone |
| `Code` | `1405` | the catalogue id |
| `ExportName` | `Gesamtdatenexport_20261205_26.2.zip` | date and release of an export |

Every type implements `FromStr` and `Display`, and every value of the published export
displays exactly as it was written. [Typed records](@/docs/typed-records.md) use them for
every field; on an untyped record, parse a field with `Record::parse`:

```rust
let kw: Option<Decimal> = record.parse("Nettonennleistung")?;
```

It returns `Ok(None)` when the field is absent or empty, and an error naming the entry,
the record and the field when the text does not parse.

## MastrNumber

A MaStR number is three capital letters, twelve digits, and for a market actor in a role a
two-letter suffix.

```rust
let n: MastrNumber = "SNB982046657236UN".parse()?;
assert_eq!(n.prefix(), "SNB");
assert_eq!(n.object(), Some(Object::PowerGridOperator));
assert_eq!(n.role(), Some("UN"));
assert_eq!(n.without_role().to_string(), "SNB982046657236");
```

- `object()` maps the prefix to one of the 27 documented `Object` types, and returns `None`
  for a prefix the documentation does not list. The export has two (`ADM`, `SUP`), so an
  unknown prefix is data, not an error.
- `has_valid_check_digit()` checks the last digit as an EAN check digit. 40 keys of the
  export fail it, so parsing never requires it.
- `MastrNumber` is `Copy`, 18 bytes, and orders and hashes like its text: use it as a map
  key.

## Decimal

The schemas declare power, energy and coordinates as `xs:float`, a 32-bit float with about
seven significant digits. The export writes up to ten: `f32` would silently change real
values. `Decimal` keeps a 64-bit mantissa and the number of fractional digits:

```rust
let p: Decimal = "2935.600".parse()?;
assert_eq!(p.to_string(), "2935.600");          // the text, as written
assert_eq!((p.mantissa(), p.scale()), (2935600, 3));
assert_eq!(p, "2935.6".parse()?);               // equal by value
assert_eq!(p.to_f64(), 2935.6);                 // when you want a float
```

The accepted form is `-?[0-9]+(\.[0-9]+)?` with up to 18 fractional digits. Exponents, a
leading `+`, `.5` and `5.` are refused: the export never writes them, so they signal a
field that is not a decimal.

Fields such as postcodes and house numbers look like numbers but are not. Keep them as
text: `"01067"` parses as a decimal, but displays as `1067`.

## Date and DateTime

Dates are `YYYY-MM-DD`; impossible dates (`2023-02-29`) are errors. Timestamps are
`YYYY-MM-DDThh:mm:ss` with zero to seven fractional digits, as .NET writes them:

```rust
let t: DateTime = "2022-04-05T15:55:51.4288364".parse()?;
assert_eq!(t.ticks(), 4288364);                  // 100 ns units
assert_eq!(t.to_string(), "2022-04-05T15:55:51.4288364");
assert!("2022-04-05T15:55:51Z".parse::<DateTime>().is_err());
```

The export states no time zone, and mastr adds none: a `DateTime` is a local timestamp,
compared and ordered by instant. Attach a zone at the edge of your application if you know
which one you need.

## Code

A `Code` is a catalogue id. Ids are unique across all categories, so a code alone resolves
to its label and its category:

```rust
let catalogue = export.catalogue()?;
let state: Option<Code> = record.parse("Bundesland")?;
let label = state.and_then(|c| catalogue.label(c));        // Some("Hessen")
let category = state.and_then(|c| catalogue.category(c));  // Some("BundeslaenderEinheiten")
```

`Code` serializes as a number with serde. [The export](@/docs/the-export.md#codes-and-the-catalogue)
explains the catalogue.

## Errors

A failed parse is a `ParseError` that says what was expected (`ValueKind`) and why
(`Reason`), never what the text was: the register holds personal data, and an error may end
up in a log. Inside a record, `Record::parse` and typing wrap it in `Error::Field` with the
location; a typed record whose key is absent fails with `Reason::Missing`.

## serde

With the `serde` feature, every value type serializes as its text (`Code` as a number) and
deserializes from it; a `Record` serializes as a map in file order, and a typed record as a
map keyed by the same wire names. That makes
converting a kind to JSON Lines a few lines of code.
