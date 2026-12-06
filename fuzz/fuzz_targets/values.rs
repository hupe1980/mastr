//! Every value type over arbitrary text: no panic, and what parses displays as text that
//! parses to the same value.
#![no_main]

use libfuzzer_sys::fuzz_target;
use mastr::{Code, Date, DateTime, Decimal, MastrNumber, parse_export_name};

fn round_trip<T: std::str::FromStr + std::fmt::Display + PartialEq + std::fmt::Debug>(s: &str) {
    if let Ok(v) = s.parse::<T>() {
        let again: T = v.to_string().parse().ok().expect("display parses");
        assert_eq!(again, v);
    }
}

fuzz_target!(|data: &[u8]| {
    let Ok(s) = std::str::from_utf8(data) else { return };
    round_trip::<MastrNumber>(s);
    round_trip::<Decimal>(s);
    round_trip::<Date>(s);
    round_trip::<DateTime>(s);
    round_trip::<Code>(s);
    if let Ok(n) = s.parse::<MastrNumber>() {
        let _ = (n.object(), n.role(), n.has_valid_check_digit());
    }
    if let Ok(d) = s.parse::<Decimal>() {
        let _ = d.to_f64();
    }
    if let Some(name) = parse_export_name(s) {
        assert_eq!(parse_export_name(&name.to_string()), Some(name));
    }
});
