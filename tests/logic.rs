//! Independent digital conformance vectors.
use serde_json::{Value, json};
use yacs::logic::{Function, Words};
/// Prepare symbolic inputs from a string of scalar bits.
fn inputs(names: &[&str], bits: &str) -> Words {
    names
        .iter()
        .zip(bits.chars())
        .map(|(p, c)| (p.to_string(), c.to_string()))
        .collect()
}
/// Exercise all sixteen four-valued combinations.
#[test]
fn nand() {
    let lib: Value =
        toml::from_str(include_str!("../examples/models/digital.yacs_lib_toml")).unwrap();
    let builtin = json!({"op":"nand","inputs":["A","B"],"output":"Y"});
    for f in [
        &lib["functions"]["NAND2"],
        &lib["functions"]["NAND2_table"],
        &builtin,
    ] {
        let mut gate = Function::compile(f, &["A".into(), "B".into(), "Y".into()]).unwrap();
        for a in "01XZ".chars() {
            for b in "01XZ".chars() {
                let pair = format!("{a}{b}");
                let expected = if pair.contains('0') {
                    "1"
                } else if pair == "11" {
                    "0"
                } else {
                    "X"
                };
                assert_eq!(gate.evaluate(inputs(&["A", "B"], &pair), false), [expected]);
            }
        }
    }
}
/// Reject contradictory rows and gaps.
#[test]
fn incomplete() {
    for rows in [json!(["0 | 1"]), json!(["0 | 0", "- | 1"])] {
        assert!(
            Function::compile(
                &json!({"kind":"truth_table","inputs":["A"],"outputs":["Y"],"rows":rows}),
                &["A".into(), "Y".into()]
            )
            .is_err()
        );
    }
}
/// Check asynchronous set, capture and simultaneous release.
#[test]
fn flipflop() {
    let lib: Value =
        toml::from_str(include_str!("../examples/models/storage.yacs_lib_toml")).unwrap();
    let pins = ["PRE_N", "CLR_N", "CLK", "D", "Q", "QN"];
    let mut ff = Function::compile(&lib["functions"]["DFF74"], &pins.map(String::from)).unwrap();
    for (bits, state) in [
        ("0100", "10"),
        ("1100", "10"),
        ("1110", "01"),
        ("0010", "11"),
        ("1110", "XX"),
    ] {
        assert_eq!(ff.evaluate(inputs(&pins, bits), false).concat(), state);
    }
}
/// Distinguish asynchronous and synchronous counter reset.
#[test]
fn count() {
    let mut lib: Value =
        toml::from_str(include_str!("../examples/models/storage.yacs_lib_toml")).unwrap();
    let pins = [
        "CLK", "CLR_N", "LOAD_N", "ENP", "ENT", "D[3:0]", "Q[3:0]", "RCO",
    ];
    for mode in ["asynchronous", "synchronous"] {
        let def = &mut lib["functions"]["COUNT161"];
        def["reset"]["mode"] = json!(mode);
        let mut counter = Function::compile(def, &pins.map(String::from)).unwrap();
        for (bits, q) in [
            ("01111", "XXXX"),
            ("10111", "0000"),
            ("01111", "0000"),
            ("11111", "0001"),
            ("01011", "0001"),
            ("11011", "1111"),
            (
                "00111",
                if mode == "asynchronous" {
                    "0000"
                } else {
                    "1111"
                },
            ),
        ] {
            let mut v = inputs(&pins, bits);
            v.insert("D[3:0]".into(), "1111".into());
            assert_eq!(counter.evaluate(v, false)[0], q);
        }
    }
}

/// Select a known subrange despite unrelated unknown bus bits.
#[test]
fn slices_and_unknown_clock() {
    let mut def = json!({"kind":"expression","inputs":["D[7:0]"],"outputs":["Q[2:0]"],"assign":{"Q[2:0]":"D[5:3]"}});
    let pins = ["D[7:0]".into(), "Q[2:0]".into()];
    let mut model = Function::compile(&def, &pins).unwrap();
    let data = Words::from([("D[7:0]".into(), "XZ101XZX".into())]);
    assert_eq!(model.evaluate(data, false), ["101"]);
    def["assign"]["Q[2:0]"] = json!("D[8:6]");
    assert!(Function::compile(&def, &pins).is_err());
    let lib: Value =
        toml::from_str(include_str!("../examples/models/storage.yacs_lib_toml")).unwrap();
    let pins = ["PRE_N", "CLR_N", "CLK", "D", "Q", "QN"];
    let mut ff = Function::compile(&lib["functions"]["DFF74"], &pins.map(String::from)).unwrap();
    assert_eq!(ff.evaluate(inputs(&pins, "1001"), true), ["0", "1"]);
    assert_eq!(ff.evaluate(inputs(&pins, "11X1"), false), ["X", "X"]);
}

/// Confirm exact knots, monotonicity and continuity of cubic slopes against a linear reference.
#[test]
fn curve_interpolation() {
    let points = [(0.4, 1e-6), (0.5, 10e-6), (0.6, 500e-6), (0.7, 0.01)];
    let linear = yacs::spline::Curve::new(&points, true, true).unwrap();
    let cubic = yacs::spline::Curve::new(&points, false, true).unwrap();
    for (x, y) in points {
        assert!((linear.at(x).0 - y).abs() < 1e-16);
        assert!((cubic.at(x).0 - y).abs() < 1e-16);
        assert!((cubic.at(x - 1e-11).1 - cubic.at(x + 1e-11).1).abs() < 1e-8);
    }
    for k in 0..=3000 {
        assert!(cubic.at(0.4 + 0.0001 * k as f64).1 >= -1e-15);
    }
    assert!((linear.at(0.55).0 - cubic.at(0.55).0).abs() > 1e-6);
}
