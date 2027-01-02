//! Single-sheet LTspice import. Only the electrical pin layout and supported
//! values are read. Model libraries, simulations and scripts are never executed.
mod convert;
mod nets;
mod symbol;
use super::{
    Project,
    syntax::{Card, identifier},
};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};
use symbol::{Definition, place};

pub const VIEW: &str = "ltspice-view.json";
pub type Point = [i32; 2];
pub fn supports(path: &Path) -> bool {
    path.extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("asc"))
}

/// A portable snapshot of the imported geometry. Pins retain their YACS
/// terminal names and net assignments for validation on subsequent opens.
#[derive(Serialize, Deserialize, Default)]
pub struct Layout {
    pub wires: Vec<([Point; 2], String)>,
    pub labels: Vec<(Point, String, String)>,
    pub dots: Vec<Point>,
    pub parts: Vec<Placement>,
    pub notes: Vec<(Point, String)>,
    pub mappings: Vec<String>,
}
#[derive(Serialize, Deserialize)]
pub struct Placement {
    pub id: String,
    pub value: String,
    pub pins: Vec<(String, Point, String)>,
    pub kind: String,
}

fn read_text(path: &Path) -> Result<String> {
    let bytes = fs::read(path)?;
    if bytes.starts_with(&[0xff, 0xfe]) || bytes.starts_with(&[0xfe, 0xff]) {
        let (words, extra) = bytes[2..].as_chunks::<2>();
        ensure!(extra.is_empty(), "truncated UTF-16");
        let decode = if bytes[0] == 0xff {
            u16::from_le_bytes
        } else {
            u16::from_be_bytes
        };
        return Ok(String::from_utf16(
            &words.iter().copied().map(decode).collect::<Vec<_>>(),
        )?);
    }
    // Older Windows exports use a single byte for µ, Ω may appear in UTF-8.
    let text = match std::str::from_utf8(&bytes) {
        Ok(s) => s.trim_start_matches('\u{feff}').to_owned(),
        Err(_) => bytes.into_iter().map(char::from).collect(),
    };
    ensure!(
        !text.contains('\0'),
        crate::InputKind::Unsupported.detail("unsupported text encoding")
    );
    Ok(text)
}

fn point(f: &[&str]) -> Result<Point> {
    let [x, y, ..] = f else {
        bail!("missing coordinates")
    };
    let p = [x.parse::<i32>()?, y.parse::<i32>()?];
    ensure!(
        p.iter().all(|n| n.unsigned_abs() <= 1_000_000),
        "coordinates outside supported range"
    );
    Ok(p)
}

struct Symbol {
    line: usize,
    name: String,
    id: String,
    kind: u8,
    pins: Vec<Point>,
    attrs: BTreeMap<String, String>,
    default: String,
}

#[derive(Default)]
struct Sheet {
    parts: Vec<Symbol>,
    flags: Vec<(Point, String)>,
    wires: Vec<[Point; 2]>,
    notes: Vec<(Point, String)>,
    controls: Vec<Card>,
    header: bool,
    sheet: bool,
}

impl Sheet {
    fn record(&mut self, dir: &Path, line: usize, raw: &str) -> Result<()> {
        let f: Vec<_> = raw.split_whitespace().collect();
        let Some(cmd) = f.first() else { return Ok(()) };
        let args = &f[1..];
        match cmd.to_ascii_uppercase().as_str() {
            "VERSION" => {
                ensure!(
                    !self.header && matches!(args, ["4"] | ["4.0"]),
                    "expected Version 4"
                );
                self.header = true;
            }
            "SHEET" => {
                ensure!(
                    !self.sheet && args.first() == Some(&"1"),
                    "only one sheet is supported"
                );
                self.sheet = true;
            }
            "WIRE" => {
                ensure!(args.len() == 4, "expected four WIRE coordinates");
                let a = point(args)?;
                let b = point(&args[2..])?;
                self.wires.push([a, b]);
            }
            "FLAG" => {
                let at = point(args)?;
                ensure!(args.len() == 3, "expected one net label");
                self.flags.push((at, args[2].into()));
            }
            "SYMBOL" => {
                let [name, x, y, orientation] = args else {
                    bail!("invalid symbol placement")
                };
                let def = Definition::load(dir, name)?;
                let origin = point(&[x, y])?;
                let pins = def
                    .pins
                    .into_iter()
                    .map(|p| place(p, origin, &orientation.to_ascii_uppercase()))
                    .collect::<Result<Vec<_>>>()?;
                ensure!(
                    pins.iter().collect::<BTreeSet<_>>().len() == pins.len(),
                    "overlapping symbol pins"
                );
                self.parts.push(Symbol {
                    line,
                    name: name.to_ascii_lowercase(),
                    id: String::new(),
                    kind: def.kind,
                    pins,
                    attrs: BTreeMap::new(),
                    default: def.default,
                });
            }
            "SYMATTR" => {
                let part = self.parts.last_mut().context("SYMATTR without SYMBOL")?;
                let attr = args
                    .first()
                    .context("missing SYMATTR key")?
                    .to_ascii_uppercase();
                let value = args[1..].join(" ");
                if value.is_empty() || value == "\"\"" {
                    return Ok(());
                }
                match attr.as_str() {
                    "INSTNAME" => {
                        ensure!(
                            part.id.is_empty() && value == identifier(&value),
                            crate::InputKind::Duplicate
                                .detail(format!("duplicate or invalid InstName {value}"))
                        );
                        part.id = value;
                    }
                    "VALUE" | "VALUE2" | "SPICELINE" | "SPICELINE2" => {
                        ensure!(
                            part.attrs.insert(attr.clone(), value).is_none(),
                            crate::InputKind::Duplicate.detail(format!("duplicate {attr}"))
                        );
                    }
                    "DESCRIPTION" | "PARTNUM" => {}
                    _ => bail!(
                        crate::InputKind::Unsupported
                            .detail(format!("unsupported attribute {attr}"))
                    ),
                }
            }
            "TEXT" => {
                let at = point(args)?;
                ensure!(args.len() >= 5, "invalid TEXT");
                let value = args[4..].join(" ");
                if let Some(text) = value.strip_prefix('!') {
                    for command in text.split("\\n") {
                        let command = command
                            .trim()
                            .trim_start_matches('!')
                            .split(';')
                            .next()
                            .unwrap()
                            .trim();
                        if !command.is_empty() && !command.starts_with('*') {
                            self.controls.push(Card {
                                line,
                                text: command.into(),
                            });
                        }
                    }
                } else {
                    self.notes
                        .push((at, value.trim_start_matches(';').replace("\\n", "\n")));
                }
            }
            // These have no electrical effect on an independent sheet.
            "WINDOW" | "IOPIN" | "DATAFLAG" | "LINE" | "RECTANGLE" | "CIRCLE" | "ARC" => {}
            _ => bail!(
                crate::InputKind::Unsupported.detail(format!("unsupported LTspice record {cmd}"))
            ),
        }
        Ok(())
    }
}

pub fn read(path: &Path) -> Result<Project> {
    let dir = path
        .parent()
        .filter(|d| !d.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut sheet = Sheet::default();
    for (i, line) in read_text(path)?.lines().enumerate() {
        sheet
            .record(dir, i + 1, line)
            .with_context(|| crate::SourceLine::lt(i + 1, line.trim()))?;
    }
    sheet.convert()
}
