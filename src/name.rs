//! The full export's file name.

use core::fmt;

/// The date and version carried by a full export's file name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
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
    /// The patch version: present only in the documented `V` form, never in a published
    /// file name.
    pub patch: Option<u16>,
}

/// Parses a full export's file name.
///
/// Accepts `Gesamtdatenexport_<YYYYMMDD>_<major>.<minor>.zip`, the form the download
/// server publishes, and `Gesamtdatenexport_<YYYYMMDD>_V<major>.<minor>.<patch>.zip`, the
/// form of the documentation's examples. Returns `None` for any other name, for a month
/// outside 1–12, a day outside 1–31, or a version part that is empty, has a leading zero
/// or does not fit a `u16`. The day is not checked against the month's length.
///
/// ```
/// let name = mastr::parse_export_name("Gesamtdatenexport_20261205_26.2.zip").unwrap();
/// assert_eq!((name.year, name.month, name.day), (2026, 12, 5));
/// assert_eq!((name.major, name.minor, name.patch), (26, 2, None));
/// assert!(mastr::parse_export_name("Gesamtdatenexport_20261305_26.2.zip").is_none());
/// ```
pub fn parse_export_name(name: &str) -> Option<ExportName> {
    let rest = name.strip_prefix("Gesamtdatenexport_")?;
    let rest = rest.strip_suffix(".zip")?;
    let (date, version) = rest.split_once('_')?;
    if date.len() != 8 || !date.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let year: u16 = date[0..4].parse().ok()?;
    let month: u8 = date[4..6].parse().ok()?;
    let day: u8 = date[6..8].parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let (documented, version) = match version.strip_prefix('V') {
        Some(v) => (true, v),
        None => (false, version),
    };
    let mut parts = version.split('.');
    let major = version_part(parts.next()?)?;
    let minor = version_part(parts.next()?)?;
    let patch = if documented { Some(version_part(parts.next()?)?) } else { None };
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

impl fmt::Display for ExportName {
    /// The file name this name was read from: the published form, or the documented `V`
    /// form when a patch version is present.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Gesamtdatenexport_{:04}{:02}{:02}_", self.year, self.month, self.day)?;
        match self.patch {
            Some(patch) => write!(f, "V{}.{}.{patch}.zip", self.major, self.minor),
            None => write!(f, "{}.{}.zip", self.major, self.minor),
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn published_names() {
        let a = parse_export_name("Gesamtdatenexport_20261205_26.2.zip").unwrap();
        assert_eq!(a, ExportName { year: 2026, month: 12, day: 5, major: 26, minor: 2, patch: None });
        let b = parse_export_name("Gesamtdatenexport_20261001_26.1.zip").unwrap();
        assert_eq!((b.month, b.day, b.major, b.minor), (10, 1, 26, 1));
    }

    #[test]
    fn the_documented_examples() {
        let a = parse_export_name("Gesamtdatenexport_20220605_V1.0.0.zip").unwrap();
        assert_eq!(a, ExportName { year: 2022, month: 6, day: 5, major: 1, minor: 0, patch: Some(0) });
        let b = parse_export_name("Gesamtdatenexport_20230705_V2.0.0.zip").unwrap();
        assert_eq!((b.year, b.month, b.day, b.major), (2023, 7, 5, 2));
    }

    #[test]
    fn other_names_are_refused() {
        for name in [
            "",
            "Gesamtdatenexport_20261205_26.2",
            "gesamtdatenexport_20261205_26.2.zip",
            "Gesamtdatenexport_2026125_26.2.zip",
            "Gesamtdatenexport_20260005_26.2.zip",
            "Gesamtdatenexport_20261200_26.2.zip",
            "Gesamtdatenexport_20261232_26.2.zip",
            "Gesamtdatenexport_20261205_26.zip",
            "Gesamtdatenexport_20261205_26.2.1.zip",
            "Gesamtdatenexport_20261205_V26.2.zip",
            "Gesamtdatenexport_20261205_V1.0.0.0.zip",
            "Gesamtdatenexport_20261205_026.2.zip",
            "Gesamtdatenexport_20261205_26..zip",
            "Gesamtdatenexport_20261205_+26.2.zip",
            "Gesamtdatenexport_20261205_70000.2.zip",
            "Gesamtdatenexport_20261205_v26.2.zip",
            "Gesamtdatenexport_20261205__26.2.zip",
            "Gesamtdatenexport_2026120\u{FF15}_26.2.zip",
        ] {
            assert!(parse_export_name(name).is_none(), "{name}");
        }
    }

    #[test]
    fn display_round_trips() {
        extern crate std;
        use std::string::ToString;
        for name in ["Gesamtdatenexport_20261205_26.2.zip", "Gesamtdatenexport_20220605_V1.0.0.zip"] {
            assert_eq!(parse_export_name(name).unwrap().to_string(), name);
        }
    }
}
