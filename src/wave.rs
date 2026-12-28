//! Time-dependent source functions with explicit integration boundaries.
use crate::input::{list, positive, scale, si, text};
use anyhow::{Context, Result, bail, ensure};
use serde_json::Value;
/// Source values are volts or amperes. Times are seconds.
pub enum Wave {
    Constant(f64),
    Linear(Vec<(f64, f64)>),
    Sine {
        offset: f64,
        amplitude: f64,
        frequency: f64,
        delay: f64,
        damping: f64,
        phase: f64,
    },
    Pulse {
        low: f64,
        high: f64,
        start: f64,
        rise: f64,
        width: f64,
        fall: f64,
        period: f64,
    },
}
/// Parse strictly increasing coordinates and convert both axes to SI.
pub fn points(v: &Value, x: &str, y: &str) -> Result<Vec<(f64, f64)>> {
    let a = scale(text(&v["units"][0]), x)?;
    let b = scale(text(&v["units"][1]), y)?;
    let mut rows = vec![];
    let mut prev = f64::NEG_INFINITY;
    for (i, p) in list(&v["points"]).enumerate() {
        let u = p[0].as_f64().context("missing x")? * a;
        let value = p[1].as_f64().context("missing y")? * b;
        ensure!(
            u.is_finite() && value.is_finite() && u > prev,
            "points[{i}]: non-increasing or invalid coordinates"
        );
        rows.push((u, value));
        prev = u;
    }
    ensure!(rows.len() >= 2, "need at least two points");
    Ok(rows)
}
impl Wave {
    /// Validate and compile a DC, sine, piecewise linear or pulse source.
    pub fn parse(w: &Value, unit: &str) -> Result<Self> {
        Ok(match text(&w["kind"]) {
            "dc" => Self::Constant(si(&w["value"], unit)?),
            "pwl" => {
                let p = points(w, "s", unit)?;
                ensure!(p[0].0 == 0., "first point must be at zero");
                Self::Linear(p)
            }
            "sine" => {
                let frequency = w["frequency_hz"].as_f64().context("missing frequency")?;
                let damping = w["damping"].as_f64().context("missing damping")?;
                let delay = si(&w["delay"], "s")?;
                ensure!(
                    frequency > 0. && delay >= 0. && damping >= 0.,
                    "invalid sine frequency, delay or damping"
                );
                Self::Sine {
                    offset: si(&w["offset"], unit)?,
                    amplitude: si(&w["amplitude"], unit)?,
                    frequency,
                    delay,
                    damping,
                    phase: w["phase_deg"]
                        .as_f64()
                        .context("missing phase")?
                        .to_radians(),
                }
            }
            "pulse" => {
                let rise = positive(&w["rise"], "s")?;
                let width = positive(&w["width"], "s")?;
                let fall = positive(&w["fall"], "s")?;
                let period = positive(&w["period"], "s")?;
                ensure!(rise + width + fall <= period, "pulse exceeds period");
                Self::Pulse {
                    low: si(&w["low"], unit)?,
                    high: si(&w["high"], unit)?,
                    start: si(&w["delay"], "s")?,
                    rise,
                    width,
                    fall,
                    period,
                }
            }
            _ => bail!("unknown waveform"),
        })
    }
    /// Evaluate at a time and return the next change of slope.
    pub fn at(&self, t: f64) -> (f64, f64) {
        match *self {
            Self::Constant(v) => (v, f64::INFINITY),
            Self::Sine {
                offset,
                amplitude,
                frequency,
                delay,
                damping,
                phase,
            } => {
                let elapsed = (t - delay).max(0.);
                let angle = std::f64::consts::TAU * (frequency * elapsed).fract() + phase;
                // Resistive networks have no local integration error to limit the step.
                let next = if t < delay {
                    delay
                } else {
                    t + 1. / (64. * frequency)
                };
                (
                    offset + amplitude * (-damping * elapsed).exp() * angle.sin(),
                    next,
                )
            }
            Self::Linear(ref p) => {
                let k = p.partition_point(|(x, _)| *x <= t);
                let &(a, b) = &p[k.saturating_sub(1)];
                if let Some(&(c, d)) = p.get(k) {
                    (b + (d - b) * (t - a) / (c - a), c)
                } else {
                    (b, f64::INFINITY)
                }
            }
            Self::Pulse {
                low,
                high,
                start,
                rise,
                width,
                fall,
                period,
            } => {
                if t < start {
                    return (low, start);
                }
                let cycle = ((t - start) / period).floor();
                let a = start + cycle * period;
                let b = a + rise;
                let c = b + width;
                let d = c + fall;
                if t < b {
                    (low + (high - low) * (t - a).max(0.) / rise, b)
                } else if t < c {
                    (high, c)
                } else if t < d {
                    (high + (low - high) * (t - c) / fall, d)
                } else {
                    let next = start + (cycle + 1.) * period;
                    (low, if next > t { next } else { t + rise })
                }
            }
        }
    }
}
