//! Event-driven logic with inertial delay and simultaneous updates.
use crate::{
    input::{Job, list, si, text},
    logic::{Function, Words, get, width},
    output::Output,
    transient::Limits,
};
use anyhow::{Context, Result, bail, ensure};
use std::collections::VecDeque;

/// One driver and its pending changes. Gate outputs have at most one future event.
struct Driver {
    net: String,
    value: String,
    queue: VecDeque<(f64, String)>,
}
/// A primitive connected to nets and indexes into the driver pool.
struct Gate {
    id: String,
    monitor: Option<crate::timing::Monitor>,
    logic: Function,
    inputs: Words,
    drivers: Vec<usize>,
    rise: f64,
    fall: f64,
}
/// Resolved output net and the last value emitted for this particular CSV signal.
struct DigitalProbe {
    name: String,
    net: String,
    last: Option<String>,
}

/// Scheduler state, separate from the analog solver trial state.
#[derive(Default)]
pub struct Digital {
    pub silent: bool,
    drivers: Vec<Driver>,
    gates: Vec<Gate>,
    aliases: Words,
    floating: Words,
    conflicts: std::collections::BTreeSet<String>,
    pub nets: Words,
    probes: Vec<DigitalProbe>,
    pub sensors: Words,
}
/// Merge a new driver into the resolved word, independently for each bit.
fn resolve(a: &str, b: &str) -> String {
    a.chars()
        .zip(b.chars())
        .map(|(x, y)| {
            if x == 'Z' {
                y
            } else if y == 'Z' || x == y {
                x
            } else {
                'X'
            }
        })
        .collect()
}
/// Treat only roundoff-sized discrepancies as coincident events.
fn due(a: f64, t: f64) -> bool {
    a <= t + 8. * f64::EPSILON * t.abs()
}
impl Digital {
    /// Observable logic pins and nets, including aliases on electrical gates.
    pub fn channels(&self) -> impl Iterator<Item = &str> {
        self.aliases
            .keys()
            .chain(self.aliases.values())
            .map(String::as_str)
    }

    /// A source pin such as S.y can alias a multi-bit net.
    pub fn signal_width(&self, name: &str) -> usize {
        width(self.aliases.get(name).map_or(name, String::as_str))
    }

    /// Build logic sources, ideal gates and electrical gate control ports.
    pub fn compile(job: &Job) -> Result<Self> {
        let mut d = Self::default();
        for c in list(&job.circuit["components"]) {
            let id = text(&c["id"]);
            if c["kind"] == "logic_source" {
                let net = text(&c["pins"]["y"]).to_string();
                let mut queue = VecDeque::new();
                for row in list(&c["events"]) {
                    let t = si(&row[0], "s")?;
                    ensure!(
                        queue
                            .back()
                            .map_or(t == 0., |(prev, _): &(f64, String)| t > *prev),
                        "{id}: events must start at zero and increase"
                    );
                    ensure!(
                        text(&row[1]).len() == width(&net),
                        "{id}: event width must match {net}"
                    );
                    queue.push_back((t, text(&row[1]).into()));
                }
                d.aliases.insert(format!("{id}.y"), net.clone());
                d.drivers.push(Driver {
                    net,
                    value: "Z".into(),
                    queue,
                });
                continue;
            }
            let Some(model) = c["model"].as_str() else {
                continue;
            };
            let m = &job.lib["models"][model];
            let electrical = m["kind"] == "gate";
            if m["kind"] != "digital" && !electrical {
                continue;
            }
            let pins = c["pins"].as_object().context("missing pins")?;
            let names: Vec<_> = pins
                .keys()
                .filter(|x| !electrical || !matches!(x.as_str(), "GND" | "VCC"))
                .cloned()
                .collect();
            let f = if electrical { &m["logic"] } else { m };
            let function = if let Some(name) = f["function"].as_str() {
                &job.lib["functions"][name]
            } else {
                f
            };
            let logic = Function::compile(function, &names).with_context(|| id.to_string())?;
            let mut inputs = Words::new();
            let mut drivers = vec![];
            for pin in logic.inputs.iter().chain(&logic.outputs) {
                let alias = format!("{id}.{pin}");
                let net = if electrical {
                    alias.clone()
                } else {
                    text(&pins[pin]).to_string()
                };
                ensure!(width(&net) == width(pin), "{id}.{pin}: width mismatch");
                d.aliases.insert(alias, net.clone());
                if logic.inputs.contains(pin) {
                    inputs.insert(pin.clone(), net);
                } else {
                    drivers.push(d.drivers.len());
                    d.drivers.push(Driver {
                        net,
                        value: "X".repeat(width(pin)),
                        queue: VecDeque::new(),
                    });
                }
            }
            d.gates.push(Gate {
                id: id.to_string(),
                monitor: crate::timing::Monitor::new(id, &m["check"], &job.lib, &inputs)?,
                logic,
                inputs,
                drivers,
                rise: si(&m["delay"]["low_to_high"], "s")?,
                fall: si(&m["delay"]["high_to_low"], "s")?,
            });
        }
        for net in d.aliases.values() {
            if !net.contains('.') && !d.drivers.iter().any(|driver| &driver.net == net) {
                d.floating.insert(net.clone(), "Z".repeat(width(net)));
            }
        }
        d.prepare_probes(job)?;
        for bus in list(&job.spec["display_buses"]) {
            let name = text(&bus["name"]);
            ensure!(
                !d.channels().any(|n| n == name),
                "display_buses: signal name already in use {name}"
            );
            for bit in list(&bus["bits"]).map(text) {
                ensure!(
                    d.channels().any(|n| n == bit) && d.signal_width(bit) == 1,
                    "display_buses: expected a single digital signal, got {bit}"
                );
            }
        }
        Ok(d)
    }
    /// Find the next scheduled event without choosing a time grid.
    pub fn next_time(&self) -> f64 {
        self.drivers
            .iter()
            .filter_map(|d| d.queue.front().map(|e| e.0))
            .fold(f64::INFINITY, f64::min)
    }
    /// Standalone callers can edit the output list between calls. Preserve the
    /// last reported value for each retained name when its column moves.
    pub(crate) fn prepare_probes(&mut self, job: &Job) -> Result<()> {
        if self.probes.iter().map(|p| &p.name).eq(&job.digital) {
            return Ok(());
        }
        let mut probes = Vec::with_capacity(job.digital.len());
        for signal in &job.digital {
            ensure!(
                self.aliases.contains_key(signal) || self.aliases.values().any(|v| v == signal),
                "unknown digital channel {signal}"
            );
            probes.push(DigitalProbe {
                name: signal.clone(),
                net: self.aliases.get(signal).unwrap_or(signal).clone(),
                last: self
                    .probes
                    .iter()
                    .find(|p| &p.name == signal)
                    .and_then(|p| p.last.clone()),
            });
        }
        self.probes = probes;
        Ok(())
    }

    /// Resolve all drivers and dispatch only changes to consuming gates.
    pub fn settle(
        &mut self,
        t: f64,
        init: bool,
        limit: u64,
        job: &Job,
        out: &mut Output,
    ) -> Result<()> {
        self.prepare_probes(job)?;
        self.settle_prepared(t, init, limit, out)
    }

    /// The prepared simulation owns the output order, including independent aliases.
    pub(crate) fn settle_prepared(
        &mut self,
        t: f64,
        init: bool,
        limit: u64,
        out: &mut Output,
    ) -> Result<()> {
        out.attempt_time = Some(t);
        for delta in 0..limit {
            let mut values = self.sensors.clone();
            values.extend(self.floating.clone());
            let mut conflicts = std::collections::BTreeSet::new();
            for d in &mut self.drivers {
                while d.queue.front().is_some_and(|e| due(e.0, t)) {
                    d.value = d.queue.pop_front().unwrap().1
                }
                values
                    .entry(d.net.clone())
                    .and_modify(|v| {
                        if v.bytes()
                            .zip(d.value.bytes())
                            .any(|pair| matches!(pair, (b'0', b'1') | (b'1', b'0')))
                        {
                            conflicts.insert(d.net.clone());
                        }
                        *v = resolve(v, &d.value);
                    })
                    .or_insert_with(|| d.value.clone());
            }
            if !self.silent {
                for net in conflicts.difference(&self.conflicts) {
                    out.diagnostics.push(serde_json::json!({"severity":"warning","code":"DRIVER_CONFLICT","time_s":t,"message":format!("Opposing drivers on {net}"),"components":[],"nodes":[net],"action":"resolve X"}));
                }
                self.conflicts = conflicts;
            }
            for gate in &mut self.gates {
                if !(init && delta == 0)
                    && gate
                        .inputs
                        .values()
                        .all(|n| values.get(n) == self.nets.get(n))
                {
                    continue;
                }
                let inputs = gate
                    .inputs
                    .iter()
                    .map(|(pin, net)| (pin.clone(), get(&values, net)))
                    .collect();
                if let Some(m) = &mut gate.monitor {
                    m.update(&inputs, t, init, out);
                }
                let desired = gate.logic.evaluate(inputs, init);
                if gate.logic.released {
                    out.diagnostics.push(serde_json::json!({"severity":"warning","code":"SIMULTANEOUS_RELEASE","time_s":t,"message":format!("{}: simultaneous release",gate.id),"components":[gate.id],"nodes":[],"action":"apply release rule"}));
                }
                for (&index, want) in gate.drivers.iter().zip(desired) {
                    let driver = &mut self.drivers[index];
                    if driver.queue.front().is_some_and(|(_, v)| v == &want) {
                        continue;
                    }
                    driver.queue.clear();
                    if want == driver.value {
                        continue;
                    }
                    let delay = if init {
                        0.
                    } else if want == "1" {
                        gate.rise
                    } else if want == "0" {
                        gate.fall
                    } else {
                        gate.rise.max(gate.fall)
                    };
                    let delay = if !init && let Some(m) = &gate.monitor {
                        if want.bytes().all(|v| v == b'Z') {
                            m.disable.unwrap_or(delay)
                        } else if driver.value.bytes().all(|v| v == b'Z') {
                            m.enable.unwrap_or(delay)
                        } else {
                            delay
                        }
                    } else {
                        delay
                    };
                    driver.queue.push_back((t + delay, want));
                }
            }
            if !init {
                out.stats.events += values
                    .iter()
                    .filter(|(k, v)| self.nets.get(*k) != Some(*v))
                    .count() as u64;
            }
            self.nets = values;
            let settled = !due(self.next_time(), t);
            if (!init || settled) && !self.silent {
                for probe in &mut self.probes {
                    let name = &probe.name;
                    let value = self
                        .nets
                        .get(&probe.net)
                        .with_context(|| format!("unresolved digital signal {name}"))?;
                    if probe.last.as_ref() != Some(value) {
                        out.event(t, if init { 0 } else { delta }, name, value)?;
                        probe.last = Some(value.clone());
                    }
                }
            }
            if settled {
                return Ok(());
            }
        }
        let switching = self
            .drivers
            .iter()
            .filter(|d| d.queue.front().is_some_and(|e| due(e.0, t)))
            .map(|d| &d.net)
            .collect::<Vec<_>>();
        let involved = self
            .aliases
            .iter()
            .filter(|(_, net)| switching.contains(net))
            .map(|(pin, _)| pin.clone())
            .collect::<Vec<_>>();
        bail!(crate::SimulationError::DeltaLimit(
            crate::FailureDetail::pins(
                format!("logic failed to settle at {t} s near {involved:?}"),
                involved,
                t
            )
        ))
    }
    /// Advance a pure digital circuit directly from event to event.
    pub fn run(
        &mut self,
        job: &Job,
        out: &mut Output,
        cancel: &dyn crate::control::Control,
    ) -> Result<()> {
        self.prepare_probes(job)?;
        self.run_prepared(job, out, cancel, Limits::new(job)?)
    }

    /// Reuse the validated budget and delta limit for a prepared job.
    pub(crate) fn run_prepared(
        &mut self,
        job: &Job,
        out: &mut Output,
        cancel: &dyn crate::control::Control,
        lim: Limits,
    ) -> Result<()> {
        let mut time = 0.;
        for _ in 0..lim.budget {
            cancel.checkpoint(out)?;
            self.settle_prepared(time, time == 0., lim.delta, out)?;
            out.commit(time)?;
            let next = self.next_time();
            if next > job.stop {
                return out.commit(job.stop);
            }
            time = next;
        }
        bail!(crate::SimulationError::BudgetExceeded(
            "digital event limit".into()
        ))
    }
}
