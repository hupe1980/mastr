```rust
use mastr::records::WindUnit;

let export = mastr::Export::open("Gesamtdatenexport_20261205_26.2.zip")?;
for unit in export.read::<WindUnit>()? {
    let unit = unit?;
    println!("{} {:?} m", unit.einheit_mastr_nummer, unit.nabenhoehe);
}
```
