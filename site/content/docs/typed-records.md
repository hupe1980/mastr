+++
title = "Typed records"
description = "The 38 MaStR kinds as Rust structs: SolarUnit, WindUnit, MarketActor and more, with typed fields, Reported for not-available flags, catalogue codes, lists and serde."
weight = 35
+++

## One struct per kind

`mastr::records` has a struct for each of the export's 38 kinds. `Export::read` reads a
kind across all its parts, `Part::read` one part (for parallel reading), `StreamPart::read`
a part of a stream, and `from_record` converts a single untyped `Record`:

```rust
use mastr::records::{FromRecord, SolarUnit};

for unit in export.read::<SolarUnit>()? {
    let unit = unit?;
    println!("{} {:?} kWp", unit.einheit_mastr_nummer, unit.bruttoleistung);
}
```

Every record of the 2026-12-05 export types without an error and without an unknown
field: 42,595,275 records in 22 s on 14 cores. Typing costs about 3 % over reading untyped.

## How fields are typed

A field is named after its wire name in snake case (`LokationMaStRNummer` is
`lokation_mastr_nummer`); the wire name is in its documentation and is a doc alias, so
the API reference finds either. Types come from the export's schemas, corrected by what
a full export actually contains:

| Wire | Rust | Example |
|---|---|---|
| a MaStR number | `MastrNumber` | `einheit_mastr_nummer` |
| a list of MaStR numbers (comma, semicolon or space) | `Vec<MastrNumber>` | `verknuepfte_einheiten_mastr_nummern` |
| `xs:float` | `Decimal` | `nettonennleistung` |
| `xs:date`, `xs:dateTime`, or text the export writes only as dates or timestamps | `Date`, `DateTime` | `inbetriebnahmedatum` |
| an integer whose every value is a catalogue id | `Code` | `hauptausrichtung`, `hersteller` |
| any other integer | `u32` | `anzahl_module`, `lokationtyp` |
| a `0`/`1` flag | `bool` | `strasse_nicht_gefunden` |
| text | `String` | `strasse` |

**Codes and ids.** 157 fields hold catalogue codes, which resolve through
`export.catalogue()`. Some integers only look like codes: `Lokationtyp` holds ids of the
kind `Lokationstypen` (1–4), which collide with unrelated catalogue ids. A field is a
`Code` only when the catalogue holds every value the export writes and every value the
schema allows; otherwise it is a `u32`, and resolving it as a code is not offered.

**Optional fields.** Every field is an `Option` (a list is an empty `Vec`) except the
kind's key, which every record has. The schemas mark many fields as required that the
export leaves out, so mastr does not trust them.

**When a record changed.** `last_updated()` returns `DatumLetzteAktualisierung` for the 29
kinds that have it, whichever way the kind spells it (`Marktakteure` writes
`DatumLetzeAktualisierung`), so incremental loads need no per-kind code.

## Not available

58 fields can be flagged by the register as "not available" (`Hausnummer_nv = 1`): the
operator declared that no value exists. These fields are a `Reported<T>`:

```rust
use mastr::records::Reported;

match &unit.hausnummer {
    Reported::Value(number) => println!("{number}"),
    Reported::NotAvailable => println!("declared: no house number"),
    Reported::Missing => println!("not given"),
}
let number: Option<&String> = unit.hausnummer.value();
```

## Newer exports

The register publishes a new release every April and October, and a release can add
fields. A field a struct does not know does not fail its record: `unknown_fields()` lists
its wire name, and `record.get(name)` on the untyped record still reads it. A value that no
longer parses as its field's type is `Error::Field`, naming the entry, record and field.

## Serde

With the `serde` feature, typed records implement `Serialize` with the wire names as keys,
the same keys as an untyped `Record`. A `Reported` field serializes as its value or `null`.

```rust
let json = serde_json::to_string(&unit)?;
// {"EinheitMastrNummer":"SEE…","Bundesland":1405,"Nettonennleistung":"3000.000",…}
```

## The 38 types

| Kind | Type | What | Key | Fields |
|---|---|---|---|--:|
| `AnlagenEegBiomasse` | `EegBiomassPlant` | EEG plant: biomass | `EegMaStRNummer` | 20 |
| `AnlagenEegGeothermieGrubengasDruckentspannung` | `EegGgdPlant` | EEG plant: geothermal, mine gas, pressure relief | `EegMaStRNummer` | 9 |
| `AnlagenEegSolar` | `EegSolarPlant` | EEG plant: solar | `EegMaStRNummer` | 17 |
| `AnlagenEegSpeicher` | `EegStoragePlant` | EEG plant: storage | `EegMaStRNummer` | 8 |
| `AnlagenEegWasser` | `EegHydroPlant` | EEG plant: hydro | `EegMaStRNummer` | 10 |
| `AnlagenEegWind` | `EegWindPlant` | EEG plant: wind | `EegMaStRNummer` | 17 |
| `AnlagenGasSpeicher` | `GasStoragePlant` | Gas storage plant | `MaStRNummer` | 6 |
| `AnlagenKwk` | `KwkPlant` | CHP plant (KWKG) | `KwkMastrNummer` | 10 |
| `AnlagenStromSpeicher` | `PowerStoragePlant` | Power storage plant | `MaStRNummer` | 6 |
| `Bilanzierungsgebiete` | `BalancingArea` | Balancing area | `Id` | 4 |
| `EinheitenAenderungNetzbetreiberzuordnungen` | `GridOperatorChange` | Change of a unit's grid operator | `EinheitMastrNummer` | 8 |
| `EinheitenBiomasse` | `BiomassUnit` | Biomass unit | `EinheitMastrNummer` | 59 |
| `EinheitenGasErzeuger` | `GasProducerUnit` | Gas-producing unit | `EinheitMastrNummer` | 40 |
| `EinheitenGasSpeicher` | `GasStorageUnit` | Gas storage unit | `EinheitMastrNummer` | 44 |
| `EinheitenGasverbraucher` | `GasConsumerUnit` | Gas-consuming unit | `EinheitMastrNummer` | 40 |
| `EinheitenGenehmigung` | `Permit` | Permit | `GenMastrNummer` | 12 |
| `EinheitenGeothermieGrubengasDruckentspannung` | `GgdUnit` | Geothermal, mine gas or pressure-relief unit | `EinheitMastrNummer` | 57 |
| `EinheitenKernkraft` | `NuclearUnit` | Nuclear unit | `EinheitMastrNummer` | 55 |
| `EinheitenSolar` | `SolarUnit` | Solar unit | `EinheitMastrNummer` | 70 |
| `EinheitenStromSpeicher` | `PowerStorageUnit` | Power storage unit | `EinheitMastrNummer` | 69 |
| `EinheitenStromVerbraucher` | `PowerConsumerUnit` | Power-consuming unit | `EinheitMastrNummer` | 40 |
| `EinheitenVerbrennung` | `CombustionUnit` | Combustion unit | `EinheitMastrNummer` | 71 |
| `EinheitenWasser` | `HydroUnit` | Hydro unit | `EinheitMastrNummer` | 61 |
| `EinheitenWind` | `WindUnit` | Wind unit | `EinheitMastrNummer` | 79 |
| `Einheitentypen` | `UnitType` | Unit type | `Id` | 2 |
| `Ertuechtigungen` | `Retrofit` | Upgrade (repowering, retrofit) | `Id` | 7 |
| `GeloeschteUndDeaktivierteEinheiten` | `DeletedUnit` | Deleted or deactivated unit | `EinheitMastrNummer` | 7 |
| `GeloeschteUndDeaktivierteMarktakteure` | `DeletedMarketActor` | Deleted or deactivated market actor | `MarktakteurMastrNummer` | 5 |
| `Katalogkategorien` | `CatalogueCategory` | Catalogue category | `Id` | 2 |
| `Katalogwerte` | `CatalogueValue` | Catalogue value | `Id` | 3 |
| `Lokationen` | `Location` | Location | `MastrNummer` | 6 |
| `Lokationstypen` | `LocationType` | Location type | `Id` | 2 |
| `Marktakteure` | `MarketActor` | Market actor | `MastrNummer` | 55 |
| `MarktakteureUndRollen` | `MarketActorRole` | Market actor in one of its roles | `MarktakteurMastrNummer` | 7 |
| `Marktfunktionen` | `MarketFunction` | Market function | `Id` | 2 |
| `Marktrollen` | `MarketRole` | Market role | `Id` | 4 |
| `Netzanschlusspunkte` | `GridConnectionPoint` | Grid connection point | `NetzanschlusspunktMastrNummer` | 19 |
| `Netze` | `Grid` | Grid | `MastrNummer` | 9 |

The types are generated from the schemas of release 26.2.1 and the survey of the
2026-12-05 export, and are regenerated for each release.
