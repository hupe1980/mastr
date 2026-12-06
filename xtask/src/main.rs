//! Maintainer tools.
//!
//! ```text
//! cargo xtask survey <export.zip> [--out tests/fixtures]   facts about every field, as JSON
//! cargo xtask sample <export.zip> [--records 300] [--out tests/fixtures]
//! cargo xtask codegen <xsd-dir> [--check]                  typed records from the schemas and the survey
//! ```
//!
//! All three are deterministic: the same export gives byte-identical output.

use flate2::Compression;
use flate2::write::DeflateEncoder;
use mastr::xml::Record;
use mastr::{Catalogue, Code, Export, MastrNumber, Part};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::error::Error;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

mod codegen;

type Result<T> = std::result::Result<T, Box<dyn Error + Send + Sync>>;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("survey") => survey(&args[1..]),
        Some("sample") => sample(&args[1..]),
        Some("codegen") => codegen::codegen(&args[1..]),
        _ => Err("usage: cargo xtask (survey | sample) <export.zip> [--out dir] [--records n]\n       cargo xtask codegen <xsd-dir> [--check]".into()),
    };
    if let Err(e) = result {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

struct Args {
    export: PathBuf,
    out: PathBuf,
    records: usize,
}

fn parse_args(args: &[String]) -> Result<Args> {
    let mut parsed = Args { export: PathBuf::new(), out: PathBuf::from("tests/fixtures"), records: 300 };
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--out" => parsed.out = it.next().ok_or("--out needs a directory")?.into(),
            "--records" => parsed.records = it.next().ok_or("--records needs a number")?.parse()?,
            path => parsed.export = path.into(),
        }
    }
    if parsed.export.as_os_str().is_empty() {
        return Err("no export given".into());
    }
    Ok(parsed)
}

fn sha256_file(path: &Path) -> Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0; 1 << 20];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex(&hasher.finalize()))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn stem(path: &Path) -> String {
    path.file_name().and_then(|n| n.to_str()).unwrap_or("export.zip").trim_end_matches(".zip").to_string()
}

/// Runs `f` over every part on all cores.
fn for_each_part<T: Send>(parts: &[&Part], f: impl Fn(&Part) -> Result<T> + Sync) -> Result<Vec<T>> {
    let next = AtomicUsize::new(0);
    let results = Mutex::new(Vec::new());
    let workers = std::thread::available_parallelism().map_or(4, |n| n.get());
    std::thread::scope(|s| -> Result<()> {
        let handles: Vec<_> = (0..workers)
            .map(|_| {
                s.spawn(|| -> Result<()> {
                    while let Some(part) = parts.get(next.fetch_add(1, Ordering::Relaxed)) {
                        let value = f(part).map_err(|e| format!("{}: {e}", part.file_name()))?;
                        results.lock().map_err(|_| "poisoned")?.push(value);
                    }
                    Ok(())
                })
            })
            .collect();
        for h in handles {
            h.join().map_err(|_| "a worker panicked")??;
        }
        Ok(())
    })?;
    Ok(results.into_inner().map_err(|_| "poisoned")?)
}

// ── survey ──────────────────────────────────────────────────────────────────

const MAX_SHAPES: usize = 2000;

#[derive(Default)]
struct FieldStats {
    present: u64,
    empty: u64,
    max_len: usize,
    shapes: BTreeMap<String, u64>,
    other_shapes: u64,
    lists: BTreeMap<&'static str, u64>,
    /// In a MaStR-number field: tokens that do not parse as a MaStR number.
    number_failures: u64,
    /// Integer tokens (values of digits, space-separated) that are catalogue ids, and that
    /// are not.
    codes: [u64; 2],
}

#[derive(Default)]
struct KindStats {
    parts: u64,
    records: u64,
    fields: BTreeMap<String, FieldStats>,
    prefixes: BTreeMap<String, u64>,
    roles: BTreeMap<String, u64>,
    check_digit_failures: u64,
}

/// Digits become `9`, letters `a`, runs collapse; other characters stay.
fn shape(v: &str) -> String {
    let mut out = String::new();
    let mut last = None;
    for c in v.chars() {
        let class = if c.is_ascii_digit() {
            '9'
        } else if c.is_alphabetic() {
            'a'
        } else {
            c
        };
        if (class == '9' || class == 'a') && last == Some(class) {
            continue;
        }
        if out.len() >= 40 {
            out.push('…');
            break;
        }
        out.push(class);
        last = Some(class);
    }
    out
}

/// Fields that hold MaStR numbers, by name: `EinheitMastrNummer`,
/// `VerknuepfteEinheitenMaStRNummern`, `MastrNummernKombibetrieb`, …
fn is_number_field(name: &str) -> bool {
    name.to_ascii_lowercase().contains("mastrnummer")
}

/// A list of at least two MaStR numbers, and its separator. The export uses three.
fn list_kind(v: &str) -> Option<&'static str> {
    for (sep, kind) in [(',', "comma"), (';', "semicolon"), (' ', "space")] {
        let tokens: Vec<&str> = v.split(sep).map(str::trim).collect();
        if tokens.len() >= 2 && tokens.iter().all(|t| t.parse::<MastrNumber>().is_ok()) {
            return Some(kind);
        }
    }
    None
}

/// Whether every space-separated token of `v` is digits; then counts which are catalogue ids.
fn count_codes(v: &str, catalogue: &Catalogue, codes: &mut [u64; 2]) {
    let tokens = || v.split(' ').filter(|t| !t.is_empty());
    if !tokens().all(|t| t.bytes().all(|b| b.is_ascii_digit())) {
        return;
    }
    for t in tokens() {
        let known = t.parse::<Code>().is_ok_and(|c| catalogue.label(c).is_some());
        codes[usize::from(!known)] += 1;
    }
}

impl KindStats {
    fn record(&mut self, r: &Record, catalogue: &Catalogue) {
        self.records += 1;
        for (name, value) in r.iter() {
            let f = self.fields.entry(name.to_string()).or_default();
            f.present += 1;
            if value.is_empty() {
                f.empty += 1;
                continue;
            }
            f.max_len = f.max_len.max(value.len());
            count_codes(value, catalogue, &mut f.codes);
            let s = shape(value);
            if let Some(n) = f.shapes.get_mut(&s) {
                *n += 1;
            } else if f.shapes.len() < MAX_SHAPES {
                f.shapes.insert(s, 1);
            } else {
                f.other_shapes += 1;
            }
            if !is_number_field(name) {
                continue;
            }
            if let Some(sep) = list_kind(value) {
                *f.lists.entry(sep).or_default() += 1;
            }
            for token in value.split([',', ';', ' ']).map(str::trim).filter(|t| !t.is_empty()) {
                match token.parse::<MastrNumber>() {
                    Ok(n) => {
                        *self.prefixes.entry(n.prefix().into()).or_default() += 1;
                        if let Some(role) = n.role() {
                            *self.roles.entry(role.into()).or_default() += 1;
                        }
                        if !n.has_valid_check_digit() {
                            self.check_digit_failures += 1;
                        }
                    }
                    Err(_) => f.number_failures += 1,
                }
            }
        }
    }

    fn merge(&mut self, other: KindStats) {
        self.parts += other.parts;
        self.records += other.records;
        self.check_digit_failures += other.check_digit_failures;
        for (k, v) in other.prefixes {
            *self.prefixes.entry(k).or_default() += v;
        }
        for (k, v) in other.roles {
            *self.roles.entry(k).or_default() += v;
        }
        for (name, o) in other.fields {
            let f = self.fields.entry(name).or_default();
            f.present += o.present;
            f.empty += o.empty;
            f.max_len = f.max_len.max(o.max_len);
            f.other_shapes += o.other_shapes;
            for (k, n) in o.lists {
                *f.lists.entry(k).or_default() += n;
            }
            f.number_failures += o.number_failures;
            f.codes[0] += o.codes[0];
            f.codes[1] += o.codes[1];
            for (s, n) in o.shapes {
                if let Some(m) = f.shapes.get_mut(&s) {
                    *m += n;
                } else if f.shapes.len() < MAX_SHAPES {
                    f.shapes.insert(s, n);
                } else {
                    f.other_shapes += n;
                }
            }
        }
    }
}

fn counts(map: &BTreeMap<String, u64>) -> Value {
    Value::Object(map.iter().map(|(k, v)| (k.clone(), json!(v))).collect())
}

/// Per-part statistics, and the catalogue's ids by category.
type Surveyed = (Vec<(String, KindStats)>, Map<String, Value>);

fn survey(args: &[String]) -> Result<()> {
    let args = parse_args(args)?;
    let digest = std::thread::scope(|s| -> Result<(String, Surveyed)> {
        let digest = s.spawn(|| sha256_file(&args.export));
        let export = Export::open(&args.export)?;
        let catalogue = export.catalogue()?;
        let parts: Vec<&Part> = export.kinds().iter().flat_map(|k| k.parts()).collect();
        let stats = for_each_part(&parts, |part| {
            let mut k = KindStats { parts: 1, ..KindStats::default() };
            let mut reader = part.records()?;
            let mut record = Record::default();
            while reader.read_into(&mut record)? {
                k.record(&record, &catalogue);
            }
            Ok((part.kind().to_string(), k))
        })?;
        let ids: Map<String, Value> = catalogue
            .categories()
            .map(|c| {
                (c.to_string(), json!(catalogue.values(c).map(|(code, _)| code.get()).collect::<Vec<_>>()))
            })
            .collect();
        Ok((digest.join().map_err(|_| "hashing panicked")??, (stats, ids)))
    })?;
    let (sha, (stats, catalogue_ids)) = digest;
    let mut kinds: BTreeMap<String, KindStats> = BTreeMap::new();
    for (kind, k) in stats {
        kinds.entry(kind).or_default().merge(k);
    }
    let mut total = KindStats::default();
    let mut kinds_json = Map::new();
    for (name, k) in &kinds {
        let mut fields = Map::new();
        for (fname, f) in &k.fields {
            let mut shapes: Vec<(&String, &u64)> = f.shapes.iter().collect();
            shapes.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
            let top: Map<String, Value> =
                shapes.iter().take(8).map(|(s, n)| ((*s).clone(), json!(n))).collect();
            let list = if f.lists.is_empty() {
                Value::Null
            } else {
                Value::Object(f.lists.iter().map(|(k, n)| ((*k).to_string(), json!(n))).collect())
            };
            fields.insert(
                fname.clone(),
                json!({
                    "present": f.present,
                    "empty": f.empty,
                    "max_len": f.max_len,
                    "distinct_shapes": f.shapes.len() as u64 + u64::from(f.other_shapes > 0),
                    "shapes": top,
                    "list": list,
                    "number_parse_failures": f.number_failures,
                    "codes": if f.codes == [0, 0] { Value::Null } else { json!({ "catalogue": f.codes[0], "other": f.codes[1] }) },
                }),
            );
        }
        kinds_json.insert(
            name.clone(),
            json!({
                "parts": k.parts,
                "records": k.records,
                "numbers": { "prefixes": counts(&k.prefixes), "roles": counts(&k.roles), "check_digit_failures": k.check_digit_failures },
                "fields": fields,
            }),
        );
        total.merge(KindStats {
            prefixes: k.prefixes.clone(),
            roles: k.roles.clone(),
            check_digit_failures: k.check_digit_failures,
            records: k.records,
            ..KindStats::default()
        });
    }
    let number_failures: u64 =
        kinds.values().flat_map(|k| k.fields.values()).map(|f| f.number_failures).sum();
    let file = args.export.file_name().and_then(|n| n.to_str()).unwrap_or("");
    let out = json!({
        "source": { "file": file, "sha256": sha, "size": fs::metadata(&args.export)?.len() },
        "records": total.records,
        "numbers": {
            "prefixes": counts(&total.prefixes),
            "roles": counts(&total.roles),
            "check_digit_failures": total.check_digit_failures,
            "parse_failures": number_failures,
        },
        "kinds": kinds_json,
        "catalogue": catalogue_ids,
    });
    let name = mastr::parse_export_name(file)
        .map(|n| format!("survey-{:04}{:02}{:02}-{}.{}.json", n.year, n.month, n.day, n.major, n.minor))
        .unwrap_or_else(|| "survey.json".into());
    fs::create_dir_all(&args.out)?;
    let path = args.out.join(name);
    fs::write(&path, serde_json::to_string_pretty(&out)? + "\n")?;
    eprintln!("{} records in {} kinds → {}", total.records, kinds.len(), path.display());
    Ok(())
}

// ── sample ──────────────────────────────────────────────────────────────────

/// The kind kept in two parts, so that the sample exercises split kinds.
const SPLIT_KIND: &str = "EinheitenSolar";

/// Kinds kept whole: the catalogue, so that every code in the sample resolves.
const WHOLE: &[&str] = &["Katalogkategorien", "Katalogwerte"];

fn escape(out: &mut String, v: &str) {
    for c in v.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\r' => out.push_str("&#x0D;"),
            c => out.push(c),
        }
    }
}

/// The first `n` records of `part`, written as the export writes a file: UTF-16LE with a
/// byte-order mark, one line.
fn cut(part: &Part, n: usize) -> Result<Vec<u8>> {
    let mut reader = part.records()?;
    let mut body = String::new();
    for record in reader.by_ref().take(n) {
        let record = record?;
        body.push('\u{0}'); // the record element's name, known after the first record
        for (k, v) in record.iter() {
            body.push_str(&format!("<{k}>"));
            escape(&mut body, v);
            body.push_str(&format!("</{k}>"));
        }
        body.push('\u{1}');
    }
    let root = reader.root().unwrap_or(part.kind()).to_string();
    let element = reader.record_name().unwrap_or("").to_string();
    let body = body.replace('\u{0}', &format!("<{element}>")).replace('\u{1}', &format!("</{element}>"));
    let text = format!("<?xml version='1.0' encoding='UTF-16'?><{root}>{body}</{root}>");
    let mut bytes = vec![0xFF, 0xFE];
    bytes.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
    Ok(bytes)
}

struct ZipWriter {
    out: Vec<u8>,
    central: Vec<u8>,
    count: u16,
}

impl ZipWriter {
    fn add(&mut self, name: &str, data: &[u8]) -> Result<()> {
        let mut enc = DeflateEncoder::new(Vec::new(), Compression::best());
        enc.write_all(data)?;
        let body = enc.finish()?;
        let mut crc = flate2::Crc::new();
        crc.update(data);
        let offset = u32::try_from(self.out.len())?;
        let (csize, size) = (u32::try_from(body.len())?, u32::try_from(data.len())?);
        let name_len = u16::try_from(name.len())?;
        // 1980-01-01 00:00: no clock in the output.
        let (time, date) = (0u16, 0x0021u16);
        let mut local = Vec::new();
        for part in [
            &0x0403_4b50u32.to_le_bytes()[..],
            &20u16.to_le_bytes(),
            &0u16.to_le_bytes(),
            &8u16.to_le_bytes(),
        ] {
            local.extend_from_slice(part);
        }
        local.extend(time.to_le_bytes());
        local.extend(date.to_le_bytes());
        local.extend(crc.sum().to_le_bytes());
        local.extend(csize.to_le_bytes());
        local.extend(size.to_le_bytes());
        local.extend(name_len.to_le_bytes());
        local.extend(0u16.to_le_bytes());
        local.extend(name.as_bytes());
        self.out.extend(&local);
        self.out.extend(&body);
        let c = &mut self.central;
        c.extend(0x0201_4b50u32.to_le_bytes());
        c.extend(20u16.to_le_bytes());
        c.extend(20u16.to_le_bytes());
        c.extend(0u16.to_le_bytes());
        c.extend(8u16.to_le_bytes());
        c.extend(time.to_le_bytes());
        c.extend(date.to_le_bytes());
        c.extend(crc.sum().to_le_bytes());
        c.extend(csize.to_le_bytes());
        c.extend(size.to_le_bytes());
        c.extend(name_len.to_le_bytes());
        c.extend([0u8; 12]); // extra and comment lengths, disk, internal and external attributes
        c.extend(offset.to_le_bytes());
        c.extend(name.as_bytes());
        self.count += 1;
        Ok(())
    }

    fn finish(mut self) -> Result<Vec<u8>> {
        let cd_offset = u32::try_from(self.out.len())?;
        let cd_size = u32::try_from(self.central.len())?;
        self.out.extend(&self.central);
        self.out.extend(0x0605_4b50u32.to_le_bytes());
        self.out.extend([0u8; 4]);
        self.out.extend(self.count.to_le_bytes());
        self.out.extend(self.count.to_le_bytes());
        self.out.extend(cd_size.to_le_bytes());
        self.out.extend(cd_offset.to_le_bytes());
        self.out.extend(0u16.to_le_bytes());
        Ok(self.out)
    }
}

fn sample(args: &[String]) -> Result<()> {
    let args = parse_args(args)?;
    let source_sha = sha256_file(&args.export)?;
    let export = Export::open(&args.export)?;
    let mut files: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for kind in export.kinds() {
        let parts = kind.parts();
        let first = parts.first().ok_or("a kind without parts")?;
        if kind.name() == SPLIT_KIND && parts.len() >= 2 {
            let half = args.records / 2;
            files.insert(format!("{}_1.xml", kind.name()), cut(first, half)?);
            files.insert(format!("{}_2.xml", kind.name()), cut(&parts[1], args.records - half)?);
        } else {
            let name = if first.number().is_some() {
                format!("{}_1.xml", kind.name())
            } else {
                format!("{}.xml", kind.name())
            };
            let n = if WHOLE.contains(&kind.name()) { usize::MAX } else { args.records };
            files.insert(name, cut(first, n)?);
        }
    }
    let file = args.export.file_name().and_then(|n| n.to_str()).unwrap_or("");
    let notice = format!(
        "This sample holds the first {} records of every kind of {file}\n\
         (SHA-256 {source_sha}), cut with `cargo xtask sample`: the catalogue whole, {SPLIT_KIND}\n\
         in two parts.\n\n\
         {}\n\nThe sample is test data for the mastr crate and is not part of the published crate.\n",
        args.records,
        export.attribution(),
    );
    files.insert("NOTICE".into(), notice.clone().into_bytes());
    let mut zip = ZipWriter { out: Vec::new(), central: Vec::new(), count: 0 };
    for (name, data) in &files {
        zip.add(name, data)?;
    }
    let bytes = zip.finish()?;
    let sample_name = format!("{}.sample.zip", stem(&args.export));
    fs::create_dir_all(&args.out)?;
    fs::write(args.out.join(&sample_name), &bytes)?;
    fs::write(args.out.join("NOTICE"), notice)?;
    let sample_sha = hex(&Sha256::digest(&bytes));
    fs::write(
        args.out.join("SOURCE.sha256"),
        format!("{source_sha}  {file}\n{sample_sha}  {sample_name}\n"),
    )?;
    eprintln!("{} files, {} bytes → {}", files.len(), bytes.len(), args.out.join(&sample_name).display());
    let _ = io::stderr().flush();
    Ok(())
}
