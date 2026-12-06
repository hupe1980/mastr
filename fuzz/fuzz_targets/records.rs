//! The record reader over arbitrary bytes, with small limits: no panic, bounded memory.
//! Every record is also typed as kinds that cover every field shape (key, option, list,
//! `Reported`, code, flag, integer; keys of all three types): no panic, and unknown fields never outnumber the record's.
#![no_main]

use libfuzzer_sys::fuzz_target;
use mastr::Limits;
use mastr::records::{CatalogueValue, FromRecord, Grid, Location, MarketActor, MarketRole, SolarUnit};
use mastr::xml::{Record, RecordReader};

fn typed<T: FromRecord>(record: &Record) {
    if let Ok(t) = T::from_record(record) {
        assert!(t.unknown_fields().len() <= record.len());
    }
}

fuzz_target!(|data: &[u8]| {
    let mut limits = Limits::default();
    limits.max_field_bytes = 256;
    limits.max_fields_per_record = 16;
    limits.max_name_bytes = 32;
    let mut reader = RecordReader::with_limits(data, limits);
    let mut record = Record::default();
    while let Ok(true) = reader.read_into(&mut record) {
        assert!(record.len() <= 16);
        for (name, value) in record.iter() {
            assert!(name.len() <= 32 && value.len() <= 256);
            let _ = record.not_available(name);
        }
        let _ = format!("{record:?}");
        typed::<SolarUnit>(&record);
        typed::<Location>(&record);
        typed::<Grid>(&record);
        typed::<MarketActor>(&record);
        typed::<MarketRole>(&record);
        typed::<CatalogueValue>(&record);
    }
});
