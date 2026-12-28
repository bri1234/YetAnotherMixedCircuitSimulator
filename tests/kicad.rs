//! Connectivity checks using a KiCad 10 export and an optional installed CLI.
use std::{fs, path::Path};
use yacs::kicad::{import, refresh, write_project};
/// Import a two-resistor circuit and re-read it without altering its job.
#[test]
fn divider() {
    let xml = Path::new("examples/kicad/divider.xml");
    let net = import(xml).unwrap();
    let dir = tempfile::tempdir().unwrap();
    write_project(dir.path(), &net).unwrap();
    let sim = dir.path().join("simulation.json");
    let job = fs::read(&sim).unwrap();
    let changed = dir.path().join("new.xml");
    fs::write(
        &changed,
        fs::read_to_string(xml)
            .unwrap()
            .replacen("<value>1k</value>", "<value>2k</value>", 1),
    )
    .unwrap();
    assert_eq!(refresh(&changed, dir.path()).unwrap().len(), 1);
    assert_eq!(fs::read(&sim).unwrap(), job);
    fs::write(
        &changed,
        fs::read_to_string(xml).unwrap().replace("/out", "/dropped"),
    )
    .unwrap();
    assert!(refresh(&changed, dir.path()).is_err());
}
/// Hierarchical names and the four units of a package must survive XML import.
#[test]
fn hierarchy() {
    let mut xml = String::from(
        "<export><tool>Eeschema 10.0.3</tool><comp ref='U1'><value>74HC00</value></comp>",
    );
    for pin in 1..=14 {
        let net = match pin {
            7 => "GND".into(),
            1 => "/a/node".into(),
            2 => "/b/node".into(),
            _ => format!("net{pin}"),
        };
        xml += &format!("<net name='{net}'><node pin='{pin}' ref='U1'/></net>");
    }
    xml += "</export>";
    let net = yacs::kicad::from_xml(&xml).unwrap();
    assert_ne!(
        net["components"][0]["pins"]["1"],
        net["components"][0]["pins"]["2"]
    );
    let tmp = tempfile::tempdir().unwrap();
    write_project(tmp.path(), &net).unwrap();
    let job = yacs::input::Job::load(&tmp.path().join("simulation.json")).unwrap();
    assert_eq!(job.circuit["components"].as_array().unwrap().len(), 4);
}
/// Compare an installed KiCad CLI with the saved XML reference.
#[test]
#[ignore = "Requires KiCad 10 or 11"]
fn live_export() {
    assert_eq!(
        import(Path::new("examples/kicad/divider.kicad_sch")).unwrap(),
        import(Path::new("examples/kicad/divider.xml")).unwrap()
    );
}
