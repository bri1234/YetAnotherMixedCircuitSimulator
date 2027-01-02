use super::*;
use serde_json::json;
#[test]
fn component_models_open_the_right_definition_and_preserve_drafts() {
    let mut run = crate::run::Run::default();
    run.load(Path::new("../examples/counter/simulation.yacs_sim"))
        .unwrap();
    let mut editor = Editor::default();
    let lang = Language::English;
    assert!(run.project.measurements.channels.model("R1").is_none());
    editor
        .open_model(run.project.measurements.channels.model("D1").unwrap(), lang)
        .unwrap();
    assert!(editor.document.file.ends_with("active.yacs_lib"));
    assert!(editor.tab == Tab::Curves);
    assert!(
        library::paths(&editor.document.parsed)[editor.selected].starts_with("/models/LED_demo/")
    );
    let draft = format!("  {}", editor.document.raw);
    editor.change(draft.clone());
    editor
        .open_model(run.project.measurements.channels.model("U1").unwrap(), lang)
        .unwrap();
    assert!(editor.tab == Tab::Source);
    assert_eq!(editor.document.raw, draft);
    assert_eq!(editor.jump_to, Some(draft.find("\"TTL_demo\"").unwrap()));
    editor.undo();
    assert_eq!(editor.document.raw, editor.document.original);

    for (project, id, key) in [
        ("quad", "U1A", "\"74HC00\""),
        ("digital", "U1", "NAND_ideal"),
    ] {
        run.load(Path::new(&format!(
            "../examples/{project}/simulation.yacs_sim"
        )))
        .unwrap();
        let source = run.project.measurements.channels.model(id).unwrap();
        editor.open_model(source, lang).unwrap();
        assert!(editor.tab == Tab::Source);
        let start = editor
            .document
            .raw
            .find(&format!("[models.{key}]"))
            .unwrap()
            + "[models.".len();
        assert_eq!(
            editor.jump_to,
            Some(editor.document.raw[..start].chars().count())
        );
    }
}

#[test]
fn invalid_library_preserves_draft() {
    let mut editor = Editor::default();
    editor
        .load(Path::new("../examples/models/analog.yacs_lib"))
        .unwrap();
    editor.change(format!("{}\n", editor.document.raw));
    let draft = editor.document.raw.clone();
    assert!(
        editor
            .load(Path::new("../examples/counter/simulation.yacs_sim"))
            .is_err()
    );
    assert_eq!(editor.document.raw, draft);
    assert!(editor.document.file.ends_with("analog.yacs_lib"));
    assert!(editor.document.error.is_empty());
    editor.undo();
    assert_eq!(editor.document.raw, editor.document.original);
}

#[test]
fn digital_library_previews_the_current_draft() {
    let mut editor = Editor::default();
    editor
        .load(Path::new("../examples/models/digital.yacs_lib_toml"))
        .unwrap();
    assert!(editor.tab == Tab::TruthTable);
    let ctx = Context::default();
    let render = |e: &mut Editor| {
        let _ = ctx.run(RawInput::default(), |ctx| {
            e.show(ctx, Language::German, &[])
        });
    };
    render(&mut editor);
    assert_eq!(editor.function, "NAND2");
    let table = editor.vectors.as_ref().unwrap().as_ref().unwrap();
    assert_eq!(table.rows().count(), 16);
    assert!(table.csv.starts_with("A,B,Y\n0,0,1\n"));
    assert!(table.rows().any(|r| r == "1,1,0"));
    assert!(table.rows().any(|r| r.starts_with("X,Z,")));
    editor.change(editor.document.raw.replace("!(A & B)", "A & B"));
    assert!(editor.vectors.is_none());
    render(&mut editor);
    assert!(
        editor
            .vectors
            .as_ref()
            .unwrap()
            .as_ref()
            .unwrap()
            .rows()
            .any(|r| r == "1,1,1")
    );
    editor.undo();
    assert!(editor.vectors.is_none());
}

#[test]
fn truth_table_pages_cover_the_csv() {
    let mut f = json!({"kind":"expression","inputs":["A","B","C"],"outputs":["Y"],"assign":{"Y":"A & B & C"}});
    let mut table = TruthTable::generate(&f).unwrap();
    assert_eq!(table.pages.len(), 4);
    let mut rows = Vec::new();
    for page in 1..=4 {
        table.page = page;
        rows.extend(table.rows().map(str::to_owned));
    }
    assert_eq!(rows.len(), 64);
    assert!(rows.iter().eq(table.csv.lines().skip(1)));
    f["inputs"] = json!(["A[3:0]"]);
    assert!(!logic::supports_vectors(&f));
    f["inputs"] = json!(["A", "B", "C", "D", "E", "F", "G", "H", "I"]);
    assert!(!logic::supports_vectors(&f));
    f["inputs"] = json!(["A"]);
    f["kind"] = json!("state_table");
    assert!(!logic::supports_vectors(&f));
}

/// Reject duplicate voltages, undo, save, reopen and compare the derivative.
#[test]
fn transactional() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("model.yacs_lib");
    fs::copy("../examples/models/analog.yacs_lib", &file).unwrap();
    let mut e = Editor::default();
    e.load(&file).unwrap();
    let p = "/models/D_demo/current";
    e.edit(p, 3, [0.4, 10.]).unwrap();
    assert!(
        e.document.error.contains("points[3]"),
        "{}",
        e.document.error
    );
    assert!(e.document.save().is_err());
    assert_eq!(e.document.original, fs::read_to_string(&file).unwrap());
    e.undo();
    e.edit(p, 3, [0.5, 12.]).unwrap();
    let sample = library::curve(&e.document.parsed, p).unwrap().at(0.52);
    e.document.save().unwrap();
    e.load(&file).unwrap();
    assert_eq!(
        sample,
        library::curve(&e.document.parsed, p).unwrap().at(0.52)
    );
    let ctx = Context::default();
    let output = ctx.run(RawInput::default(), |ctx| {
        e.show(ctx, Language::English, &[])
    });
    assert!(!output.shapes.is_empty());
}
/// Load each bundled model document through the editor.
#[test]
fn libraries() {
    for file in fs::read_dir("../examples/models").unwrap() {
        Editor::default().load(&file.unwrap().path()).unwrap();
    }
}
