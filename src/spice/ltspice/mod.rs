//! Single-sheet LTspice import. Only the electrical pin layout and supported
//! values are read. Model libraries, simulations and scripts are never executed.
mod nets;
mod symbol;
use super::{
    Deck, Project, Transient,
    syntax::{Card, identifier},
};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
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

    fn convert(self) -> Result<Project> {
        ensure!(
            self.header && self.sheet && !self.parts.is_empty(),
            "expected LTspice Version 4 sheet with components"
        );
        let mut deck = Deck::default();
        let mut outputs = Vec::new();
        let mut has_tran = false;
        let mut startup = false;
        for card in &self.controls {
            let mut fields = card.fields();
            let cmd = fields
                .next()
                .context("empty directive")?
                .to_ascii_lowercase();
            match cmd.as_str() {
                ".tran" if !has_tran => {
                    has_tran = true;
                    let mut args = fields.collect::<Vec<_>>();
                    if args
                        .last()
                        .is_some_and(|s| s.eq_ignore_ascii_case("startup"))
                    {
                        startup = true;
                        args.pop();
                    }
                    deck.analysis = Transient::parse(&args).with_context(|| card.context())?;
                    ensure!(
                        !startup || !deck.analysis.uic,
                        card.context().issue(
                            crate::InputKind::Initial,
                            "startup and UIC cannot be combined"
                        )
                    );
                }
                ".print" | ".save" => {
                    let tokens = card
                        .text
                        .split_whitespace()
                        .map(|s| {
                            if (s.starts_with("V(") || s.starts_with("v("))
                                && s.ends_with(')')
                                && !s.contains(',')
                            {
                                format!("V({})", identifier(&s[2..s.len() - 1]))
                            } else {
                                s.to_owned()
                            }
                        })
                        .collect::<Vec<_>>();
                    outputs.push(Card {
                        line: card.line,
                        text: tokens.join(" "),
                    });
                }
                _ => bail!(card.context().issue(
                    crate::InputKind::Unsupported,
                    format!("unsupported or duplicate LTspice directive {cmd}")
                )),
            }
        }
        for part in &self.parts {
            ensure!(
                !part.id.is_empty(),
                crate::SourceLine::lt(part.line, &part.name)
                    .issue(crate::InputKind::Syntax, "missing InstName")
            );
        }
        let nets = nets::connect(&self.parts, &self.wires, &self.flags)?;
        let mut layout = Layout {
            dots: nets.dots,
            wires: self
                .wires
                .into_iter()
                .map(|w| (w, nets.names[&w[0]].clone()))
                .collect(),
            labels: self
                .flags
                .into_iter()
                .map(|(p, label)| (p, label, nets.names[&p].clone()))
                .collect(),
            notes: self.notes,
            ..Default::default()
        };
        // Use the board-level models, never a manufacturer library referenced
        // by a value label. A finite C_BE gives regenerative NPN stages a state.
        let mut active: Value =
            serde_json::from_str(include_str!("../../../examples/models/active.yacs_lib"))?;
        active["models"]["NPN_demo"]["base_emitter_capacitance"] = json!("20 pF");
        let analog: Value =
            serde_json::from_str(include_str!("../../../examples/models/analog.yacs_lib"))?;
        for part in self.parts {
            let context = crate::SourceLine::lt(part.line, format!("{} {}", part.id, part.name));
            let name = part.attrs.get("VALUE").unwrap_or(&part.default);
            let model = match part.kind {
                b'D' if part.name == "led" => Some("LED_demo"),
                b'D' => Some("D_demo"),
                b'Q' => Some("NPN_demo"),
                b'M' => Some("NMOS_demo"),
                _ => None,
            };
            let value = if let Some(model) = model {
                ensure!(
                    part.attrs.len() == usize::from(part.attrs.contains_key("VALUE")),
                    context.clone().issue(
                        crate::InputKind::Unsupported,
                        "unsupported semiconductor parameters"
                    )
                );
                let library = if model == "D_demo" { &analog } else { &active };
                layout.mappings.push(format!(
                    "{} ({}) → {model}{}",
                    part.id,
                    if name.is_empty() { &part.name } else { name },
                    if model == "NPN_demo" {
                        " (C_BE = 20 pF)"
                    } else {
                        ""
                    }
                ));
                let key = model.to_ascii_lowercase();
                deck.models
                    .entry(key.clone())
                    .or_insert_with(|| library["models"][model].clone());
                key
            } else {
                ensure!(
                    !name.is_empty(),
                    context
                        .clone()
                        .issue(crate::InputKind::Syntax, "missing Value")
                );
                let mut value = name.clone();
                if name
                    .get(..5)
                    .is_some_and(|s| s.eq_ignore_ascii_case("SINE("))
                    || name
                        .get(..5)
                        .is_some_and(|s| s.eq_ignore_ascii_case("SINE "))
                {
                    value.replace_range(..4, "SIN");
                }
                for key in ["VALUE2", "SPICELINE", "SPICELINE2"] {
                    if let Some(extra) = part.attrs.get(key) {
                        value.push(' ');
                        value.push_str(extra);
                    }
                }
                value
            };
            let mut nodes: Vec<_> = part.pins.iter().map(|p| nets.names[p].clone()).collect();
            if part.kind == b'M' && nodes.len() == 3 {
                nodes.push(nodes[2].clone())
            }
            ensure!(
                value.matches('(').count() == value.matches(')').count(),
                context
                    .clone()
                    .issue(crate::InputKind::Syntax, "unbalanced parentheses")
            );
            let card = Card {
                line: part.line,
                text: format!("{} {} {value}", part.id, nodes.join(" ")),
            };
            deck.component(&card, Some(part.kind))
                .with_context(|| context.clone())?;
            let component = deck.parts.last_mut().unwrap();
            if startup && let Some(wave) = component.get_mut("waveform") {
                ensure!(
                    wave["kind"] == "dc",
                    context.clone().issue(
                        crate::InputKind::Syntax,
                        "startup requires constant sources"
                    )
                );
                let unit = if part.kind == b'V' { "V" } else { "A" };
                let target = crate::input::si(&wave["value"], unit)?;
                *wave = json!({"kind":"pwl","units":["s",unit],"points":[[0.,0.],[20e-6,target]]});
            }
            let keys: &[&str] = match part.kind {
                b'Q' => &["C", "B", "E"],
                b'M' => &["D", "G", "S", "S"],
                b'D' => &["A", "K"],
                _ => &["p", "n"],
            };
            let pins = part
                .pins
                .into_iter()
                .zip(keys)
                .zip(nodes)
                .map(|((p, key), net)| ((*key).to_string(), p, net))
                .collect();

            layout.parts.push(Placement {
                id: part.id,
                value: if model.is_some() { name.clone() } else { value },
                pins,
                kind: component
                    .get("kind")
                    .unwrap_or(&component["model"])
                    .as_str()
                    .unwrap()
                    .into(),
            });
        }
        let npn = deck.models.contains_key("npn_demo");
        let mut project = Project::finish(deck, &outputs.iter().collect::<Vec<_>>(), Some(layout))?;
        if npn {
            project.simulation["analysis"]["solver"] =
                json!({"atol_i":"10 nA","rtol":0.0001,"max_newton":60});
        }
        Ok(project)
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
