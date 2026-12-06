+++
title = "What is the MaStR?"
description = "The Marktstammdatenregister, its full export, and what makes the export hard to read: background for anyone new to German energy data."
weight = 10
+++

## The register

The **Marktstammdatenregister** (MaStR, "core market data register") is the official
register of the German electricity and gas market. The Bundesnetzagentur, Germany's federal
network agency, has run it since 31 January 2019. The law that created it (the
Marktstammdatenregisterverordnung) requires every operator to register:

- every **power-generating unit** connected to the grid, from a nuclear reactor to a
  balcony solar panel: solar, wind, hydro, biomass, combustion, geothermal, nuclear;
- every **storage unit**, such as a home battery;
- large **gas** producers, consumers and stores, and **electricity consumers** above a
  threshold;
- every **grid** and every **market actor**: operators, grid operators, suppliers, traders.

Most of it is public. That makes the MaStR the most complete open record of Germany's
energy system: researchers, grid planners, journalists and start-ups use it to map
installed capacity, track the energy transition and find the operator of a unit.

## The full export

Anyone can query the register on its website. For all of it, the Bundesnetzagentur publishes
the **Gesamtdatenexport** (full export) every day at
[marktstammdatenregister.de/MaStR/Datendownload](https://www.marktstammdatenregister.de/MaStR/Datendownload):
one zip file named after its date and the register's release, such as
`Gesamtdatenexport_20261205_26.2.zip` (5 December 2026, release 26.2).

The export of 5 December 2026 is 3.3 GB and holds 42.6 million records. Unpacked, it is
68 GB of XML in 455 files. Each file holds one **kind** of record (units, plants, locations,
market actors, catalogue values), and large kinds are split into numbered **parts**:
`EinheitenSolar_1.xml` to `EinheitenSolar_68.xml`.

## Units, plants and keys

The register separates the physical **unit** (*Einheit*: one wind turbine, one solar array)
from the **plant** (*Anlage*) that receives support under a law such as the EEG or the
KWKG. Each object has a **MaStR number**: a three-letter prefix for its type and twelve
digits, such as `SEE912345678901` for a power-generating unit or `EEG912345678901` for an
EEG plant. Records point at each other through these numbers, so the kinds form a graph:
a unit names its operator (`ABR…`), its location (`SEL…`) and its EEG plant (`EEG…`).

Many fields hold **codes** instead of text: `Hauptausrichtung = 699` means "Süd" (south).
The export carries its own catalogue (`Katalogkategorien`, `Katalogwerte`) that resolves
every code.

## Why it is hard to read

The export is published as it is, for machines, and has properties general tools handle
poorly:

| Property | Consequence |
|---|---|
| UTF-16 little-endian with a byte-order mark | most XML and CSV tools expect UTF-8: transcode first, or read it with a decoder |
| Each file is one line of up to 380 MB | line-based tools (`grep`, `head`, editors) choke |
| A kind is split into parts of 100,000 records | readers must find and join the parts in order |
| ZIP64, 3.3 GB, 455 entries | old unzip tools and some libraries fail; unpacking needs 68 GB |
| The schemas say `xs:float` for decimals with ten significant digits | parsing as `f32` loses data |
| Keys carry undocumented prefixes and role suffixes | strict validation rejects real data |
| Fields can be absent, empty, or flagged "not available" | three different states that a table flattens into one |

[The export](@/docs/the-export.md) describes each of these with examples, and the rest of
the documentation shows how mastr handles them.

## The licence

The data are published under the [Datenlizenz Deutschland – Namensnennung – Version
2.0](https://www.govdata.de/dl-de/by-2-0) (dl-de/by-2-0): free to use, share and change, if
you name the source. [Security and data](@/docs/security.md) has the details and the
attribution text.
