//! Modified nodal analysis. Index zero is always ground.
use crate::{
    input::{Job, list, positive, si, text},
    matrix::Matrix,
};
use anyhow::{Context, Result, bail, ensure};
/// Electrical branch law, shared between stamping and current probes.
pub enum Law {
    Resistance(f64),
    Voltage(f64, usize),
}
/// Oriented two-terminal branch.
pub struct Branch {
    pub id: String,
    pub p: usize,
    pub n: usize,
    pub law: Law,
}
/// Compiled node ordering and source-current unknowns.
pub struct Analog {
    pub names: Vec<String>,
    pub parts: Vec<Branch>,
}
impl Analog {
    /// Assign stable indices to named nodes.
    pub fn node(&mut self, s: &str) -> usize {
        if let Some(i) = self.names.iter().position(|name| name == s) {
            i
        } else {
            self.names.push(s.into());
            self.names.len() - 1
        }
    }
    /// Validate and compile supported electrical components.
    pub fn compile(job: &Job) -> Result<Self> {
        let mut net = Self {
            names: vec![text(&job.circuit["ground"]).into()],
            parts: vec![],
        };
        for c in list(&job.circuit["components"]) {
            let id = text(&c["id"]);
            let p = net.node(text(&c["pins"]["p"]));
            let n = net.node(text(&c["pins"]["n"]));
            let law = match text(&c["kind"]) {
                "resistor" => Law::Resistance(
                    positive(&c["value"], "Ohm").with_context(|| format!("{id}.value"))?,
                ),
                "voltage_source" if c["waveform"]["kind"] == "dc" => Law::Voltage(
                    si(&c["waveform"]["value"], "V")?,
                    net.node(&format!("I({id})")),
                ),
                _ => bail!("UNSUPPORTED_FEATURE: component {id}"),
            };
            net.parts.push(Branch {
                id: id.into(),
                p,
                n,
                law,
            });
        }
        Ok(net)
    }
    /// Assemble the operating point system with an explicit reference equation.
    pub fn solve(&self) -> Result<Vec<f64>> {
        let size = self.names.len();
        let mut m = Matrix::new(size);
        for branch in &self.parts {
            let (p, n) = (branch.p, branch.n);
            match branch.law {
                Law::Resistance(r) => {
                    for (a, b) in [(p, n), (n, p)] {
                        m.0[a][a] += 1. / r;
                        m.0[a][b] -= 1. / r;
                    }
                }
                Law::Voltage(v, k) => {
                    m.0[k][p] += 1.;
                    m.0[k][n] -= 1.;
                    m.0[k][size] = v;
                    m.0[p][k] += 1.;
                    m.0[n][k] -= 1.;
                }
            }
        }
        m.0[0].fill(0.);
        m.0[0][0] = 1.;
        m.solve(&self.names)
    }
    /// Resolve all requested analog observations at one accepted state.
    pub fn sample(&self, job: &Job, x: &[f64]) -> Result<Vec<f64>> {
        job.analog
            .iter()
            .map(|name| {
                let key = &name[2..name.len() - 1];
                if name.starts_with('V') {
                    return Ok(x[self
                        .names
                        .iter()
                        .position(|s| s == key)
                        .context("unknown voltage")?]);
                }
                let (id, pin) = key.split_once('.').context("invalid probe")?;
                let b = self
                    .parts
                    .iter()
                    .find(|b| b.id == id)
                    .context("unknown branch")?;
                ensure!(matches!(pin, "p" | "n"), "bad pin");
                let current = match b.law {
                    Law::Voltage(_, k) => x[k],
                    Law::Resistance(r) => (x[b.p] - x[b.n]) / r,
                };
                Ok(if pin == "p" { current } else { -current })
            })
            .collect()
    }
}
