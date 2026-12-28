//! Import drawings, reopen the independent project and check electrical behaviour.
use std::{fs, path::Path, sync::atomic::AtomicBool};
use yacs::{
    input::Job,
    spice::{Project, ltspice::VIEW},
};

const DIVIDER: &str = include_str!("../examples/ltspice/divider.asc");

fn import(temp: &Path, raw: &str) -> Job {
    let source = temp.join("input.ASC");
    fs::write(&source, raw).unwrap();
    let project = Project::read(&source).unwrap();
    let output = temp.join("project");
    project.save(&output).unwrap();
    assert_eq!(fs::read_to_string(source).unwrap(), raw);
    Job::load(&output.join("simulation.yacs_sim")).unwrap()
}

fn run(job: &Job, dir: &Path) -> Vec<Vec<f64>> {
    let out = dir.join("results");
    yacs::run(job, &out, &AtomicBool::new(false)).unwrap();
    fs::read_to_string(out.join("analog.csv"))
        .unwrap()
        .lines()
        .skip(1)
        .map(|row| row.split(',').map(|s| s.parse().unwrap()).collect())
        .collect()
}

#[test]
fn cli_divider() {
    let dir = tempfile::tempdir().unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_yacs"))
        .args(["import", "examples/ltspice/divider.asc", "--out"])
        .arg(dir.path())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(dir.path().join(VIEW).is_file());
    let job = Job::load(&dir.path().join("simulation.yacs_sim")).unwrap();
    assert_eq!(job.analog, ["V(in)", "V(out)"]);
    let rows = run(&job, dir.path());
    assert!(rows.len() > 50 && rows.iter().all(|r| (r[2] - 2.5).abs() < 1e-10));
}

#[test]
fn crossing_branch_and_remote_label() {
    let dir = tempfile::tempdir().unwrap();
    let raw = "Version 4
SHEET 1 800 600
WIRE 0 0 240 0
WIRE 112 -48 112 48
WIRE 160 0 160 32
FLAG 0 0 rail
FLAG 0 80 0
FLAG 112 -48 ctrl
FLAG 112 128 0
FLAG 160 112 0
FLAG 320 0 RAIL
FLAG 320 80 0
SYMBOL voltage 0 -16 R0
SYMATTR InstName V1
SYMATTR Value 5
SYMBOL voltage 112 32 R0
SYMATTR InstName V2
SYMATTR Value 2
SYMBOL res 144 16 R0
SYMATTR InstName R1
SYMATTR Value 1k
SYMBOL res 336 -16 M0
SYMATTR InstName R2
SYMATTR Value 2k
TEXT 0 180 Left 2 !.save V(ctrl) I(R1) I(R2)";
    let job = import(dir.path(), raw);
    let view = Project::read(&dir.path().join("input.ASC")).unwrap();
    let layout = view.ltspice_layout().unwrap();
    assert_eq!(layout.dots, [[160, 0]]);
    assert_ne!(layout.wires[0].1, layout.wires[1].1);
    let rows = run(&job, dir.path());
    assert_eq!(rows[0], [0., 2., 0.005, 0.0025]);
}

#[test]
fn local_symbol_and_mirror() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("custom.asy"),"Version 4\nSymbolType CELL\nSYMATTR Prefix R\nPIN 16 96 NONE 0\nPINATTR SpiceOrder 2\nPIN 16 16 NONE 0\nPINATTR SpiceOrder 1\n").unwrap();
    let raw = DIVIDER.replace("res 128 80 R270", "custom 128 48 M90");
    let job = import(dir.path(), &raw);
    assert_eq!(
        job.circuit["components"][1]["pins"],
        serde_json::json!({"p":"in","n":"out"})
    );
    assert_eq!(run(&job, dir.path())[0][2], 2.5);
}

#[test]
fn ltspice_legacy_encoding_and_startup() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("rc.asc");
    let text = DIVIDER
        .replace("res 288 96", "cap 288 112")
        .replace("WIRE 304 224 304 192", "WIRE 304 224 304 176")
        .replace("R2\nSYMATTR Value 1k", "C1\nSYMATTR Value 1µ")
        .replace("0 1m 0 10u", "1m startup");
    for bytes in [
        text.chars().map(|c| c as u8).collect::<Vec<_>>(),
        format!("\u{feff}{text}")
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect(),
    ] {
        fs::write(&path, bytes).unwrap();
        let parsed = Project::read(&path).unwrap();
        let out = tempfile::tempdir().unwrap();
        parsed.save(out.path()).unwrap();
        let job = Job::load(&out.path().join("simulation.yacs_sim")).unwrap();
        assert_eq!(job.circuit["components"][2]["value"], "1 uF");
        let samples = run(&job, out.path());
        assert_eq!(samples[0][1], 0.);
        // Exact RC response at one time constant, including the 20 µs ramp.
        let ramp = 20e-6_f64 / 1e-3;
        let expected = 5. * (1. - (-1_f64).exp() * ramp.exp_m1() / ramp);
        assert!((samples.last().unwrap()[2] - expected).abs() < 0.005);
    }
}

#[test]
fn switching_and_terminal_currents() {
    let dir = tempfile::tempdir().unwrap();
    let mut job = import(dir.path(), include_str!("../examples/ltspice/led.asc"));
    assert_eq!(
        job.lib["models"]["npn_demo"]["base_emitter_capacitance"],
        "20 pF"
    );
    job.analog = ["I(D1.A)", "I(Q1.C)", "I(Q1.B)", "I(Q1.E)", "I(R2.p)"]
        .map(String::from)
        .to_vec();
    let samples = run(&job, dir.path());
    assert!(samples.iter().any(|r| r[1] > 0.003));
    assert!(samples.last().unwrap()[1].abs() < 1e-6);
    for row in samples {
        assert!((row[2] + row[3] + row[4]).abs() < 1e-10);
        assert!((row[3] - row[5]).abs() < 1e-8);
    }
}

#[test]
fn reject_ambiguous_or_unsupported_inputs() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("case.asc");
    for (raw, needle) in [
        (DIVIDER.replace("res 288", "ind 288"), "ind.asy"),
        (
            DIVIDER.replace("res 288", "..\\unknown 288"),
            "invalid symbol path",
        ),
        (DIVIDER.replace("R270", "R45"), "orientation"),
        (DIVIDER.replace("144 64", "143 64"), "unconnected"),
        (format!("{DIVIDER}FLAG 304 64 in"), "conflicting"),
        (
            format!("{DIVIDER}TEXT 0 0 Left 2 !.include private.lib"),
            ".include",
        ),
        (format!("{DIVIDER}TEXT 0 0 Left 2 !.ac dec 10 1 10k"), ".ac"),
        (DIVIDER.replace("InstName R2", "InstName r1"), "duplicate"),
        (
            DIVIDER.replace("InstName R2", "SpiceLine tc=0\nSYMATTR InstName R2"),
            "unsupported parameter",
        ),
    ] {
        fs::write(&path, raw).unwrap();
        let e = Project::read(&path).err().unwrap();
        let msg = format!("{e:#}");
        assert!(msg.contains(needle), "{msg}");
    }
}
