//! Translate a small, explicit subset of SPICE model cards to board-level YACS models.
use super::syntax::params;
use anyhow::{Result, bail, ensure};
use serde_json::{Value, json};

/// Tabulate the static junction at 27 °C. Parameterizing by junction voltage
/// lets us include series resistance without solving an implicit equation here.
fn junction(is: f64, n: f64, rs: f64) -> Result<Value> {
    ensure!(
        is > 0. && n > 0. && rs >= 0.,
        "IS and N must be positive, RS must be non-negative"
    );
    let vt = 0.025_865 * n;
    let mut points = vec![[-1000. - rs * is, -is]];
    for i in -80..=400 {
        let exponent = i as f64 / 4.;
        let current = is * exponent.exp_m1();
        points.push([vt * exponent + rs * current, current]);
        if current >= 1. {
            break;
        }
    }
    let curve = json!({"interpolation":"pchip","units":["V","A"],"points":points,
        "extrapolation":{"lower":"tangent","upper":"tangent"},"constraints":["nondecreasing","passive"]});
    crate::spline::Curve::parse(&curve, "A", true, true)?;
    Ok(curve)
}

pub fn model(kind: &str, args: &[&str]) -> Result<Value> {
    let kind = kind.to_ascii_uppercase();
    let allowed: &[&str] = match kind.as_str() {
        "D" => &["IS", "N", "RS"],
        "NPN" => &["IS", "BF", "BR"],
        "NMOS" => &["LEVEL", "VTO", "KP", "IS"],
        _ => bail!(crate::InputKind::Unsupported.detail(format!(
            "unsupported .model type {kind}, expected D, NPN or NMOS"
        ))),
    };
    let p = params(args, allowed)?;
    let get = |key: &str, default| p.get(key).copied().unwrap_or(default);
    let source = "SPICE import, approximate static YACS model at 27 °C";
    Ok(match kind.as_str() {
        "D" => json!({"kind":"diode","pins":["A","K"],"source":source,
            "current":junction(get("IS",1e-14),get("N",1.),get("RS",0.))?}),
        "NPN" => {
            let bf = get("BF", 100.);
            let br = get("BR", 1.);
            ensure!(bf > 0. && br > 0., "BF and BR must be positive");
            let forward = bf / (1. + bf);
            json!({"kind":"npn","pins":["C","B","E"],"source":source,
                "junction":junction(get("IS",1e-16)/forward,1.,0.)?,
                "alpha_f":forward,"alpha_r":br/(1.+br)})
        }
        _ => {
            ensure!(get("LEVEL", 1.) == 1., "only NMOS LEVEL=1 is supported");
            let beta = get("KP", 2e-5);
            ensure!(beta > 0., "KP must be positive");
            json!({"kind":"nmos","pins":["D","G","S"],"source":source,
                "threshold":super::syntax::quantity(get("VTO",0.),"V"),"beta":beta,
                "body":junction(get("IS",1e-14),1.,0.)?})
        }
    })
}
