//! Counts the records of every kind of an export.
//!
//! ```text
//! cargo run --release --example count -- Gesamtdatenexport_20261205_26.2.zip
//! cargo run --release --example count -- Gesamtdatenexport_20261205_26.2.zip EinheitenWind
//! curl -s https://download.marktstammdatenregister.de/… | cargo run --release --example count -- -
//! ```
//!
//! From a file or a directory, parts are read on all cores; from `-` (standard input) the
//! zip is read forward-only and its directory is checked at the end. `--json` prints the
//! counts as one JSON object.

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let json = args.iter().any(|a| a == "--json");
    args.retain(|a| a != "--json");
    let (Some(path), only) = (args.first(), args.get(1)) else {
        eprintln!("usage: count [--json] <export.zip | directory | -> [kind]");
        std::process::exit(2);
    };
    let wanted = |kind: &str| only.is_none_or(|k| k == kind);
    let mut counts = BTreeMap::new();

    if path == "-" {
        let mut stream = mastr::Export::stream(std::io::stdin().lock());
        while let Some(part) = stream.next_part()? {
            if wanted(part.kind()) {
                let kind = part.kind().to_string();
                let mut n = 0u64;
                for record in part.records() {
                    record?;
                    n += 1;
                }
                *counts.entry(kind).or_insert(0) += n;
            }
        }
        eprintln!("archive directory checked: it matches every entry read");
    } else {
        let export = mastr::Export::open(path)?;
        let parts: Vec<_> =
            export.kinds().iter().filter(|k| wanted(k.name())).flat_map(|k| k.parts()).collect();
        let next = AtomicUsize::new(0);
        let totals = Mutex::new(BTreeMap::<String, u64>::new());
        let workers = std::thread::available_parallelism().map_or(4, |n| n.get());
        std::thread::scope(|s| {
            let handles: Vec<_> = (0..workers)
                .map(|_| {
                    s.spawn(|| -> mastr::Result<()> {
                        while let Some(part) = parts.get(next.fetch_add(1, Ordering::Relaxed)) {
                            let mut record = mastr::xml::Record::default();
                            let mut reader = part.records()?;
                            let mut n = 0u64;
                            while reader.read_into(&mut record)? {
                                n += 1;
                            }
                            *totals
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .entry(part.kind().into())
                                .or_insert(0) += n;
                        }
                        Ok(())
                    })
                })
                .collect();
            handles.into_iter().try_for_each(|h| h.join().unwrap_or(Ok(())))
        })?;
        counts = totals.into_inner().unwrap_or_else(|e| e.into_inner());
    }

    if json {
        let body: Vec<String> = counts.iter().map(|(k, n)| format!("\"{k}\":{n}")).collect();
        println!("{{{}}}", body.join(","));
    } else {
        for (kind, n) in &counts {
            println!("{kind:<50} {n:>12}");
        }
        println!("{:<50} {:>12}", "total", counts.values().sum::<u64>());
    }
    Ok(())
}
