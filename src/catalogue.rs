//! The export's own catalogue: what its codes mean.

use crate::Code;
use crate::ParseError;
use crate::error::{Error, Location, Reason, Result, ValueKind};
use crate::xml::Record;
use std::string::String;
use std::vec::Vec;

/// The catalogue of one export: categories and the labelled values of each.
///
/// Codes are unique across all categories, so a code alone resolves to its label and its
/// category. Labels are kept exactly as published, trailing spaces included.
///
/// ```no_run
/// # let export = mastr::Export::open("export.zip")?;
/// let catalogue = export.catalogue()?;
/// assert_eq!(catalogue.label(mastr::Code(699)), Some("Süd"));
/// assert_eq!(catalogue.category(mastr::Code(699)), Some("Solarausrichtung"));
/// for (code, label) in catalogue.values("Solarneigungswinkel") {
///     println!("{code}: {label:?}");
/// }
/// # Ok::<(), mastr::Error>(())
/// ```
#[derive(Debug, Clone, Default)]
pub struct Catalogue {
    /// `(id, name)`, sorted by id.
    categories: Vec<(u32, String)>,
    /// `(code, category id, label)`, sorted by code.
    values: Vec<(Code, u32, String)>,
}

fn field<T: core::str::FromStr<Err = ParseError>>(r: &Record, name: &str, kind: ValueKind) -> Result<T> {
    r.parse(name)?.ok_or_else(|| Error::Field {
        source: ParseError::new(kind, Reason::Shape),
        at: Location { entry: None, record: Some(r.index()), field: Some(name.into()) },
    })
}

impl Catalogue {
    pub(crate) fn load(
        categories: impl IntoIterator<Item = Result<Record>>,
        values: impl IntoIterator<Item = Result<Record>>,
    ) -> Result<Catalogue> {
        let mut c = Catalogue::default();
        for r in categories {
            let r = r?;
            let id: Code = field(&r, "Id", ValueKind::Code)?;
            c.categories.push((id.0, r.get("Name").unwrap_or("").into()));
        }
        for r in values {
            let r = r?;
            let id: Code = field(&r, "Id", ValueKind::Code)?;
            let category: Code = field(&r, "KatalogKategorieId", ValueKind::Code)?;
            c.values.push((id, category.0, r.get("Wert").unwrap_or("").into()));
        }
        c.categories.sort_by_key(|e| e.0);
        c.categories.dedup_by_key(|e| e.0);
        c.values.sort_by_key(|e| e.0);
        c.values.dedup_by_key(|e| e.0);
        Ok(c)
    }

    fn value(&self, code: Code) -> Option<&(Code, u32, String)> {
        self.values.binary_search_by_key(&code, |e| e.0).ok().and_then(|i| self.values.get(i))
    }

    /// The label of `code`, or `None` if the catalogue does not hold it.
    pub fn label(&self, code: Code) -> Option<&str> {
        self.value(code).map(|e| e.2.as_str())
    }

    /// The name of the category `code` belongs to.
    pub fn category(&self, code: Code) -> Option<&str> {
        let id = self.value(code)?.1;
        let i = self.categories.binary_search_by_key(&id, |e| e.0).ok()?;
        self.categories.get(i).map(|e| e.1.as_str())
    }

    /// The values of the category called `name`, by code.
    pub fn values<'a>(&'a self, name: &str) -> impl Iterator<Item = (Code, &'a str)> + 'a {
        let id = self.categories.iter().find(|c| c.1 == name).map(|c| c.0);
        self.values.iter().filter(move |v| Some(v.1) == id).map(|v| (v.0, v.2.as_str()))
    }

    /// The category names, by id.
    pub fn categories(&self) -> impl Iterator<Item = &str> + '_ {
        self.categories.iter().map(|c| c.1.as_str())
    }

    /// The number of values.
    pub fn len(&self) -> usize {
        self.values.len()
    }

    /// Whether the catalogue holds no values.
    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }
}
