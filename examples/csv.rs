//! Writes one kind of an export as CSV (RFC 4180, UTF-8) to standard output.
//!
//! ```text
//! cargo run --release --example csv -- Gesamtdatenexport_20261205_26.2.zip EinheitenWind > wind.csv
//! duckdb -c "SELECT Bundesland, count(*) FROM 'wind.csv' GROUP BY ALL"
//! ```
//!
//! Records of one kind do not all write the same fields, so the example reads the kind
//! twice: once to collect every field name in first-seen order, once to write the rows. An
//! absent field is an empty cell; the register's `_nv` flags are columns of their own, so
//! nothing is lost. Codes stay codes: resolve them with `Export::catalogue`.

use std::collections::HashMap;
use std::io::{BufWriter, Write};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [path, kind] = args.as_slice() else {
        eprintln!("usage: csv <export.zip | directory> <kind>");
        std::process::exit(2);
    };
    let export = mastr::Export::open(path)?;

    let mut columns: Vec<String> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    for record in export.records(kind)? {
        for (name, _) in record?.iter() {
            if !index.contains_key(name) {
                index.insert(name.to_string(), columns.len());
                columns.push(name.to_string());
            }
        }
    }

    let mut out = BufWriter::new(std::io::stdout().lock());
    write_row(&mut out, columns.iter().map(String::as_str))?;
    for record in export.records(kind)? {
        let record = record?;
        let mut row = vec![""; columns.len()];
        for (name, text) in record.iter() {
            // A field the first pass did not see means the file changed in between.
            let column = index.get(name).ok_or("the export changed while it was read")?;
            if let Some(cell) = row.get_mut(*column) {
                *cell = text;
            }
        }
        write_row(&mut out, row.iter().copied())?;
    }
    out.flush()?;
    Ok(())
}

fn write_row<'a>(out: &mut impl Write, cells: impl Iterator<Item = &'a str>) -> std::io::Result<()> {
    for (i, cell) in cells.enumerate() {
        if i > 0 {
            out.write_all(b",")?;
        }
        if cell.contains([',', '"', '\n', '\r']) {
            write!(out, "\"{}\"", cell.replace('"', "\"\""))?;
        } else {
            out.write_all(cell.as_bytes())?;
        }
    }
    out.write_all(b"\r\n")
}
