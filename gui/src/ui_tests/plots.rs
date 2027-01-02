use super::*;
use crate::i18n::Language;
/// Verify that result layouts keep traces in view.
#[test]
fn result_layouts_keep_traces_in_view() {
    use crate::panes::Layout;
    use eframe::egui::{Color32, Context, Pos2, RawInput, Rect, Shape, vec2};
    for locale in ["de", "en"] {
        let mut app = crate::App {
            preferences: Preferences::load(None, locale),
            ..Default::default()
        };
        app.perform(crate::Action::ResultDir(
            "../examples/divider/results".into(),
        ))
        .unwrap();
        for size in [vec2(760., 500.), vec2(1180., 650.), vec2(1600., 900.)] {
            let ctx = Context::default();
            crate::design::setup(&ctx);
            let screen = Rect::from_min_size(Pos2::ZERO, size);
            for mode in [Layout::Above, Layout::Left, Layout::Plots] {
                app.desktop.panes.layout = mode;
                let mut paint = || {
                    ctx.run(
                        RawInput {
                            screen_rect: Some(screen),
                            ..Default::default()
                        },
                        |ctx| app.show(ctx),
                    )
                };
                paint();
                let output = paint();
                let button = |label: &str| {
                    output
                        .shapes
                        .iter()
                        .find_map(|s| match &s.shape {
                            Shape::Text(t) if t.galley.text() == label => {
                                Some(t.visual_bounding_rect())
                            }
                            _ => None,
                        })
                        .unwrap_or_else(|| panic!("missing {label} at {size:?}"))
                };
                let l = app.preferences.language();
                assert!(screen.contains_rect(button(l.t("hide_all_traces"))));
                let channels = button(&format!(
                    "{} ({})",
                    l.t("channels"),
                    app.run.project.measurements.channel_count()
                ));
                // Font metrics determine whether the caption fits in narrow windows.
                let settings = if size.x == 760.
                    && output
                        .shapes
                        .iter()
                        .any(|s| matches!(&s.shape, Shape::Text(t) if t.galley.text() == "⚙"))
                {
                    button("⚙")
                } else {
                    button(&format!("⚙  {}", l.t("settings")))
                };
                assert!(screen.contains_rect(settings) && channels.right() < settings.left());
                assert!((settings.center().y - button(l.t("start")).center().y).abs() < 5.);
                let rows = output
                    .shapes
                    .iter()
                    .filter_map(|s| match &s.shape {
                        Shape::Rect(r) if r.fill == Color32::from_rgb(15, 24, 35) => {
                            Some(s.clip_rect.intersect(r.rect))
                        }
                        _ => None,
                    })
                    .collect::<Vec<_>>();
                assert_eq!(rows.len(), 2, "{size:?} {mode:?}");
                assert!(
                    rows.iter().all(|row| row.width() > 265.
                        && row.height() > 57.
                        && screen.contains_rect(*row)),
                    "{locale} {size:?} {mode:?} {rows:?}"
                );
                if size.x >= 1180. {
                    for key in ["plan_left", "plan_above", "plots_only", "sheet_only"] {
                        let name = app.preferences.language().t(key);
                        assert!(output.shapes.iter().any(|s| matches!(&s.shape, Shape::Text(t) if t.galley.text() == name && screen.contains_rect(t.visual_bounding_rect()))), "{name} {size:?}");
                    }
                }
            }
        }
    }
}

/// Verify that drag overlay split and save analog plots.
#[test]
fn drag_overlay_split_and_save_analog_plots() {
    use eframe::egui::{
        Color32, Context, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, Shape, vec2,
    };
    let ctx = Context::default();
    crate::design::setup(&ctx);
    let mut app = crate::App {
        preferences: Preferences::load(None, "de"),
        ..Default::default()
    };
    app.perform(crate::Action::ResultDir(
        "../examples/divider/results".into(),
    ))
    .unwrap();
    app.desktop.panes.layout = crate::panes::Layout::Plots;
    app.hide_left = true;
    let cursors = app.view.cursor;
    let selection = app.data.selection();
    let frame = |app: &mut crate::App, events| {
        ctx.run(
            RawInput {
                events,
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1100., 680.))),
                ..Default::default()
            },
            |ctx| app.show(ctx),
        )
    };
    let rows = |out: &eframe::egui::FullOutput| {
        out.shapes
            .iter()
            .filter_map(|s| match &s.shape {
                Shape::Rect(r) if r.fill == Color32::from_rgb(15, 24, 35) => Some(r.rect),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let label = |out: &eframe::egui::FullOutput, key: &str| {
        out.shapes
            .iter()
            .rev()
            .find_map(|s| match &s.shape {
                Shape::Text(t) if t.galley.text() == key => Some(t.visual_bounding_rect().center()),
                _ => None,
            })
            .unwrap_or_else(|| panic!("missing {key}"))
    };
    let mouse = |pos, button, pressed| {
        vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers: Modifiers::NONE,
            },
        ]
    };
    let primary = PointerButton::Primary;
    let drag = |app: &mut crate::App, from, to, hint: &str| {
        frame(app, mouse(from, primary, true));
        let preview = frame(app, vec![Event::PointerMoved(to)]);
        assert!(
            preview
                .shapes
                .iter()
                .any(|s| matches!(&s.shape,Shape::Text(t) if t.galley.text().contains(hint))),
            "missing preview {hint}"
        );
        frame(app, mouse(to, primary, false));
        frame(app, vec![])
    };
    frame(&mut app, vec![]);
    let initial = frame(&mut app, vec![]);
    assert_eq!(rows(&initial).len(), 2);
    let merged = drag(
        &mut app,
        label(&initial, "V(out)"),
        rows(&initial)[1].center(),
        "Hier zusammen anzeigen",
    );
    assert_eq!(rows(&merged).len(), 1);
    assert_eq!(
        app.run.project.spec["plot_groups"],
        serde_json::json!([["I(R1.p)", "V(out)"]])
    );
    assert_eq!(app.view.cursor, cursors);
    assert_eq!(app.data.selection(), selection);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("overlay.yacs_sim");
    app.run.project.save_as(&path).unwrap();
    app.run.load(&path).unwrap();
    assert_eq!(rows(&frame(&mut app, vec![])).len(), 1);
    let split = drag(
        &mut app,
        label(&merged, "V(out)"),
        rows(&merged)[0].center_top() + vec2(0., 2.),
        "Hier eigenes Diagramm",
    );
    assert_eq!(rows(&split).len(), 2);
    assert_eq!(
        app.run.project.spec["plot_groups"],
        serde_json::json!([["V(out)"], ["I(R1.p)"]])
    );
    let merged = drag(
        &mut app,
        label(&split, "I(R1.p)"),
        rows(&split)[0].center(),
        "Hier zusammen anzeigen",
    );
    let open_menu = |app: &mut crate::App, at| {
        frame(app, mouse(at, PointerButton::Secondary, true));
        frame(app, mouse(at, PointerButton::Secondary, false));
        frame(app, vec![])
    };
    let menu = open_menu(&mut app, label(&merged, "V(out)"));
    let at = label(&menu, "In eigenes Diagramm verschieben");
    for down in [true, false] {
        frame(&mut app, mouse(at, primary, down));
    }
    let split = frame(&mut app, vec![]);
    assert_eq!(rows(&split).len(), 2);
    let menu = open_menu(&mut app, label(&split, "V(out)"));
    let at = label(&menu, "In anderes Diagramm verschieben");
    frame(&mut app, vec![Event::PointerMoved(at)]);
    frame(&mut app, vec![]);
    let submenu = frame(&mut app, vec![]);
    let target = label(&submenu, "I(R1.p)");
    assert_ne!(target, label(&split, "I(R1.p)"));
    for down in [true, false] {
        frame(&mut app, mouse(target, primary, down));
    }
    let merged = frame(&mut app, vec![]);
    assert_eq!(rows(&merged).len(), 1);
    assert!(label(&merged, "2.50 V").x < rows(&merged)[0].center().x);
    assert!(label(&merged, "2.50 mA").x > rows(&merged)[0].center().x);
    let close = label(&merged, "×");
    for down in [true, false] {
        frame(&mut app, mouse(close, primary, down));
    }
    assert!(!app.data.analog[0].visible && app.data.analog[1].visible);
    app.perform(crate::Action::Recommend).unwrap();
    assert_eq!(rows(&frame(&mut app, vec![])).len(), 1);
    assert_eq!(app.view.cursor, cursors);
    assert_eq!(app.data.selection(), selection);
}

/// Verify that edit a bus on existing results without rerunning.
#[test]
fn edit_a_bus_on_existing_results_without_rerunning() {
    use eframe::egui::{Context, Event, Modifiers, PointerButton, RawInput};
    let ctx = Context::default();
    crate::design::setup(&ctx);
    let mut app = crate::App {
        preferences: Preferences::load(None, "de"),
        ..Default::default()
    };
    app.perform(crate::Action::ResultDir(
        "../examples/digital/results".into(),
    ))
    .unwrap();
    app.reset_channels(crate::channels::Selection::Clear);
    let labels = click(&ctx, &mut app, &["+ Bus", "a", "b"]);
    let pointer = |app: &mut crate::App, pos, button, pressed: Option<bool>| {
        let mut events = vec![Event::PointerMoved(pos)];
        if let Some(pressed) = pressed {
            events.push(Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers: Modifiers::NONE,
            });
        }
        let _ = ctx.run(
            RawInput {
                events,
                ..Default::default()
            },
            |ctx| app.show(ctx),
        );
    };
    let primary = PointerButton::Primary;
    pointer(&mut app, labels["a"], primary, Some(true));
    pointer(&mut app, labels["b"], primary, None);
    pointer(&mut app, labels["b"], primary, Some(false));
    click(&ctx, &mut app, &["Erstellen"]);
    assert_eq!(app.run.project.measurements.buses[0].bits, ["b", "a"]);
    assert_eq!(app.data.digital[3].at(0., 0, 2), "0x1");
    assert!(app.data.digital[..3].iter().all(|c| !c.visible));

    let menu = |app: &mut crate::App| {
        app.reset_channels(crate::channels::Selection::Clear);
        let pos = click(&ctx, app, &[])["Bus"];
        for pressed in [true, false] {
            pointer(app, pos, PointerButton::Secondary, Some(pressed));
        }
    };
    menu(&mut app);
    click(
        &ctx,
        &mut app,
        &["Bus bearbeiten", "Reihenfolge umkehren", "Übernehmen"],
    );
    assert_eq!(app.data.digital[3].at(0., 0, 2), "0x2");
    menu(&mut app);
    click(&ctx, &mut app, &["Bus löschen"]);
    assert_eq!(app.data.digital.len(), 3);
    assert!(app.run.project.measurements.buses.is_empty());
    assert!(app.run.project.spec.get("display_buses").is_none());
}

/// Verify that counter bus from recorded bits can be saved and hidden.
#[test]
fn counter_bus_from_recorded_bits_can_be_saved_and_hidden() {
    let ctx = eframe::egui::Context::default();
    crate::design::setup(&ctx);
    let mut app = crate::App {
        preferences: Preferences::load(None, "de"),
        ..Default::default()
    };
    app.perform(crate::Action::Example("counter")).unwrap();
    app.hide_left = false;
    let output = app.run.project.job().unwrap().digital;
    let labels = click(&ctx, &mut app, &["+ Bus", "Erstellen"]);
    assert!(labels.contains_key("U1.Q[3:0]"));
    let bus = &app.run.project.measurements.buses[0];
    assert_eq!(bus.bits, ["U1.Q0", "U1.Q1", "U1.Q2", "U1.Q3"]);
    assert_eq!(app.run.project.job().unwrap().digital, output);
    click(&ctx, &mut app, &["Dez"]);
    assert_eq!(app.run.project.measurements.buses[0].radix, 10);
    assert!(app.run.project.modified());

    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("bus.yacs_sim");
    app.run.project.save_as(&file).unwrap();
    assert!(!app.run.project.modified());
    app.run.load(&file).unwrap();
    let job = app.run.project.job().unwrap();
    let results = dir.path().join("output");
    yacs::run(&job, &results, &std::sync::atomic::AtomicBool::new(false)).unwrap();
    app.data = crate::Data::open(&results).unwrap();
    app.run.project.measurements.apply_to(&mut app.data);
    let bus = app.data.digital.last().unwrap();
    assert_eq!(bus.name, "U1.Q[3:0]");
    assert!(bus.visible);
    assert!(bus.events.iter().any(|e| e.2 == "0010"));
    assert_eq!(bus.radix(2), 10);
    assert_eq!(app.data.selection(), app.run.project.measurements.visible);
    app.reset_channels(crate::channels::Selection::Clear);
    assert!(!app.data.digital.last().unwrap().visible);
    assert_eq!(app.run.project.measurements.channel_count(), 0);
    app.reset_channels(crate::channels::Selection::Restore);
    assert!(app.data.digital.last().unwrap().visible);
}

/// Verify that hide all traces clears the plot without losing recordings.
#[test]
fn hide_all_traces_clears_the_plot_without_losing_recordings() {
    let ctx = eframe::egui::Context::default();
    crate::design::setup(&ctx);
    let mut app = crate::App {
        preferences: Preferences::load(None, "de"),
        ..Default::default()
    };
    let dir = Path::new("../examples/divider/results");
    app.perform(crate::Action::ResultDir(dir.into())).unwrap();
    app.desktop.panes.layout = crate::panes::Layout::Plots;
    app.hide_left = true;
    app.comparison = Some(crate::Data::open(dir).unwrap().into());
    app.data.digital = crate::Data::open(Path::new("../examples/digital/results"))
        .unwrap()
        .digital;
    app.data
        .component_voltage("U(R2)", &app.run.project.measurements.channels);
    app.data.set_visible("U(R2)", true);
    app.data.difference(0, 2);
    app.run.project.measurements.visible = app.data.selection();
    assert_eq!(app.data.analog.len(), 4);
    let original = app.run.project.spec.clone();
    let cursors = app.view.cursor;
    let labels = click(&ctx, &mut app, &["Alle ausblenden"]);
    assert!(labels.contains_key(Language::German.t("no_traces")));
    assert!(
        app.data
            .analog
            .iter()
            .all(|c| !c.visible && !c.points.is_empty())
    );
    assert!(
        app.data
            .digital
            .iter()
            .all(|c| !c.visible && !c.events.is_empty())
    );
    assert_eq!(app.run.project.measurements.channel_count(), 0);
    assert_eq!(app.run.project.measurements.visible, app.data.selection());
    assert_eq!(app.run.project.spec, original);
    assert_eq!(app.view.cursor, cursors);
    app.perform(crate::Action::Recommend).unwrap();
    assert!(app.data.analog[0].visible);
}

/// Verify that close trace keeps samples selection and cursors in sync.
#[test]
fn close_trace_keeps_samples_selection_and_cursors_in_sync() {
    for fixture in ["divider", "digital"] {
        let ctx = eframe::egui::Context::default();
        crate::design::setup(&ctx);
        let dir = Path::new("../examples").join(fixture).join("results");
        let mut app = crate::App::default();
        app.perform(crate::Action::ResultDir(dir.clone())).unwrap();
        app.desktop.panes.layout = crate::panes::Layout::Plots;
        app.hide_left = true;
        let original = app.data.selection();
        let cursors = app.view.cursor;
        let count = app.run.project.measurements.channel_count();
        let last_visible = |d: &crate::Data| {
            if fixture == "divider" {
                let c = d.analog.last().unwrap();
                assert!(!c.points.is_empty());
                c.visible
            } else {
                let c = d.digital.last().unwrap();
                assert!(!c.events.is_empty());
                c.visible
            }
        };
        // The last × belongs to the last comparison row, then to its current signal.
        app.comparison = Some(crate::Data::open(&dir).unwrap().into());
        click(&ctx, &mut app, &["×"]);
        let comparison = app.comparison.as_ref().unwrap();
        if fixture == "divider" {
            assert!(
                !comparison
                    .curve(app.data.analog.last().unwrap())
                    .unwrap()
                    .visible
            );
        } else {
            assert!(
                !comparison
                    .lane(&app.data.digital.last().unwrap().name)
                    .unwrap()
                    .visible
            );
        }
        assert!(last_visible(&app.data));
        assert_eq!(app.run.project.measurements.visible, original);
        click(&ctx, &mut app, &["×"]);
        assert!(!last_visible(&app.data));
        assert_eq!(app.run.project.measurements.channel_count(), count - 1);
        assert_eq!(app.run.project.measurements.visible, app.data.selection());
        assert_eq!(app.view.cursor, cursors);
        app.perform(crate::Action::Recommend).unwrap();
        assert!(last_visible(&app.data));
        assert_eq!(app.data.selection(), original);
    }
}

/// Verify that switch layout and compare without changing probes or cursors.
#[test]
fn switch_layout_and_compare_without_changing_probes_or_cursors() {
    use crate::panes::Layout;
    let ctx = eframe::egui::Context::default();
    crate::design::setup(&ctx);
    let mut app = crate::App {
        preferences: Preferences::load(None, "de"),
        ..Default::default()
    };
    let dir = Path::new("../examples/divider/results");
    app.perform(crate::Action::ResultDir(dir.into())).unwrap();
    app.previous = Some(dir.into());
    let cursors = app.view.cursor;
    let spec = app.run.project.spec.clone();
    let initial = click(&ctx, &mut app, &[]);
    for key in ["Modelleditor", "Programmeinstellungen…"] {
        assert!(!initial.contains_key(key));
    }
    for (label, mode) in [
        ("Plan oben", Layout::Above),
        ("Nur Schaltplan", Layout::Sheet),
        ("Nur Kurven", Layout::Plots),
        ("Plan links", Layout::Left),
    ] {
        let labels = click(&ctx, &mut app, &[label]);
        assert_eq!(app.desktop.panes.layout, mode);
        assert_eq!(
            labels.contains_key("Zeitachse zurücksetzen"),
            mode != Layout::Sheet
        );
        assert_eq!(
            labels.contains_key("Blatt einpassen"),
            mode != Layout::Plots
        );
    }
    let labels = click(&ctx, &mut app, &["Ansicht", "Mit vorigem Lauf vergleichen"]);
    assert!(labels.contains_key("Vorher · V(out)"));
    assert_eq!(app.view.cursor, cursors);
    assert_eq!(app.run.project.spec, spec);
}
