```rust
use mastr::{Decimal, MastrNumber};

let catalogue = export.catalogue()?;
for record in export.records("EinheitenSolar")? {
    let record = record?;
    let unit: Option<MastrNumber> = record.parse("EinheitMastrNummer")?;
    let kw: Option<Decimal> = record.parse("Nettonennleistung")?;
    let facing = record.parse("Hauptausrichtung")?
        .and_then(|code| catalogue.label(code)); // "Süd"
}
```
