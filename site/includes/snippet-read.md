```rust
let export = mastr::Export::open("Gesamtdatenexport_20261205_26.2.zip")?;
for record in export.records("EinheitenWind")? {
    let record = record?;
    let unit = record.get("EinheitMastrNummer");
    let power = record.get("Nettonennleistung");
}
```
