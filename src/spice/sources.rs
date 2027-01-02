//! Translate transient analysis and independent source cards.
use super::syntax::{number, positive, quantity};
use anyhow::{Result, bail, ensure};
use serde_json::{Value, json};

pub struct Transient {
    pub stop: f64,
    pub step: f64,
    pub max: f64,
    pub uic: bool,
    pub uniform: bool,
}
impl Default for Transient {
    fn default() -> Self {
        Self {
            stop: 1e-3,
            step: 1e-5,
            max: 1e-5,
            uic: false,
            uniform: false,
        }
    }
}
impl Transient {
    pub fn parse(args: &[&str]) -> Result<Self> {
        let uic = args.last().is_some_and(|s| s.eq_ignore_ascii_case("uic"));
        let args = &args[..args.len() - usize::from(uic)];
        ensure!(
            (1..=4).contains(&args.len()),
            "expected .tran [step] stop [0 [max_step]] [UIC]"
        );
        let stop = positive(args.get(1).unwrap_or(&args[0]))?;
        let step = if args.len() == 1 {
            0.
        } else {
            number(args[0])?
        };
        ensure!(step >= 0., "negative .tran step");
        if let Some(start) = args.get(2) {
            ensure!(
                number(start)? == 0.,
                crate::InputKind::Unsupported.detail("unsupported .tran start, expected 0")
            )
        }
        let uniform = step > 0.;
        let step = if uniform { step } else { stop / 100. };
        let max = match args.get(3) {
            Some(v) => positive(v)?,
            None => step.min(stop / 50.),
        };
        Ok(Self {
            stop,
            step,
            max,
            uic,
            uniform,
        })
    }

    pub fn job(&self, probes: Vec<String>) -> Value {
        let mut job = json!({"schema_version":1,"circuit":"circuit.yacs_ckt",
            "analysis":{"kind":"transient","method":"backward_euler",
                "initial":if self.uic {"specified"}else{"operating_point"},
                "stop":quantity(self.stop,"s"),"max_step":quantity(self.max,"s")},
            "output":{"format":"csv","sampling":"adaptive","analog":probes,"digital":[]}});
        if self.uniform {
            job["output"]["sampling"] = json!("uniform");
            job["output"]["interval"] = json!(quantity(self.step, "s"));
        }
        job
    }

    pub fn waveform(&self, args: &[&str], unit: &str) -> Result<Value> {
        // A separate DC bias is representable only when it matches the
        // time-zero value used by the YACS operating-point solver.
        let transient = args
            .iter()
            .position(|v| matches!(v.to_ascii_uppercase().as_str(), "SIN" | "PULSE" | "PWL"))
            .unwrap_or(0);
        let (prefix, args) = args.split_at(transient);
        let bias = match prefix {
            [] => None,
            [value] => Some(number(value)?),
            [dc, value] if dc.eq_ignore_ascii_case("dc") => Some(number(value)?),
            _ => bail!(
                crate::InputKind::Unsupported
                    .detail(format!("unsupported source bias '{}'", prefix.join(" ")))
            ),
        };
        let Some((kind, rest)) = args.split_first() else {
            bail!("missing source value")
        };
        let values = || rest.iter().map(|s| number(s)).collect::<Result<Vec<_>>>();
        let wave = match kind.to_ascii_uppercase().as_str() {
            "PULSE" => {
                let v = values()?;
                ensure!(
                    (2..=7).contains(&v.len()),
                    "expected PULSE(low high [delay rise fall width period])"
                );
                let get = |i, default| v.get(i).copied().filter(|x| *x != 0.).unwrap_or(default);
                let rise = get(3, self.step);
                let fall = get(4, self.step);
                let width = get(5, self.stop);
                let delay = get(2, 0.);
                ensure!(delay >= 0., "negative PULSE delay");
                let period = get(6, (rise + width + fall).max(self.stop));
                json!({"kind":"pulse","low":quantity(v[0],unit),"high":quantity(v[1],unit),
                    "delay":quantity(delay,"s"),"rise":quantity(rise,"s"),"fall":quantity(fall,"s"),
                    "width":quantity(width,"s"),"period":quantity(period,"s")})
            }
            "PWL" => {
                let v = values()?;
                ensure!(
                    v.len() >= 4 && v.len() % 2 == 0,
                    "expected PWL(time value time value ...)"
                );
                let mut points: Vec<_> = v.as_chunks::<2>().0.to_vec();
                if v[0] > 0. {
                    points.insert(0, [0., v[1]])
                }
                json!({"kind":"pwl","units":["s",unit],"points":points})
            }
            "SIN" => {
                let v = values()?;
                ensure!(
                    (3..=6).contains(&v.len()),
                    "expected SIN(offset amplitude frequency [delay damping phase])"
                );
                let delay = v.get(3).copied().unwrap_or_default();
                ensure!(delay >= 0. && v[2] > 0., "invalid SIN frequency or delay");
                json!({"kind":"sine","offset":quantity(v[0],unit),"amplitude":quantity(v[1],unit),
                    "frequency_hz":v[2],"delay":quantity(delay,"s"),"damping":v.get(4).copied().unwrap_or_default(),
                    "phase_deg":v.get(5).copied().unwrap_or_default()})
            }
            "DC" if rest.len() == 1 => json!({"kind":"dc","value":quantity(number(rest[0])?,unit)}),
            _ if rest.is_empty() => json!({"kind":"dc","value":quantity(number(kind)?,unit)}),
            _ => bail!(crate::InputKind::Unsupported.detail(format!(
                "unsupported source specification '{}', expected DC, SIN, PULSE or PWL",
                args.join(" ")
            ))),
        };
        let compiled = crate::wave::Wave::parse(&wave, unit)?;
        if let Some(bias) = bias {
            let initial = compiled.at(0.).0;
            ensure!(
                (bias - initial).abs() <= 1e-12 * bias.abs().max(initial.abs()).max(1.),
                "DC bias differs from the transient value at time zero"
            );
        }
        Ok(wave)
    }
}
