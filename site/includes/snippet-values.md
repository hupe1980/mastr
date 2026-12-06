```rust
use mastr::records::SolarUnit;

let catalogue = export.catalogue()?;
for unit in export.read::<SolarUnit>()? {
    let unit = unit?;
    let kw = unit.nettonennleistung;           // Decimal: 2935.600 stays 2935.600
    let since = unit.inbetriebnahmedatum;      // Date, no time zone invented
    let facing = unit.hauptausrichtung         // Code
        .and_then(|code| catalogue.label(code)); // "Süd"
}
```
