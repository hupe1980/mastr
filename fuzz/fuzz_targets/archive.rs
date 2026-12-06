//! The seekable and the forward-only archive readers over arbitrary bytes.
#![no_main]

use libfuzzer_sys::fuzz_target;
use mastr::{Export, Limits};

fuzz_target!(|data: &[u8]| {
    let mut limits = Limits::default();
    limits.max_entry_size = 1 << 20;
    limits.max_entries = 64;
    if let Ok(export) = Export::from_bytes_with(data.to_vec(), limits) {
        for kind in export.kinds() {
            for part in kind.parts() {
                if let Ok(records) = part.records() {
                    for r in records {
                        let _ = r.map_err(|e| e.to_string());
                    }
                }
            }
        }
        let _ = export.catalogue();
    }
    let mut stream = Export::stream_with(data, limits);
    while let Ok(Some(part)) = stream.next_part() {
        for r in part.records() {
            let _ = r.map_err(|e| e.to_string());
        }
    }
});
