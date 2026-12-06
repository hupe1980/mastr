+++
title = "mastr"
template = "index.html"

[extra]
kinds = ["EinheitenSolar", "EinheitenWind", "EinheitenStromSpeicher", "EinheitenBiomasse", "EinheitenVerbrennung", "EinheitenKernkraft", "AnlagenEegSolar", "AnlagenKwk", "Marktakteure", "Netze", "Lokationen", "Netzanschlusspunkte", "Katalogwerte"]

[[extra.stats]]
value = "42.6 M"
label = "records in 38 kinds, every one typed"

[[extra.stats]]
value = "15 s"
label = "for the whole export on 14 cores"

[[extra.stats]]
value = "10 MB"
label = "peak memory for 3.3 GB zipped, 68 GB of XML"

[[extra.stats]]
value = "1"
label = "runtime dependency: flate2, in safe Rust"

[[extra.faq]]
q = "What is the Marktstammdatenregister?"
a = "The Marktstammdatenregister (MaStR) is the official register of the German electricity and gas market, run by the Bundesnetzagentur since 2019. Every power-generating unit, from a nuclear plant to a balcony solar panel, every battery, large gas producers and consumers, every grid and every market actor must be registered in it. It is the most complete public record of Germany's energy system."

[[extra.faq]]
q = "How do I download the full export?"
a = "The Bundesnetzagentur publishes the full export (Gesamtdatenexport) every day at https://www.marktstammdatenregister.de/MaStR/Datendownload as one zip file of about 3.3 GB, named like Gesamtdatenexport_20261205_26.2.zip. Download it with one connection, for example with curl -C - -O: the server blocks download managers and parallel requests. mastr reads the file as downloaded, or from a pipe while it downloads."

[[extra.faq]]
q = "Why not unpack the zip and use an XML library?"
a = "You can, but the export is 68 GB of XML in 455 files, written in UTF-16 with each file on a single line, split into numbered parts of 100,000 records. A general XML library has to transcode it, handle lines hundreds of megabytes long, and leaves you with text. mastr reads the zip directly, decodes UTF-16 as it goes, joins the parts of each kind, and gives you typed values, with memory that does not grow with the input."

[[extra.faq]]
q = "Does it need a database?"
a = "No. mastr yields one record at a time, so you decide where the data go: count or filter them in a stream, write them to Parquet, CSV or a database, or keep only the fields you need. Nothing is stored on disk."

[[extra.faq]]
q = "How do I convert the MaStR export to CSV?"
a = "Run the repository's csv example: cargo run --release --example csv -- Gesamtdatenexport_20261205_26.2.zip EinheitenSolar > solar.csv. It writes one kind as RFC 4180 CSV in UTF-8, one column per field, ready for DuckDB, pandas or a spreadsheet. The 6.7 million solar units become 2.1 GB of CSV in under two minutes."

[[extra.faq]]
q = "How does mastr compare to open-MaStR?"
a = "open-MaStR is a Python package that downloads the export and loads it into a SQL database. mastr is a Rust library that reads the export as a stream without a database. The project checks that both count the same records, kind by kind, in a full export. They do different jobs and work well together."

[[extra.faq]]
q = "Does mastr give me typed structs for the MaStR data?"
a = "Yes. mastr::records has one struct per kind of the export, 38 in all, such as SolarUnit, WindUnit, MarketActor and Location: export.read::<SolarUnit>() yields every solar unit with typed fields (MaStR numbers, decimals, dates, catalogue codes, flags, lists). Field names are the register's wire names in snake case. Untyped records, which read every release of the export, remain available."

[[extra.faq]]
q = "Are values converted to floating-point numbers?"
a = "No. Numbers are Decimal values with their exact digits and scale, timestamps keep all seven fractional digits, and codes stay codes until you resolve them through the export's own catalogue. Convert to f64 at the edge of your application if you need one."

[[extra.faq]]
q = "Can I republish the data?"
a = "Yes, under the Datenlizenz Deutschland – Namensnennung – Version 2.0, which requires naming the source. Export::attribution() returns the attribution text for the export you read. Records about natural persons are personal data: what you publish from them is your responsibility under the GDPR."

[[extra.faq]]
q = "Can mastr tell whether an export is genuine?"
a = "No. The export is not signed, and the CRC-32 checksums in the zip detect corruption, not tampering. mastr checks every entry's size and CRC and rejects malformed input, but no reader can tell a forged export from a real one. Download it over HTTPS from the Bundesnetzagentur."
+++
