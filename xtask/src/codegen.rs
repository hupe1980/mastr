//! `cargo xtask codegen <xsd-dir> [--check]`: the typed records, from the export's schemas
//! (field names, order, declared types) and the committed survey of a full export (lists,
//! catalogue codes, keys). Writes `src/records/generated.rs`, formatted by rustfmt.

use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::Result;

const OUT: &str = "src/records/generated.rs";

/// Kind, type name, description.
const KINDS: &[(&str, &str, &str)] = &[
    ("AnlagenEegBiomasse", "EegBiomassPlant", "EEG plant: biomass"),
    (
        "AnlagenEegGeothermieGrubengasDruckentspannung",
        "EegGgdPlant",
        "EEG plant: geothermal, mine gas, pressure relief",
    ),
    ("AnlagenEegSolar", "EegSolarPlant", "EEG plant: solar"),
    ("AnlagenEegSpeicher", "EegStoragePlant", "EEG plant: storage"),
    ("AnlagenEegWasser", "EegHydroPlant", "EEG plant: hydro"),
    ("AnlagenEegWind", "EegWindPlant", "EEG plant: wind"),
    ("AnlagenGasSpeicher", "GasStoragePlant", "Gas storage plant"),
    ("AnlagenKwk", "KwkPlant", "CHP plant (KWKG)"),
    ("AnlagenStromSpeicher", "PowerStoragePlant", "Power storage plant"),
    ("Bilanzierungsgebiete", "BalancingArea", "Balancing area"),
    ("EinheitenAenderungNetzbetreiberzuordnungen", "GridOperatorChange", "Change of a unit's grid operator"),
    ("EinheitenBiomasse", "BiomassUnit", "Biomass unit"),
    ("EinheitenGasErzeuger", "GasProducerUnit", "Gas-producing unit"),
    ("EinheitenGasSpeicher", "GasStorageUnit", "Gas storage unit"),
    ("EinheitenGasverbraucher", "GasConsumerUnit", "Gas-consuming unit"),
    ("EinheitenGenehmigung", "Permit", "Permit"),
    (
        "EinheitenGeothermieGrubengasDruckentspannung",
        "GgdUnit",
        "Geothermal, mine gas or pressure-relief unit",
    ),
    ("EinheitenKernkraft", "NuclearUnit", "Nuclear unit"),
    ("EinheitenSolar", "SolarUnit", "Solar unit"),
    ("EinheitenStromSpeicher", "PowerStorageUnit", "Power storage unit"),
    ("EinheitenStromVerbraucher", "PowerConsumerUnit", "Power-consuming unit"),
    ("EinheitenVerbrennung", "CombustionUnit", "Combustion unit"),
    ("EinheitenWasser", "HydroUnit", "Hydro unit"),
    ("EinheitenWind", "WindUnit", "Wind unit"),
    ("Einheitentypen", "UnitType", "Unit type"),
    ("Ertuechtigungen", "Retrofit", "Upgrade (repowering, retrofit)"),
    ("GeloeschteUndDeaktivierteEinheiten", "DeletedUnit", "Deleted or deactivated unit"),
    ("GeloeschteUndDeaktivierteMarktakteure", "DeletedMarketActor", "Deleted or deactivated market actor"),
    ("Katalogkategorien", "CatalogueCategory", "Catalogue category"),
    ("Katalogwerte", "CatalogueValue", "Catalogue value"),
    ("Lokationen", "Location", "Location"),
    ("Lokationstypen", "LocationType", "Location type"),
    ("Marktakteure", "MarketActor", "Market actor"),
    ("MarktakteureUndRollen", "MarketActorRole", "Market actor in one of its roles"),
    ("Marktfunktionen", "MarketFunction", "Market function"),
    ("Marktrollen", "MarketRole", "Market role"),
    ("Netzanschlusspunkte", "GridConnectionPoint", "Grid connection point"),
    ("Netze", "Grid", "Grid"),
];

/// A field as the schema declares it.
struct XsdField {
    name: String,
    base: String,
    list: bool,
    enumeration: Vec<String>,
}

struct XsdKind {
    root: String,
    record: String,
    fields: Vec<XsdField>,
}

fn read_xsd(path: &Path) -> Result<XsdKind> {
    let text = fs::read_to_string(path)?;
    let doc = roxmltree::Document::parse(&text)?;
    let is = |n: &roxmltree::Node, tag: &str| n.is_element() && n.tag_name().name() == tag;
    let root = doc.root_element().children().find(|n| is(n, "element")).ok_or("no root element")?;
    let record = root.descendants().skip(1).find(|n| is(n, "element")).ok_or("no record element")?;
    let group = record
        .descendants()
        .find(|n| is(n, "sequence") || is(n, "choice"))
        .ok_or("no sequence or choice in the record")?;
    let mut fields = Vec::new();
    for e in group.children().filter(|n| is(n, "element")) {
        let name = e.attribute("name").ok_or("an element without a name")?.to_string();
        let list = e.descendants().find(|n| is(n, "list"));
        let restriction = e.descendants().find(|n| is(n, "restriction"));
        let base = e
            .attribute("type")
            .or_else(|| list.and_then(|l| l.attribute("itemType")))
            .or_else(|| restriction.and_then(|r| r.attribute("base")))
            .ok_or_else(|| format!("{name}: no type"))?;
        let enumeration = restriction
            .map(|r| r.children().filter(|n| is(n, "enumeration")).filter_map(|n| n.attribute("value")))
            .into_iter()
            .flatten()
            .map(String::from)
            .collect();
        fields.push(XsdField {
            name,
            base: base.trim_start_matches("xs:").to_string(),
            list: list.is_some(),
            enumeration,
        });
    }
    let name = |n: roxmltree::Node| n.attribute("name").unwrap_or_default().to_string();
    Ok(XsdKind { root: name(root), record: name(record), fields })
}

/// What the survey says about one field.
#[derive(Default)]
struct Seen {
    present: u64,
    empty: u64,
    list: bool,
    number_failures: u64,
    /// `(catalogue ids, other integers)`, when every value is integers.
    codes: Option<(u64, u64)>,
    /// Every value shape, when the survey lists them all.
    shapes: Option<BTreeSet<String>>,
}

fn seen(survey: &Value, kind: &str, field: &str) -> Seen {
    let Some(f) = survey["kinds"][kind]["fields"].get(field) else { return Seen::default() };
    let n = |v: &Value| v.as_u64().unwrap_or(0);
    Seen {
        present: n(&f["present"]),
        empty: n(&f["empty"]),
        list: !f["list"].is_null(),
        number_failures: n(&f["number_parse_failures"]),
        codes: f["codes"].is_object().then(|| (n(&f["codes"]["catalogue"]), n(&f["codes"]["other"]))),
        shapes: f["shapes"]
            .as_object()
            .filter(|s| s.len() as u64 == n(&f["distinct_shapes"]))
            .map(|s| s.keys().cloned().collect()),
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Ty {
    Number,
    Decimal,
    Date,
    DateTime,
    Code,
    Integer,
    Flag,
    Text,
}

impl Ty {
    fn rust(self) -> &'static str {
        match self {
            Ty::Number => "MastrNumber",
            Ty::Decimal => "Decimal",
            Ty::Date => "Date",
            Ty::DateTime => "DateTime",
            Ty::Code => "Code",
            Ty::Integer => "u32",
            Ty::Flag => "bool",
            Ty::Text => "String",
        }
    }
}

enum Shape {
    Key,
    Optional,
    List,
    Reported(String),
}

struct Field {
    wire: String,
    rust: String,
    ty: Ty,
    shape: Shape,
    doc: String,
}

const INTEGERS: &[&str] = &["byte", "short", "int", "long", "unsignedByte", "unsignedShort", "unsignedInt"];

fn classify(
    kind: &str,
    f: &XsdField,
    s: &Seen,
    catalogue: &BTreeSet<u64>,
    lists: &BTreeSet<String>,
    is_key: bool,
) -> Result<(Ty, bool, String)> {
    let number_field = f.name.to_ascii_lowercase().contains("mastrnummer");
    let mut why = format!("`xs:{}`", f.base);
    if f.list {
        why.push_str(" list");
    }
    let ty = match f.base.as_str() {
        "string" if number_field && s.number_failures == 0 => {
            why.push_str(", MaStR numbers");
            Ty::Number
        }
        // A string the export writes only as dates or timestamps is one.
        "string"
            if s.present > s.empty && s.shapes.as_ref().is_some_and(|sh| sh.iter().all(|v| v == "9-9-9")) =>
        {
            why.push_str(", dates in the export");
            Ty::Date
        }
        "string"
            if s.present > s.empty
                && s.shapes
                    .as_ref()
                    .is_some_and(|sh| sh.iter().all(|v| v == "9-9-9a9:9:9.9" || v == "9-9-9a9:9:9")) =>
        {
            why.push_str(", timestamps in the export");
            Ty::DateTime
        }
        "string" => Ty::Text,
        "float" | "double" | "decimal" => Ty::Decimal,
        "date" => Ty::Date,
        "dateTime" => Ty::DateTime,
        b if INTEGERS.contains(&b) => {
            let flag =
                !f.list && !f.enumeration.is_empty() && f.enumeration.iter().all(|v| v == "0" || v == "1");
            let enum_in_catalogue =
                f.enumeration.iter().all(|v| v.parse::<u64>().is_ok_and(|id| catalogue.contains(&id)));
            let (in_catalogue, other) = s.codes.unwrap_or((0, 0));
            if flag {
                Ty::Flag
            } else if other == 0 && enum_in_catalogue && (in_catalogue > 0 || !f.enumeration.is_empty()) {
                why.push_str(", catalogue codes");
                Ty::Code
            } else {
                Ty::Integer
            }
        }
        other => return Err(format!("{kind}.{}: unsupported type xs:{other}", f.name).into()),
    };
    // A MaStR-number field that is a list in another kind is one here too: the export
    // shows only one number in this kind so far.
    let list = f.list || s.list || (ty == Ty::Number && !is_key && lists.contains(&f.name));
    if s.list && !f.list {
        why.push_str(", a list in the export");
    } else if list && !f.list {
        why.push_str(", a list in other kinds");
    }
    if s.present == 0 {
        why.push_str(", not in the surveyed export");
    }
    Ok((ty, list, why))
}

/// `EinheitMastrNummer` → `einheit_mastr_nummer`, `LokationMaStRNummer` →
/// `lokation_mastr_nummer`, `AnzahlStromverbrauchseinheitenGroesser50Mw` →
/// `anzahl_stromverbrauchseinheiten_groesser_50_mw`.
fn snake(wire: &str) -> String {
    let wire = wire.replace("MaStR", "Mastr");
    let chars: Vec<char> = wire.chars().collect();
    let mut out = String::new();
    for (i, &c) in chars.iter().enumerate() {
        let prev = i.checked_sub(1).and_then(|p| chars.get(p)).copied();
        let next = chars.get(i + 1).copied();
        let boundary = match prev {
            None | Some('_') => false,
            Some(p) => {
                (c.is_uppercase() && (p.is_lowercase() || p.is_ascii_digit()))
                    || (c.is_uppercase() && p.is_uppercase() && next.is_some_and(char::is_lowercase))
                    || (c.is_ascii_digit() && p.is_alphabetic())
            }
        };
        if boundary {
            out.push('_');
        }
        out.extend(c.to_lowercase());
    }
    if matches!(out.as_str(), "type" | "match" | "ref" | "mod" | "use" | "fn" | "struct" | "enum" | "loop") {
        out.insert_str(0, "r#");
    }
    out
}

/// The `_nv` / `_Na` flag of `field`, if the kind declares one.
fn flag_of<'a>(field: &str, names: &'a BTreeSet<String>) -> Option<&'a String> {
    ["_nv", "_Na"].iter().find_map(|suffix| names.get(&format!("{field}{suffix}")))
}

fn fields_of(
    kind: &str,
    xsd: &XsdKind,
    survey: &Value,
    catalogue: &BTreeSet<u64>,
    lists: &BTreeSet<String>,
) -> Result<Vec<Field>> {
    let names: BTreeSet<String> = xsd.fields.iter().map(|f| f.name.clone()).collect();
    let records =
        survey["kinds"][kind]["records"].as_u64().ok_or_else(|| format!("{kind}: not in the survey"))?;
    // The key: the first `Id` or MaStR-number field the export writes in every record.
    let key = xsd.fields.iter().find(|f| {
        let s = seen(survey, kind, &f.name);
        (f.name == "Id" || f.name.to_ascii_lowercase().contains("mastrnummer"))
            && !f.list
            && !s.list
            && s.present == records
            && s.empty == 0
    });
    let mut out = Vec::new();
    for f in &xsd.fields {
        // A flag of a declared sibling belongs to that sibling.
        if let Some(stem) = f.name.strip_suffix("_nv").or_else(|| f.name.strip_suffix("_Na")) {
            if names.contains(stem) {
                continue;
            }
        }
        let s = seen(survey, kind, &f.name);
        let is_key = key.is_some_and(|k| k.name == f.name);
        let (ty, list, mut why) = classify(kind, f, &s, catalogue, lists, is_key)?;
        let shape = if is_key {
            why.push_str("; the key, in every record");
            Shape::Key
        } else if let Some(flag) = flag_of(&f.name, &names) {
            why.push_str(&format!("; `{flag}` = 1 is [`Reported::NotAvailable`]"));
            Shape::Reported(flag.clone())
        } else if list {
            Shape::List
        } else {
            Shape::Optional
        };
        if list && !matches!(shape, Shape::List) {
            return Err(format!("{kind}.{}: a list cannot be a key or reported", f.name).into());
        }
        out.push(Field { wire: f.name.clone(), rust: snake(&f.name), ty, shape, doc: why });
    }
    let mut rust_names = BTreeSet::new();
    for f in &out {
        if !rust_names.insert(&f.rust) {
            return Err(format!("{kind}: two fields named {}", f.rust).into());
        }
    }
    if !out.iter().any(|f| matches!(f.shape, Shape::Key)) {
        return Err(format!("{kind}: no key field").into());
    }
    Ok(out)
}

fn emit(
    out: &mut String,
    kind: &str,
    ty_name: &str,
    what: &str,
    xsd: &XsdKind,
    fields: &[Field],
) -> std::fmt::Result {
    writeln!(out, "/// {what} (`{kind}`, record element `{}`).", xsd.record)?;
    writeln!(out, "#[doc(alias = \"{kind}\")]")?;
    if xsd.record != kind {
        writeln!(out, "#[doc(alias = \"{}\")]", xsd.record)?;
    }
    writeln!(out, "#[derive(Clone, PartialEq)]")?;
    writeln!(out, "#[non_exhaustive]")?;
    writeln!(out, "pub struct {ty_name} {{")?;
    for f in fields {
        let t = f.ty.rust();
        let rust_ty = match &f.shape {
            Shape::Key => t.to_string(),
            Shape::Optional => format!("Option<{t}>"),
            Shape::List => format!("Vec<{t}>"),
            Shape::Reported(_) => format!("Reported<{t}>"),
        };
        writeln!(out, "    /// `{}`: {}.", f.wire, f.doc)?;
        writeln!(out, "    #[doc(alias = \"{}\")]", f.wire)?;
        writeln!(out, "    pub {}: {rust_ty},", f.rust)?;
    }
    writeln!(out, "    unknown: Vec<String>,")?;
    writeln!(out, "}}\n")?;

    let key = fields.iter().find(|f| matches!(f.shape, Shape::Key)).ok_or(std::fmt::Error)?;
    writeln!(out, "impl FromRecord for {ty_name} {{")?;
    writeln!(out, "    const KIND: &'static str = \"{kind}\";\n")?;
    writeln!(out, "    fn from_record(r: &Record) -> Result<Self> {{")?;
    writeln!(out, "        let mut x = {ty_name} {{")?;
    for f in fields {
        let init = match &f.shape {
            Shape::Key => format!("key(r, \"{}\")?", f.wire),
            Shape::Optional => "None".into(),
            Shape::List => "Vec::new()".into(),
            Shape::Reported(_) => "Reported::Missing".into(),
        };
        writeln!(out, "            {}: {init},", f.rust)?;
    }
    writeln!(out, "            unknown: Vec::new(),")?;
    writeln!(out, "        }};")?;
    writeln!(out, "        for (name, text) in r.iter() {{")?;
    writeln!(out, "            match name {{")?;
    writeln!(out, "                \"{}\" => {{}}", key.wire)?;
    for f in fields {
        match &f.shape {
            Shape::Key => {}
            Shape::Optional => {
                writeln!(out, "                \"{}\" => x.{} = opt(r, name, text)?,", f.wire, f.rust)?
            }
            Shape::List => {
                writeln!(out, "                \"{}\" => x.{} = list(r, name, text)?,", f.wire, f.rust)?
            }
            Shape::Reported(flag) => {
                writeln!(
                    out,
                    "                \"{}\" => reported(&mut x.{}, r, name, text)?,",
                    f.wire, f.rust
                )?;
                writeln!(out, "                \"{flag}\" => flag(&mut x.{}, r, name, text)?,", f.rust)?;
            }
        }
    }
    writeln!(out, "                _ => x.unknown.push(name.into()),")?;
    writeln!(out, "            }}")?;
    writeln!(out, "        }}")?;
    writeln!(out, "        Ok(x)")?;
    writeln!(out, "    }}\n")?;
    if let Some(f) = fields.iter().find(|f| {
        matches!(f.wire.as_str(), "DatumLetzteAktualisierung" | "DatumLetzeAktualisierung")
            && f.ty == Ty::DateTime
    }) {
        writeln!(out, "    fn last_updated(&self) -> Option<DateTime> {{")?;
        writeln!(out, "        self.{}", f.rust)?;
        writeln!(out, "    }}\n")?;
    }
    writeln!(out, "    fn unknown_fields(&self) -> &[String] {{")?;
    writeln!(out, "        &self.unknown")?;
    writeln!(out, "    }}")?;
    writeln!(out, "}}\n")?;

    writeln!(out, "#[cfg(feature = \"serde\")]")?;
    writeln!(out, "impl serde::Serialize for {ty_name} {{")?;
    writeln!(
        out,
        "    fn serialize<S: serde::Serializer>(&self, s: S) -> core::result::Result<S::Ok, S::Error> {{"
    )?;
    writeln!(out, "        use serde::ser::SerializeStruct;")?;
    writeln!(out, "        let mut s = s.serialize_struct(\"{ty_name}\", {})?;", fields.len())?;
    for f in fields {
        writeln!(out, "        s.serialize_field(\"{}\", &self.{})?;", f.wire, f.rust)?;
    }
    writeln!(out, "        s.end()")?;
    writeln!(out, "    }}")?;
    writeln!(out, "}}\n")?;

    writeln!(out, "impl fmt::Debug for {ty_name} {{")?;
    writeln!(out, "    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {{")?;
    writeln!(out, "        debug(f, \"{ty_name}\", &[")?;
    for fl in fields {
        writeln!(out, "            (\"{}\", is_set(&self.{})),", fl.rust, fl.rust)?;
    }
    writeln!(out, "        ], &self.unknown)")?;
    writeln!(out, "    }}")?;
    writeln!(out, "}}\n")?;
    Ok(())
}

pub fn codegen(args: &[String]) -> Result<()> {
    let check = args.iter().any(|a| a == "--check");
    let dir =
        args.iter().find(|a| !a.starts_with("--")).ok_or("usage: cargo xtask codegen <xsd-dir> [--check]")?;
    let survey_path = newest_survey()?;
    let survey: Value = serde_json::from_str(&fs::read_to_string(&survey_path)?)?;
    let catalogue: BTreeSet<u64> = survey["catalogue"]
        .as_object()
        .ok_or("the survey has no catalogue: regenerate it with `just survey`")?
        .values()
        .flat_map(|ids| ids.as_array().into_iter().flatten().filter_map(Value::as_u64))
        .collect();

    let mut schemas = BTreeMap::new();
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.extension().is_some_and(|e| e == "xsd") {
            let xsd = read_xsd(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            schemas.insert(xsd.root.clone(), xsd);
        }
    }

    let source = survey["source"]["file"].as_str().unwrap_or_default();
    let mut out = String::new();
    writeln!(out, "// Generated by `cargo xtask codegen` from the export's schemas and the survey of")?;
    writeln!(out, "// {source}. Do not edit.\n")?;
    writeln!(out, "use super::{{FromRecord, Reported, debug, is_set, flag, key, list, opt, reported}};")?;
    writeln!(out, "use crate::xml::Record;")?;
    writeln!(out, "use crate::{{Code, Date, DateTime, Decimal, MastrNumber, Result}};")?;
    writeln!(out, "use core::fmt;")?;
    writeln!(out, "use std::string::String;")?;
    writeln!(out, "use std::vec::Vec;\n")?;
    // Wire names that are lists in some kind.
    let lists: BTreeSet<String> = schemas
        .iter()
        .flat_map(|(kind, xsd)| xsd.fields.iter().map(move |f| (kind, f)))
        .filter(|(kind, f)| f.list || seen(&survey, kind, &f.name).list)
        .map(|(_, f)| f.name.clone())
        .collect();
    let mut used = BTreeSet::new();
    for (kind, ty_name, what) in KINDS {
        let xsd = schemas.get(*kind).ok_or_else(|| format!("no schema for {kind}"))?;
        let fields = fields_of(kind, xsd, &survey, &catalogue, &lists)?;
        for f in &fields {
            used.insert(f.ty.rust());
        }
        emit(&mut out, kind, ty_name, what, xsd, &fields)?;
    }
    if let Some(extra) = schemas.keys().find(|k| !KINDS.iter().any(|(n, ..)| n == k)) {
        return Err(format!("a schema without a type name: {extra}").into());
    }
    if !used.contains("Code") || !used.contains("Date") {
        return Err("unexpected: no Code or Date field".into());
    }

    let formatted = rustfmt(&out)?;
    if check {
        let current = fs::read_to_string(OUT).unwrap_or_default();
        if current != formatted {
            return Err(format!("{OUT} is out of date: run `cargo xtask codegen {dir}`").into());
        }
        eprintln!("{OUT} is up to date");
    } else {
        fs::write(OUT, formatted)?;
        eprintln!("{} kinds → {OUT}", KINDS.len());
    }
    Ok(())
}

fn newest_survey() -> Result<PathBuf> {
    let mut surveys: Vec<PathBuf> = fs::read_dir("tests/fixtures")?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("survey-")))
        .collect();
    surveys.sort();
    surveys.pop().ok_or_else(|| "no survey in tests/fixtures: run `just survey`".into())
}

fn rustfmt(code: &str) -> Result<String> {
    let mut child = Command::new("rustfmt")
        .args(["--edition", "2024", "--config-path", "rustfmt.toml"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    child.stdin.take().ok_or("no stdin")?.write_all(code.as_bytes())?;
    let output = child.wait_with_output()?;
    if !output.status.success() {
        return Err("rustfmt failed on the generated code".into());
    }
    Ok(String::from_utf8(output.stdout)?)
}
