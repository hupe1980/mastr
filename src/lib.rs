//! The German Marktstammdatenregister (MaStR) for Rust.
//!
//! This first release holds one rule: the name of the Bundesnetzagentur's full export,
//! `Gesamtdatenexport_<YYYYMMDD>_V<major>.<minor>.<patch>.zip` (Gesamtdatenexport
//! documentation, revision 26.2.1 of 2026-11-16, section 3.2). The major version changes
//! only when the export's structures stop being compatible.
#![no_std]
#![forbid(unsafe_code)]

/// The date and version carried by a full export's file name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExportName {
    /// The export's year.
    pub year: u16,
    /// The export's month, 1 to 12.
    pub month: u8,
    /// The export's day, 1 to 31.
    pub day: u8,
    /// The major version: a new one breaks compatibility.
    pub major: u16,
    /// The minor version.
    pub minor: u16,
    /// The patch version.
    pub patch: u16,
}

/// Parses `Gesamtdatenexport_<YYYYMMDD>_V<major>.<minor>.<patch>.zip`.
///
/// Returns `None` for any other name, for a month outside 1–12, a day outside 1–31, or a
/// version part that is empty, has a leading zero or does not fit a `u16`. The day is not
/// checked against the month's length.
///
/// ```
/// let name = mastr::parse_export_name("Gesamtdatenexport_20220605_V1.0.0.zip").unwrap();
/// assert_eq!((name.year, name.month, name.day, name.major), (2022, 6, 5, 1));
/// assert!(mastr::parse_export_name("Gesamtdatenexport_20221305_V1.0.0.zip").is_none());
/// ```
pub fn parse_export_name(name: &str) -> Option<ExportName> {
    let rest = name.strip_prefix("Gesamtdatenexport_")?;
    let rest = rest.strip_suffix(".zip")?;
    let (date, version) = rest.split_once("_V")?;
    if date.len() != 8 || !date.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let year: u16 = date[0..4].parse().ok()?;
    let month: u8 = date[4..6].parse().ok()?;
    let day: u8 = date[6..8].parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let mut parts = version.split('.');
    let major = version_part(parts.next()?)?;
    let minor = version_part(parts.next()?)?;
    let patch = version_part(parts.next()?)?;
    if parts.next().is_some() {
        return None;
    }
    Some(ExportName { year, month, day, major, minor, patch })
}

fn version_part(part: &str) -> Option<u16> {
    let leading_zero = part.len() > 1 && part.starts_with('0');
    if part.is_empty() || leading_zero || !part.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    part.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_documented_examples() {
        let a = parse_export_name("Gesamtdatenexport_20220605_V1.0.0.zip").unwrap();
        assert_eq!(a, ExportName { year: 2022, month: 6, day: 5, major: 1, minor: 0, patch: 0 });
        let b = parse_export_name("Gesamtdatenexport_20230705_V2.0.0.zip").unwrap();
        assert_eq!((b.year, b.month, b.day, b.major), (2023, 7, 5, 2));
    }

    #[test]
    fn other_names_are_refused() {
        for name in [
            "",
            "Gesamtdatenexport_20220605_V1.0.0",
            "gesamtdatenexport_20220605_V1.0.0.zip",
            "Gesamtdatenexport_2022065_V1.0.0.zip",
            "Gesamtdatenexport_20220005_V1.0.0.zip",
            "Gesamtdatenexport_20220600_V1.0.0.zip",
            "Gesamtdatenexport_20220632_V1.0.0.zip",
            "Gesamtdatenexport_20220605_V1.0.zip",
            "Gesamtdatenexport_20220605_V1.0.0.0.zip",
            "Gesamtdatenexport_20220605_V01.0.0.zip",
            "Gesamtdatenexport_20220605_V1..0.zip",
            "Gesamtdatenexport_20220605_V+1.0.0.zip",
            "Gesamtdatenexport_20220605_V70000.0.0.zip",
            "Gesamtdatenexport_2022060\u{FF15}_V1.0.0.zip",
        ] {
            assert!(parse_export_name(name).is_none(), "{name}");
        }
    }

    #[test]
    fn a_later_minor_version() {
        let n = parse_export_name("Gesamtdatenexport_20261205_V26.2.10.zip").unwrap();
        assert_eq!((n.major, n.minor, n.patch), (26, 2, 10));
    }
}
