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
    let sim = dir.path().join("simulation.yacs_sim");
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
    let job = yacs::input::Job::load(&tmp.path().join("simulation.yacs_sim")).unwrap();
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

/// Compare both paths using two real sheets with identical local labels.
#[test]
#[ignore = "Requires KiCad 10 or 11"]
fn live_hierarchy() {
    let saved = import(Path::new("examples/kicad/hierarchy.xml")).unwrap();
    let live = import(Path::new("examples/kicad/hierarchy.kicad_sch")).unwrap();
    assert_eq!(live, saved);
    let dir = tempfile::tempdir().unwrap();
    write_project(dir.path(), &live).unwrap();
    let job = yacs::input::Job::load(&dir.path().join("simulation.yacs_sim")).unwrap();
    assert_eq!(job.circuit["components"].as_array().unwrap().len(), 11);
    assert!(job.analog.contains(&"V(Left_2f_node1)".to_string()));
    assert!(job.analog.contains(&"V(Right_2f_node1)".to_string()));
    yacs::run(
        &job,
        &dir.path().join("run"),
        &std::sync::atomic::AtomicBool::new(false),
    )
    .unwrap();
}
/// Import transistor terminal order from explicit KiCad simulation fields.
#[test]
fn assignments() {
    let xml = r#"<export><tool>Eeschema 10.0.3</tool>
    <comp ref="Q1"><value>generic</value><fields><field name="YACS_Model">NPN_demo</field><field name="YACS_Pins">E B C</field></fields></comp>
    <net name="GND"><node ref="Q1" pin="1"/></net>
    <net name="b"><node ref="Q1" pin="2"/></net>
    <net name="out"><node ref="Q1" pin="3"/></net></export>"#;
    let c = yacs::kicad::from_xml(xml).unwrap();
    assert_eq!(c["components"][0]["pins"]["C"], "out");
    assert!(yacs::kicad::from_xml(&xml.replace("E B C", "B B C")).is_err());
    assert!(yacs::kicad::from_xml(&xml.replace("10.0.3", "9.0.0")).is_err());
}
/// Re-import preserves unambiguous local changes and blocks competing edits.
#[test]
fn local_settings() {
    let src = Path::new("examples/kicad/divider.xml");
    let mut c = import(src).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    write_project(tmp.path(), &c).unwrap();
    let file = tmp.path().join("circuit.yacs_ckt");
    c["components"][0]["value"] = serde_json::json!("3 kOhm");
    fs::write(&file, serde_json::to_vec_pretty(&c).unwrap()).unwrap();
    refresh(src, tmp.path()).unwrap();
    assert_eq!(c, yacs::input::read(&file, "circuit").unwrap());
    let other = tmp.path().join("changed.xml");
    fs::write(
        &other,
        fs::read_to_string(src)
            .unwrap()
            .replace("1k</value>", "2k</value>"),
    )
    .unwrap();
    assert!(refresh(&other, tmp.path()).is_err());
    assert_eq!(c, yacs::input::read(&file, "circuit").unwrap());
}

/// A missing library after a valid one must leave no partial project.
#[test]
fn failed_import_keeps_destination_empty() {
    let dir = tempfile::tempdir().unwrap();
    let mut net = import(Path::new("examples/kicad/divider.xml")).unwrap();
    net["libraries"] = serde_json::json!(["analog.yacs_lib", "missing"]);
    assert!(write_project(dir.path(), &net).is_err());
    assert_eq!(dir.path().read_dir().unwrap().count(), 0);
}
