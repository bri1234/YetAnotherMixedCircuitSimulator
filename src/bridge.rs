//! Electrical I/O stages driven only by accepted digital events.
use crate::{
    analog::{Analog, Branch, Law},
    digital::Digital,
    input::{Job, positive, si, text},
    spline::Curve,
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};

/// Independent activation ramps for the high and low transistors.
pub struct Ramp {
    pub signal: String,
    high: bool,
    rise: f64,
    fall: f64,
    start: f64,
    end: f64,
    from: f64,
    to: f64,
}
impl Ramp {
    /// Initialize a provisional LOW before settling the DC logic.
    fn new(signal: String, high: bool, profile: &Value) -> Result<Self> {
        let initial = if high { 0. } else { 1. };
        Ok(Self {
            signal,
            high,
            rise: positive(&profile["rise"], "s")?,
            fall: positive(&profile["fall"], "s")?,
            start: 0.,
            end: 0.,
            from: initial,
            to: initial,
        })
    }
    /// Interpolate continuously even when a transition is interrupted.
    pub fn at(&self, t: f64) -> f64 {
        if t >= self.end {
            return self.to;
        }
        let r = ((t - self.start) / (self.end - self.start)).clamp(0., 1.);
        self.from + (self.to - self.from) * r * r * (3. - 2. * r)
    }
    /// Limit steps during a transition and land on the endpoint.
    pub fn boundary(&self, t: f64) -> Option<f64> {
        // Avoid a final sub-ulp interval after eight rounded ramp increments.
        (t < self.end).then(|| {
            let next = t + (self.end - self.start) / 8.;
            if self.end - next <= 16. * f64::EPSILON * self.end {
                self.end
            } else {
                next
            }
        })
    }
    /// Begin a new transition, or apply the DC value immediately.
    pub fn update(&mut self, t: f64, logic: &Digital) -> Result<bool> {
        let value = logic
            .nets
            .get(&self.signal)
            .context("missing electrical output")?;
        ensure!(
            value != "X",
            crate::SimulationError::UnknownDriver(self.signal.clone())
        );
        let target = if (self.high && value == "1") || (!self.high && value == "0") {
            1.
        } else {
            0.
        };
        if target == self.to {
            return Ok(false);
        }
        self.from = self.at(t);
        self.to = target;
        self.start = t;
        self.end = if t == 0. {
            0.
        } else {
            t + if value == "1" { self.rise } else { self.fall }
        };
        Ok(true)
    }
}
/// Voltage detector referenced to the local ground pin.
pub struct Sensor {
    signal: String,
    p: usize,
    n: usize,
    up: f64,
    down: f64,
}
impl Sensor {
    /// Only accepted logic levels arm the opposite edge. Both detection and
    /// sampling use the same voltage band, including for a Schmitt input.
    fn edge(&self, high: bool, before: f64, after: f64) -> Option<f64> {
        const BAND: f64 = 1e-8; // volts
        // Positive distance means the input has entered the opposite state.
        let distance = |v| if high { self.down - v } else { v - self.up };
        let (a, b) = (distance(before), distance(after));
        if b.abs() <= BAND {
            // Entering the band reaches the threshold. Staying there retains
            // the sampled value even if the last few floating-point bits vary.
            return (a < -BAND).then_some(1.);
        }
        if b < 0. {
            return None;
        }
        Some(if a < 0. { -a / (b - a) } else { 0. })
    }

    fn voltage(&self, state: &[f64]) -> f64 {
        state[self.p] - state[self.n]
    }
}
impl Analog {
    /// Stamp input loads and controlled branches between each power rail and the output.
    pub fn gate(&mut self, job: &Job, c: &Value, m: &Value) -> Result<()> {
        let family = &job.lib["families"][text(&m["family"])];
        let input = &family["input"];
        let profile = &family["output"];
        let id = text(&c["id"]);
        let pins = &c["pins"];
        let vcc = self.node(text(&pins["VCC"]));
        let gnd = self.node(text(&pins["GND"]));
        let logic = &m["logic"];
        let f = if let Some(name) = logic["function"].as_str() {
            &job.lib["functions"][name]
        } else {
            logic
        };
        let names: Vec<_> = pins
            .as_object()
            .unwrap()
            .keys()
            .filter(|x| !matches!(x.as_str(), "VCC" | "GND"))
            .cloned()
            .collect();
        let def = crate::logic::Function::compile(f, &names)?;
        for pin in def.inputs {
            let key = format!("{id}.{pin}");
            let p = self.node(text(&pins[&pin]));
            let th = &input["threshold"];
            let (up, down) = if th.is_object() {
                (si(&th["rising"], "V")?, si(&th["falling"], "V")?)
            } else {
                (si(th, "V")?, si(th, "V")?)
            };
            ensure!(up >= down, "invalid hysteresis");
            self.sensors.push(Sensor {
                signal: key.clone(),
                p,
                n: gnd,
                up,
                down,
            });
            let index = self.node(&format!("I({key})"));
            let current = if input["current"].is_null() {
                Curve::new(&[(0., 0.), (1., 0.)], true, true)?
            } else {
                Curve::parse(&input["current"], "A", false, false)?
            };
            let charge =
                Curve::charge(&json!({"kind":"linear","capacitance":input["capacitance"]}))?;
            self.parts.push(Branch {
                id: key,
                p,
                n: gnd,
                law: Law::Diode {
                    index,
                    current,
                    charge,
                },
            });
        }
        for port in def.outputs {
            let pin = port.as_str();
            let y = self.node(text(&pins[pin]));
            for (high, k, p, n) in [(true, "pull_up", vcc, y), (false, "pull_down", y, gnd)] {
                if profile[k].is_null() {
                    continue;
                }
                let signal = format!("{id}.{pin}");
                let key = format!("{signal}.{k}");
                let index = self.node(&format!("I({key})"));
                let ramp = Ramp::new(signal, high, profile)?;
                self.parts.push(Branch {
                    id: key,
                    p,
                    n,
                    law: Law::Driver {
                        ramp,
                        current: Curve::parse(&profile[k], "A", true, true)?,
                        index,
                    },
                });
            }
        }
        Ok(())
    }
    /// None means no transition. Some(1) means one lands at the endpoint.
    pub(crate) fn first_edge(&self, d: &Digital, prev: &[f64], x: &[f64]) -> Option<f64> {
        self.sensors
            .iter()
            .filter_map(|s| {
                let high = d.sensors.get(&s.signal).is_some_and(|v| v == "1");
                s.edge(high, s.voltage(prev), s.voltage(x))
            })
            .min_by(f64::total_cmp)
    }

    /// Return the earliest estimated crossing fraction in a trial segment.
    pub fn crossing(&self, d: &Digital, prev: &[f64], x: &[f64]) -> f64 {
        self.first_edge(d, prev, x).unwrap_or(1.)
    }

    /// Only commit transitions after the analog solution has been accepted.
    pub fn sense(&self, d: &mut Digital, x: &[f64], prev: Option<&[f64]>) {
        for s in &self.sensors {
            let u = s.voltage(x);
            let last = d.sensors.get(&s.signal).is_some_and(|v| v == "1");
            let high = match prev {
                Some(before) => last ^ s.edge(last, s.voltage(before), u).is_some(),
                None => u >= s.up || (last && u > s.down),
            };
            d.sensors
                .insert(s.signal.clone(), if high { "1" } else { "0" }.into());
        }
    }
    /// Apply settled digital commands and signal whether DC needs another solve.
    pub fn drive(&mut self, t: f64, d: &Digital) -> Result<bool> {
        let mut changed = false;
        for b in &mut self.parts {
            if let Law::Driver { ramp, .. } = &mut b.law {
                changed |= ramp.update(t, d)?
            }
        }
        Ok(changed)
    }
    /// Sum branch currents with consistent orientation at an IC terminal.
    pub fn pin_current(&self, id: &str, pin: &str, x: &[f64]) -> Result<f64> {
        let mut sum = 0.;
        let mut found = false;
        for b in &self.parts {
            let Some(port) = b.id.strip_prefix(&format!("{id}.")) else {
                continue;
            };
            match &b.law {
                Law::Diode { index, .. } => {
                    if port == pin {
                        sum += x[*index];
                        found = true
                    } else if pin == "GND" {
                        sum -= x[*index];
                        found = true
                    }
                }
                Law::Driver { index, .. } => {
                    let (y, k) = port.split_once('.').unwrap();
                    let high = k == "pull_up";
                    if pin == y {
                        sum += if high { -x[*index] } else { x[*index] };
                        found = true
                    }
                    if pin == "VCC" && high {
                        sum += x[*index];
                        found = true
                    }
                    if pin == "GND" && !high {
                        sum -= x[*index];
                        found = true
                    }
                }
                _ => {}
            }
        }
        ensure!(found, "unknown current {id}.{pin}");
        Ok(sum)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn million_clock_edges_with_roundoff_at_the_threshold() {
        let net = Analog {
            names: vec![],
            parts: vec![],
            sensors: vec![Sensor {
                signal: "CLK".into(),
                p: 1,
                n: 0,
                up: 1.4,
                down: 1.4,
            }],
        };
        let mut digital = Digital::default();
        let mut start = [0., 0.];
        net.sense(&mut digital, &start, None);
        for i in 0..1_000_000 {
            let rising = i % 2 == 0;
            let end = [0., if rising { 5. } else { 0. }];
            let near = [0., 1.4 + if rising { -1.59e-12 } else { 1.59e-12 }];
            let expected = if rising { "1" } else { "0" };
            let fraction = net.first_edge(&digital, &start, &end).unwrap();
            assert!((fraction - if rising { 0.28 } else { 0.72 }).abs() < 1e-14);
            net.sense(&mut digital, &near, Some(&start));
            assert_eq!(digital.sensors["CLK"], expected);
            assert_eq!(net.first_edge(&digital, &near, &end), None);
            net.sense(&mut digital, &end, Some(&near));
            assert_eq!(digital.sensors["CLK"], expected);
            start = end;
        }
    }
}
