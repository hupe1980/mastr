+++
title = "The export"
description = "The Gesamtdatenexport file by file: zip layout, UTF-16 XML, parts, keys, codes, lists and the four states of a field, with every kind and its record count."
weight = 30
+++

Every rule on this page was measured on the export of 5 December 2026
(`Gesamtdatenexport_20261205_26.2.zip`, 3,332,166,475 bytes). Where the export and its
documentation disagree, mastr follows the export.

## The zip

One ZIP64 archive of 455 deflated entries, 68 GB unpacked; the largest entry is about
380 MB. The name carries the export's date and the register's release:

```text
Gesamtdatenexport_20261205_26.2.zip
                  ^^^^^^^^ ^^^^
                  date     release (major.minor, sometimes .patch)
```

`Export::name()` returns them as an `ExportName`; `parse_export_name` parses any such name.

## Kinds and parts

Each entry is one XML file of one **kind**. A kind with up to 100,000 records is one file
named after it (`EinheitenWind.xml`). A larger kind is split into numbered **parts** of
100,000 records each (`EinheitenSolar_1.xml` … `EinheitenSolar_68.xml`), which must be
read in number order. mastr finds the parts, sorts them, and refuses an export with a gap
in the numbering or a kind that is both whole and split.

| Kind | What | Parts | Records | Fields |
|---|---|--:|--:|--:|
| `AnlagenEegBiomasse` | EEG plants: biomass | 1 | 15,729 | 24 |
| `AnlagenEegGeothermieGrubengasDruckentspannung` | EEG plants: geothermal, mine gas, pressure relief | 1 | 133 | 11 |
| `AnlagenEegSolar` | EEG plants: solar | 68 | 6,729,103 | 20 |
| `AnlagenEegSpeicher` | EEG plants: storage | 30 | 2,948,666 | 9 |
| `AnlagenEegWasser` | EEG plants: hydro | 1 | 7,491 | 12 |
| `AnlagenEegWind` | EEG plants: wind | 1 | 44,468 | 23 |
| `AnlagenGasSpeicher` | gas storage plants | 1 | 55 | 6 |
| `AnlagenKwk` | CHP plants (KWKG) | 1 | 93,038 | 10 |
| `AnlagenStromSpeicher` | power storage plants | 31 | 3,006,938 | 6 |
| `Bilanzierungsgebiete` | balancing areas | 1 | 1,118 | 4 |
| `EinheitenAenderungNetzbetreiberzuordnungen` | changes of a unit's grid operator | 3 | 237,163 | 8 |
| `EinheitenBiomasse` | biomass units | 1 | 24,505 | 60 |
| `EinheitenGasErzeuger` | gas-producing units | 1 | 403 | 38 |
| `EinheitenGasSpeicher` | gas storage units | 1 | 56 | 42 |
| `EinheitenGasverbraucher` | gas-consuming units | 1 | 953 | 39 |
| `EinheitenGenehmigung` | permits | 1 | 38,542 | 14 |
| `EinheitenGeothermieGrubengasDruckentspannung` | geothermal, mine gas and pressure-relief units | 1 | 337 | 51 |
| `EinheitenKernkraft` | nuclear units | 1 | 6 | 45 |
| `EinheitenSolar` | solar units | 68 | 6,729,103 | 72 |
| `EinheitenStromSpeicher` | power storage units | 31 | 3,007,020 | 70 |
| `EinheitenStromVerbraucher` | power-consuming units | 1 | 1,090 | 38 |
| `EinheitenVerbrennung` | combustion units | 1 | 94,522 | 73 |
| `EinheitenWasser` | hydro units | 1 | 8,827 | 61 |
| `EinheitenWind` | wind units | 1 | 44,468 | 77 |
| `Einheitentypen` | unit types | 1 | 13 | 2 |
| `Ertuechtigungen` | upgrades (repowering, retrofits) | 1 | 1,730 | 7 |
| `GeloeschteUndDeaktivierteEinheiten` | deleted and deactivated units | 3 | 268,150 | 7 |
| `GeloeschteUndDeaktivierteMarktakteure` | deleted and deactivated market actors | 3 | 299,013 | 5 |
| `Katalogkategorien` | catalogue categories | 1 | 124 | 2 |
| `Katalogwerte` | catalogue values | 1 | 1,741 | 3 |
| `Lokationen` | locations | 71 | 7,028,762 | 6 |
| `Lokationstypen` | location types | 1 | 4 | 2 |
| `Marktakteure` | market actors | 59 | 5,846,349 | 61 |
| `MarktakteureUndRollen` | market actors in their roles | 1 | 16,126 | 9 |
| `Marktfunktionen` | market functions | 1 | 10 | 2 |
| `Marktrollen` | market roles | 1 | 25 | 4 |
| `Netzanschlusspunkte` | grid connection points | 61 | 6,097,778 | 18 |
| `Netze` | grids | 1 | 1,716 | 9 |
| **38 kinds** | | **455** | **42,595,275** | |

"Fields" counts the distinct field names that occur in the kind; a record has only the
fields that have a value.

## The XML

Every file is UTF-16 little-endian with a byte-order mark, declared as
`encoding='UTF-16'`, and written as one line with no whitespace between elements. The
shape is flat: a root named after the kind, one element per record, one element per
field, text only.

```xml
<?xml version='1.0' encoding='UTF-16'?><EinheitenWind><EinheitWind><EinheitMastrNummer>SEE940146675093</EinheitMastrNummer><DatumLetzteAktualisierung>2024-12-13T10:28:30.8118541</DatumLetzteAktualisierung><Land>84</Land><Bundesland>1405</Bundesland>…</EinheitWind><EinheitWind>…</EinheitWind></EinheitenWind>
```

There are no attributes, no namespaces, no nested elements inside a record and no DTD.
mastr's parser accepts exactly this shape and the five predefined entities (`&amp;`,
`&lt;`, …), numeric character references, comments and CDATA; anything else is an error naming the
entry, the record and the field.

## The four states of a field

| State | In the XML | `Record` |
|---|---|---|
| absent | no element | `get(name) == None` |
| empty | `<Hausnummer></Hausnummer>` or `<Hausnummer/>` | `get(name) == Some("")` |
| a value | `<Hausnummer>12a</Hausnummer>` | `get(name) == Some("12a")` |
| not available | `<Hausnummer_nv>1</Hausnummer_nv>` | `not_available(name) == true` |

The register flags a value the operator could not provide with a companion field ending
`_nv` ("nicht vorhanden"); one field spells it `_Na` (`EinheitenGasSpeicher.Weic_Na`). The
flag is its own field with the value `1` or `0`, so a record can say "no house number" in
a way an empty field cannot. `not_available` reads either spelling.

## Keys

Every object has a **MaStR number**: three capital letters naming its type and twelve
digits, such as `SEE940146675093`. The 27 documented prefixes are `Object` variants.
Measured on the whole export:

- Every MaStR-number field parses: 0 failures in 125 million values.
- Two keys carry prefixes the documentation does not list (`ADM`, `SUP`); `object()` is
  `None` for them.
- 40 keys fail the EAN check digit. `has_valid_check_digit()` reports it; parsing never
  enforces it.
- A market actor in a role has a two-letter role suffix: `SNB982046657236UN`. 17 roles
  occur. `role()` returns the suffix and `without_role()` the actor's own key; in
  `MarktakteureUndRollen`, `MastrNummer` always equals `MarktakteurMastrNummer` plus the
  suffix.

## Lists

Some fields hold several values in one string, and the separator varies:

| Field | Example | Separator |
|---|---|---|
| `Lokationen.VerknuepfteEinheitenMaStRNummern` | `SEE…, SEE…` | comma |
| `EinheitenGasverbraucher.VerknuepfteEinheitenMaStRNummern` | `GVE…;GVE…`, `GVE…; GVE…` | semicolon |
| `Netze.Bundesland` | `1401 1402` | space |
| `Marktakteure.Marktrollen` | role-suffixed keys | comma |

The longest field in the export is such a list: 13,088 bytes in `Lokationen`. Split on
`[',', ';', ' ']` and trim.

## Codes and the catalogue

Fields such as `Bundesland`, `Energietraeger` or `Hauptausrichtung` hold numeric codes.
Two kinds of the export resolve them: `Katalogkategorien` (124 categories) and
`Katalogwerte` (1,741 values). `Export::catalogue()` loads both:

```rust
let catalogue = export.catalogue()?;
assert_eq!(catalogue.label(Code(699)), Some("Süd"));
assert_eq!(catalogue.category(Code(699)), Some("Solarausrichtung"));
for (code, label) in catalogue.values("Solarneigungswinkel") {
    println!("{code} {label:?}");
}
```

Two things to know:

- The same field name can use different categories in different kinds. `Bundesland` is
  category "Bundesland" for market actors and "BundeslaenderEinheiten" for units and grids.
- Labels are kept as published, trailing spaces included (`806`).
