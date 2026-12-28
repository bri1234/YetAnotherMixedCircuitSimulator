//! SPICE imports are standalone projects. Check actual solver results after reloading.
use std::{fs, path::Path, sync::atomic::AtomicBool};
use yacs::{
    input::Job,
    spice::{Project, supports},
};

fn simulate(raw: &str) -> (Job, Vec<Vec<f64>>) {
    let temp = tempfile::tempdir().unwrap();
    Project::parse(raw).unwrap().save(temp.path()).unwrap();
    let job = Job::load(&temp.path().join("simulation.yacs_sim")).unwrap();
    let out = temp.path().join("out");
    yacs::run(&job, &out, &AtomicBool::new(false)).unwrap();
    let samples = fs::read_to_string(out.join("analog.csv"))
        .unwrap()
        .lines()
        .skip(1)
        .map(|r| r.split(',').map(|s| s.parse().unwrap()).collect())
        .collect();
    (job, samples)
}

#[test]
fn rc_charge() {
    let (job, rows) = simulate(include_str!("../examples/spice/rc.cir"));
    assert_eq!(job.analog, ["V(in)", "V(out)", "I(R1.p)"]);
    assert_eq!(rows.len(), 501);
    for r in rows {
        assert!((r[2] - 5. * (1. - (-1000. * r[0]).exp())).abs() < 0.005);
        assert!((r[3] - (5. - r[2]) / 1000.).abs() < 1e-10);
    }
}

#[test]
fn divider_and_units() {
    let (job, rows) = simulate(
        "\u{feff}Voltage divider\r\nVcc /V+ 0 10V\nR1 /v+ Out 1MegOhm ; input\nR2 out GND 1e6\nI1 0 foo 1mA\nR3 foo 0 1M\n.PRINT tran V(out) I(VCC) v(foo)\n.end",
    );
    assert_eq!(job.analog, ["V(Out)", "I(Vcc.p)", "V(foo)"]);
    assert_eq!(job.stop, 0.001);
    let r = &rows[0];
    assert!(
        (r[1] - 5.).abs() < 1e-10 && (r[2] + 5e-6).abs() < 1e-12 && (r[3] - 1e-6).abs() < 1e-12
    );
}

#[test]
fn no_title_and_named_source() {
    let (job, rows) = simulate("Vcc in GND DC 5\nRload IN 0 1k\n.tran 1m");
    assert_eq!(job.analog, ["V(in)"]);
    assert_eq!(rows[0][1], 5.);
    assert!(Project::parse("Rload in 0 bad\nVcc in 0 5").is_err());
}

#[test]
fn source_waveforms() {
    let (job, rows) = simulate(
        "V1 a 0 DC 0 PULSE(0 5 1u 1u\n+ 2u 3u 10u)\nI2 0 b PWL(0,0 5u,1m)\nR1 b 0 1K\nV3 c 0 SIN(1 2 50kHz)\n.tran 1us 10us 0 100ns\n.save all",
    );
    assert!((job.max_step - 1e-7).abs() < 1e-18);
    assert!((rows[6][1] - 2.5).abs() < 1e-6);
    assert!((rows[3][2] - 0.6).abs() < 1e-6);
    assert!((rows[5][3] - 3.).abs() < 0.002);
}

#[test]
fn semiconductor_models() {
    let (job, rows) = simulate(
        "* static semiconductor check\nV1 in 0 5\nR1 in a 1k\nD1 a 0 small\nV2 gate 0 2\nM1 in gate 0 0 sw W=10u L=5u\nQ1 in 0 0 qmod\n.model Small D(IS=1e-12 N=1 RS=1)\n.model sw NMOS (LEVEL=1 KP=1m VTO=1)\n.model qmod NPN (BF=99)\n.save V(a) I(d1) I(m1)\n.tran 10u 1m",
    );
    assert_eq!(job.analog, ["V(a)", "I(D1.A)", "I(M1.D)"]);
    assert!((0.55..0.61).contains(&rows[0][1]), "{:?}", rows[0]);
    assert!((rows[0][2] - (5. - rows[0][1]) / 1000.).abs() < 1e-8);
    assert!((rows[0][3] - 0.001).abs() < 1e-10);
}

#[test]
fn invalid_cards() {
    for (line, keyword) in [
        ("L1 a 0 10m", "L1"),
        ("V2 a 0 DC 3 SIN(0 1 1k)", "bias"),
        ("R1 a 0 {r}", "{r}"),
        ("V2 b 0 1e-999", "out of range"),
        ("X1 a 0 ext", "X1"),
        (".include local.lib", ".include"),
        (".control", ".control"),
        (".ac dec 10 1 1Meg", ".ac"),
        (".tran 1u 1m 1u", "start"),
        ("V2 a 0 PWL(0 1 0 3)", "coordinates"),
        ("v1 a 0 2", "duplicate"),
        ("D1 a 0 missing", "unknown model"),
        (".model d1 D (BV=10)", "BV"),
        ("M1 a 0 a 0 m", "bulk"),
        (".save V(missing)", "probe"),
        ("C1 a 0 1u IC=2", "UIC"),
        ("R2 a 0 -1", "positive"),
    ] {
        let err = Project::parse(&format!("* test\nV1 a 0 5\n{line}\n.end"))
            .err()
            .unwrap();
        let msg = format!("{err:#}");
        assert!(msg.contains("line 3") && msg.contains(keyword), "{msg}");
    }
}

#[test]
fn cli_import_and_no_overwrite() {
    for name in ["a.cir", "b.SP", "c.spice", "d.NET"] {
        assert!(supports(Path::new(name)))
    }
    assert!(!supports(Path::new("e.xml")));
    let dir = tempfile::tempdir().unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_yacs"))
        .args(["import", "examples/spice/rc.cir", "--out"])
        .arg(dir.path())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let before = fs::read(dir.path().join("circuit.yacs_ckt")).unwrap();
    assert!(
        Project::parse("V1 a 0 5")
            .unwrap()
            .save(dir.path())
            .is_err()
    );
    assert_eq!(
        fs::read(dir.path().join("circuit.yacs_ckt")).unwrap(),
        before
    );
}
