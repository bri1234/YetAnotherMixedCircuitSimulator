//! Standard footprints plus local .asy definitions with an explicit SPICE pin order.
use super::{Point, point, read_text};
use anyhow::{Context, Result, bail, ensure};
use std::{
    collections::BTreeMap,
    path::{Component, Path},
};

pub struct Definition {
    pub kind: u8,
    pub pins: Vec<Point>,
    pub default: String,
}

impl Definition {
    pub fn load(dir: &Path, name: &str) -> Result<Self> {
        let local = name.replace('\\', "/");
        ensure!(
            Path::new(&local)
                .components()
                .all(|c| matches!(c, Component::Normal(_)))
                && !local.contains(':'),
            "invalid symbol path {name}"
        );
        let path = dir.join(format!("{local}.asy"));
        if path.try_exists()? {
            let path = path.canonicalize()?;
            ensure!(
                path.starts_with(dir.canonicalize()?) && path.is_file(),
                "symbol must be inside the schematic folder"
            );
            return Self::local(&read_text(&path)?).with_context(|| path.display().to_string());
        }
        let (kind, pins, default) = match name.to_ascii_lowercase().as_str() {
            "res" => (b'R', vec![[16, 16], [16, 96]], ""),
            "res2" => (b'R', vec![[16, 0], [16, 64]], ""),
            "cap" | "polcap" => (b'C', vec![[16, 0], [16, 64]], ""),
            "voltage" => (b'V', vec![[0, 16], [0, 96]], ""),
            "current" => (b'I', vec![[0, 0], [0, 80]], ""),
            "diode" | "led" => (b'D', vec![[16, 0], [16, 64]], "D"),
            "npn" | "npn2" => (b'Q', vec![[64, 0], [0, 48], [64, 96]], "NPN"),
            "nmos" => (b'M', vec![[48, 0], [0, 80], [48, 96]], "NMOS"),
            "nmos4" => (b'M', vec![[48, 0], [0, 80], [48, 96], [48, 48]], "NMOS"),
            _ => bail!(
                crate::InputKind::Symbol
                    .detail(format!("unsupported or missing symbol {name}.asy"))
            ),
        };
        Ok(Self {
            kind,
            pins,
            default: default.into(),
        })
    }

    fn local(raw: &str) -> Result<Self> {
        let mut prefix = String::new();
        let mut default = String::new();
        let mut pins = BTreeMap::new();
        let mut pending = None;
        for line in raw.lines() {
            let f: Vec<_> = line.split_whitespace().collect();
            let Some(cmd) = f.first() else { continue };
            match cmd.to_ascii_uppercase().as_str() {
                "SYMBOLTYPE" => ensure!(
                    f.get(1).is_some_and(|s| s.eq_ignore_ascii_case("cell")),
                    crate::InputKind::Unsupported.detail("unsupported hierarchical symbol")
                ),
                "SYMATTR" => {
                    let key = f
                        .get(1)
                        .context("missing SYMATTR key")?
                        .to_ascii_uppercase();
                    let value = f[2..].join(" ");
                    match key.as_str() {
                        "PREFIX" => prefix = value.to_ascii_uppercase(),
                        "VALUE" => default = value,
                        "DESCRIPTION" | "TYPE" | "PARTNUM" => {}
                        _ if value.is_empty() => {}
                        _ => bail!(
                            crate::InputKind::Unsupported
                                .detail(format!("unsupported symbol attribute {key}"))
                        ),
                    }
                }
                "PIN" => {
                    ensure!(pending.is_none(), "missing PINATTR SpiceOrder");
                    pending = Some(point(&f[1..])?);
                }
                "PINATTR"
                    if f.get(1)
                        .is_some_and(|s| s.eq_ignore_ascii_case("spiceorder")) =>
                {
                    let n = f.get(2).context("missing SpiceOrder")?.parse::<usize>()?;
                    let p = pending.take().context("SpiceOrder without PIN")?;
                    ensure!(
                        pins.insert(n, p).is_none(),
                        crate::InputKind::Duplicate.detail(format!("duplicate SpiceOrder {n}"))
                    );
                }
                "VERSION" | "WINDOW" | "PINATTR" | "LINE" | "RECTANGLE" | "CIRCLE" | "ARC"
                | "TEXT" => {}
                _ => bail!(
                    crate::InputKind::Unsupported
                        .detail(format!("unsupported symbol keyword {cmd}"))
                ),
            }
        }
        let kind = match prefix.as_str() {
            "R" | "C" | "V" | "I" | "D" => prefix.as_bytes()[0],
            "QN" => b'Q',
            "MN" => b'M',
            _ => bail!(
                crate::InputKind::Unsupported.detail(format!("unsupported .asy prefix {prefix}"))
            ),
        };
        let count = pins.len();
        ensure!(
            pending.is_none() && pins.keys().copied().eq(1..=count),
            "missing or ambiguous SpiceOrder"
        );
        ensure!(
            match kind {
                b'Q' => count == 3,
                b'M' => count == 3 || count == 4,
                _ => count == 2,
            },
            "wrong number of pins for {prefix}"
        );
        Ok(Self {
            kind,
            pins: pins.into_values().collect(),
            default,
        })
    }
}

/// Apply a clockwise rotation on the downward-positive canvas, then reflect X.
pub fn place([x, y]: Point, origin: Point, orientation: &str) -> Result<Point> {
    let (x, y) = match orientation {
        "R0" | "M0" => (x, y),
        "R90" | "M90" => (-y, x),
        "R180" | "M180" => (-x, -y),
        "R270" | "M270" => (y, -x),
        _ => bail!(
            crate::InputKind::Unsupported.detail(format!("unsupported orientation {orientation}"))
        ),
    };
    Ok([
        origin[0] + if orientation.starts_with('M') { -x } else { x },
        origin[1] + y,
    ])
}
