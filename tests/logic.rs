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
    let lib: Value = toml::from_str(include_str!("../examples/models/digital.toml")).unwrap();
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
    let lib: Value = toml::from_str(include_str!("../examples/models/storage.toml")).unwrap();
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
    let mut lib: Value = toml::from_str(include_str!("../examples/models/storage.toml")).unwrap();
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
