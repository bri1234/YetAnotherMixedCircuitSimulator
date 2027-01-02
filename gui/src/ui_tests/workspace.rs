use super::*;
/// Verify that workspace and editor labels fit small windows.
#[test]
fn workspace_and_editor_labels_fit_small_windows() {
    use eframe::egui::{Context, Pos2, RawInput, Rect, Shape, vec2};
    for locale in ["de", "en"] {
        let mut app = crate::App {
            preferences: Preferences::load(None, locale),
            ..Default::default()
        };
        app.load_job(Path::new("../examples/counter/simulation.yacs_sim"))
            .unwrap();
        let lang = app.preferences.language();
        for size in [vec2(760., 500.), vec2(1180., 650.)] {
            let ctx = Context::default();
            crate::design::setup(&ctx);
            let screen = Rect::from_min_size(Pos2::ZERO, size);
            for editor in [false, true] {
                let mut frame = || {
                    ctx.run(
                        RawInput {
                            screen_rect: Some(screen),
                            ..Default::default()
                        },
                        |ctx| {
                            if editor {
                                app.editor.show(ctx, lang, &[])
                            } else {
                                app.show(ctx)
                            }
                        },
                    )
                };
                frame();
                let output = frame();
                let keys: &[&str] = if editor {
                    &["open_library", "undo", "save"]
                } else {
                    &[
                        "menu_file",
                        "menu_tools",
                        "start",
                        "duration",
                        if locale == "de" {
                            "⚙  Einstellungen"
                        } else {
                            "⚙  Settings"
                        },
                        "F5",
                        "1",
                        "µs",
                        if locale == "de" {
                            "Messkanäle (9)"
                        } else {
                            "Channels (9)"
                        },
                        "fit_sheet",
                    ]
                };
                for key in keys {
                    let label = lang.t(key);
                    assert!(output.shapes.iter().any(|s| {
                        matches!(&s.shape, Shape::Text(t) if t.galley.text() == label &&
                            s.clip_rect.intersect(screen).expand(1.).contains_rect(t.visual_bounding_rect()))
                    }), "{label} missing or clipped at {size:?}");
                }
            }
        }
    }
}

/// Verify that hover explains buttons and menu items without starting a run.
#[test]
fn hover_explains_buttons_and_menu_items_without_starting_a_run() {
    use eframe::egui::{Context, Event, RawInput, Shape};
    for locale in ["de", "en"] {
        let ctx = Context::default();
        crate::design::setup(&ctx);
        let mut app = crate::App {
            preferences: Preferences::load(None, locale),
            ..Default::default()
        };
        app.perform(crate::Action::Example("counter")).unwrap();
        let l = app.preferences.language();
        for (menu, key) in [(false, "start"), (true, "validate_job")] {
            let controls = [l.t("job")];
            let labels = click(&ctx, &mut app, if menu { &controls } else { &[] });
            let pos = labels[l.t(key)];
            // egui derives movement from recent pointer samples.
            let time = ctx.input(|i| i.time) + 0.3;
            for i in 0..4 {
                let _ = ctx.run(
                    RawInput {
                        time: Some(time + i as f64 * 0.02),
                        events: vec![Event::PointerMoved(
                            pos - eframe::egui::vec2(0., (3 - i) as f32 * 2.),
                        )],
                        ..Default::default()
                    },
                    |ctx| app.show(ctx),
                );
            }
            let mut visible = false;
            for delay in [0.2, 1., 1.1, 1.2] {
                let output = ctx.run(
                    RawInput {
                        time: Some(time + delay),
                        ..Default::default()
                    },
                    |ctx| app.show(ctx),
                );
                visible |= output
                    .shapes
                    .iter()
                    .any(|s| matches!(&s.shape, Shape::Text(t) if t.galley.text() == l.tip(key)));
            }
            assert!(visible, "missing tooltip for {key} ({locale})");
            assert!(!app.run.busy() && app.message.is_empty());
        }
    }
}

/// Verify that sidebar toggle close and view menu stay in sync.
#[test]
fn sidebar_toggle_close_and_view_menu_stay_in_sync() {
    let ctx = eframe::egui::Context::default();
    crate::design::setup(&ctx);
    let mut app = crate::App {
        preferences: Preferences::load(None, "de"),
        ..Default::default()
    };
    app.perform(crate::Action::Example("counter")).unwrap();
    for right in [false, true] {
        app.desktop.reverse = right;
        let open = click(&ctx, &mut app, &["Messkanäle (9)"]);
        assert!(!app.hide_left);
        assert!(open.contains_key("Alle abwählen"));
        click(&ctx, &mut app, &["×"]);
        assert!(app.hide_left);
        click(&ctx, &mut app, &["Ansicht", "Messkanäle"]);
        assert!(!app.hide_left);
        click(&ctx, &mut app, &["Messkanäle (9)"]);
        assert!(app.hide_left);
        assert_eq!(app.run.project.measurements.channel_count(), 9);
    }
    assert!(ctx.fonts(|fonts| fonts.has_glyph(&eframe::egui::FontId::proportional(15.), '⚙')));
}

/// Verify that properties panel filters parts independently of the channels.
#[test]
fn properties_panel_filters_parts_independently_of_the_channels() {
    use eframe::egui::{Context, Pos2, RawInput, Rect, vec2};
    let ctx = Context::default();
    crate::design::setup(&ctx);
    let mut app = crate::App {
        preferences: Preferences::load(None, "de"),
        ..Default::default()
    };
    app.perform(crate::Action::Example("counter")).unwrap();
    let initial = app.run.project.measurements.visible.clone();
    let resize = |app: &mut crate::App, size| {
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                ..Default::default()
            },
            |ctx| app.show(ctx),
        );
    };
    resize(&mut app, vec2(1300., 800.));
    let channels = click(&ctx, &mut app, &["Messkanäle (9)"]);
    assert!(!channels.contains_key("TTL-Zähler mit LED"));
    assert!(!channels.contains_key("Bauteile und Anschlüsse"));
    let both = click(&ctx, &mut app, &["Ansicht", "Eigenschaften"]);
    assert!(both["Messkanal suchen"].x < 300.);
    assert!(both["Bauteile und Anschlüsse"].x > 1000.);
    click(&ctx, &mut app, &["Bauteil, Modell oder Wert"]);
    replace_text(&ctx, &mut app, "r1");
    let labels = click(&ctx, &mut app, &["R1   resistor"]);
    assert!(!labels.contains_key("C1   capacitor"));
    assert!(labels.contains_key("Im Schaltplan zeigen"));
    assert!(labels["Anschlüsse"].y > labels["R1   resistor"].y);
    assert!(labels.contains_key("1 kOhm"));
    assert_eq!(
        app.run.project.measurements.channels.selected.as_deref(),
        Some("R1")
    );
    assert_eq!(app.run.project.measurements.channels.filter(), "");
    resize(&mut app, vec2(760., 500.));
    let narrow = click(&ctx, &mut app, &[]);
    assert!(narrow.contains_key("Bauteile und Anschlüsse"));
    assert!(!narrow.contains_key("Messkanal suchen"));
    let channels = click(&ctx, &mut app, &["Messkanäle (9)"]);
    assert!(channels.contains_key("Messkanal suchen"));
    assert!(!channels.contains_key("Bauteile und Anschlüsse"));
    assert_eq!(app.run.project.measurements.visible, initial);
}

/// Verify that result actions are in the file and view menus.
#[test]
fn result_actions_are_in_the_file_and_view_menus() {
    let ctx = eframe::egui::Context::default();
    crate::design::setup(&ctx);
    let mut app = crate::App {
        preferences: Preferences::load(None, "de"),
        ..Default::default()
    };
    app.perform(crate::Action::ResultDir(
        "../examples/divider/results".into(),
    ))
    .unwrap();
    let labels = click(&ctx, &mut app, &[]);
    for key in [
        "Meldungen  0",
        "Warnungen  0",
        "Simulationsprotokoll",
        "Laufstatistik",
    ] {
        assert!(labels.contains_key(key));
    }
    for key in ["Ergebnisse neu laden", "Neu laden", "Schrittdiagnose"] {
        assert!(!labels.contains_key(key));
    }

    app.desktop.panes.layout = crate::panes::Layout::Sheet;
    let toggle = ["Ansicht", "Schrittdiagnose"];
    click(&ctx, &mut app, &toggle);
    assert!(app.run.diagnostics);
    assert_eq!(app.desktop.panes.layout, crate::panes::Layout::Left);
    click(&ctx, &mut app, &toggle);
    assert!(!app.run.diagnostics);

    let visible = app.data.selection();
    app.data.stats = serde_json::Value::Null;
    click(&ctx, &mut app, &["Datei", "Ergebnisse neu laden"]);
    assert!(app.data.stats.is_object());
    assert_eq!(app.data.selection(), visible);
}

/// Verify that run statistics toggle and show only available measurements.
#[test]
fn run_statistics_toggle_and_show_only_available_measurements() {
    let ctx = eframe::egui::Context::default();
    crate::design::setup(&ctx);
    let mut app = crate::App {
        preferences: Preferences::load(None, "de"),
        ..Default::default()
    };
    app.open(Path::new("../examples/divider/results")).unwrap();
    let tab = "Laufstatistik";
    let labels = click(&ctx, &mut app, &[tab]);
    assert_eq!(app.console, Some("statistics"));
    assert!(labels.contains_key("2.0000 ms"));
    assert!(labels.contains_key("1.0000 ms"));
    assert!(labels["Akzeptierte Schritte"].x > labels["Berechnungsdauer"].x);
    click(&ctx, &mut app, &[tab]);
    assert_eq!(app.console, None);
    app.open(Path::new("../examples/digital/results")).unwrap();
    let labels = click(&ctx, &mut app, &[tab]);
    assert!(labels.contains_key("—"));
    assert!(labels.contains_key("4"));
    assert!(!labels.contains_key("null"));
    click(&ctx, &mut app, &["Simulationsprotokoll"]);
    assert_eq!(app.console, Some("log"));
    app.data.stats = serde_json::Value::Null;
    click(&ctx, &mut app, &[tab]);
    assert_eq!(app.console, Some("log"));
}

/// Verify that run statistics fit the smallest window.
#[test]
fn run_statistics_fit_the_smallest_window() {
    use eframe::egui::{Context, Pos2, RawInput, Rect, Shape, vec2};
    for locale in ["de", "en"] {
        let ctx = Context::default();
        crate::design::setup(&ctx);
        let mut app = crate::App {
            preferences: Preferences::load(None, locale),
            ..Default::default()
        };
        app.open(Path::new("../examples/divider/results")).unwrap();
        let l = app.preferences.language();
        app.console = Some("statistics");
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(760., 500.));
        let mut frame = || {
            ctx.run(
                RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ctx| app.show(ctx),
            )
        };
        frame();
        frame();
        let output = frame();
        for key in [
            "statistics",
            "runtime",
            "simulated_time",
            "min_step",
            "max_step",
            "accepted",
            "rejected",
            "iterations",
            "convergence_failures",
            "events",
        ] {
            let name = l.t(key);
            assert!(output.shapes.iter().any(|s| matches!(&s.shape,
                Shape::Text(t) if t.galley.text() == name && screen.intersect(s.clip_rect).expand(1.).contains_rect(t.visual_bounding_rect())
            )), "missing or clipped {name}");
        }
    }
}

/// Drive the real settings controls through egui without touching user settings.
#[test]
fn switch_in_open_job() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("language");
    let mut app = crate::App {
        preferences: Preferences::load(Some(file.clone()), "de-AT"),
        ..Default::default()
    };
    app.run
        .load(Path::new("../examples/counter/simulation.yacs_sim"))
        .unwrap();
    app.open(Path::new("../examples/digital/results")).unwrap();
    let saved = app.view.cursor;
    let ctx = eframe::egui::Context::default();
    crate::design::setup(&ctx);
    click(
        &ctx,
        &mut app,
        &["Bearbeiten", "Programmeinstellungen…", "English"],
    );
    assert!(!file.exists());
    let labels = click(&ctx, &mut app, &["Übernehmen"]);
    for key in [
        "Application settings",
        "Simulation",
        "Channels (9)",
        "Completed",
        "Apply",
    ] {
        assert!(
            labels.contains_key(key),
            "missing {key}: {:?}",
            labels.keys()
        );
    }
    click(&ctx, &mut app, &["Deutsch", "Cancel"]);
    assert_eq!(std::fs::read_to_string(file).unwrap().trim(), "en");
    assert_eq!(saved, app.view.cursor);
    assert!(app.dialog.is_none());
}
