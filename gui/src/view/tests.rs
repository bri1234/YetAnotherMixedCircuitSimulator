use super::digital::logic_level;
use super::*;

fn render_plot(ctx: &Context, d: &Data, view: &mut View, events: Vec<Event>) -> FullOutput {
    ctx.run(
        RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800., 400.))),
            events,
            ..Default::default()
        },
        |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                view.show(ui, d, None, &Plots::default(), Language::English);
            });
        },
    )
}

fn plot_frame(ctx: &Context, d: &Data, view: &mut View, events: Vec<Event>) -> Vec<Rect> {
    render_plot(ctx, d, view, events)
        .shapes
        .into_iter()
        .filter_map(|s| match s.shape {
            Shape::Rect(r) if r.fill == Color::from_rgb(15, 24, 35) => Some(r.rect),
            _ => None,
        })
        .collect::<Vec<_>>()
}

#[test]
fn channel_list_shows_colors_and_names_without_cursor_readings() {
    let ctx = Context::default();
    let mut d = Data::open(std::path::Path::new("../examples/divider/results")).unwrap();
    d.digital = Data::open(std::path::Path::new("../examples/digital/results"))
        .unwrap()
        .digital;
    // A file can have a different channel order than the sorted sidebar.
    d.analog.reverse();
    d.digital.reverse();
    let mut view = View::default();
    view.fit(&d);
    let output = ctx.run(RawInput::default(), |ctx| {
        CentralPanel::default().show(ctx, |ui| {
            view.side(
                ui,
                &mut d,
                Language::English,
                &Default::default(),
                &mut Default::default(),
            );
        });
    });
    let mut colors = vec![];
    let mut labels = vec![];
    for s in &output.shapes {
        match &s.shape {
            Shape::Circle(c) if c.radius == 5. => colors.push(c.fill),
            Shape::Text(t) => labels.push(t.galley.text()),
            _ => {}
        }
    }
    assert_eq!(colors, [1, 0, 2, 1, 0].map(signal_color));
    assert_eq!(d.analog[0].name, "I(R1.p)");
    assert_eq!(d.digital[0].name, "y");
    for group in [
        "Voltages (V)    1/1",
        "Currents (A)    1/1",
        "Digital signals    3/3",
    ] {
        assert!(labels.contains(&group));
    }
    assert!(!labels.contains(&Language::English.t("statistics")));
    for name in ["V(out)", "I(R1.p)", "a", "b", "y"] {
        assert!(labels.contains(&name));
    }
    assert!(!labels.iter().any(|label| label.starts_with("A ")
        || label.starts_with("B ")
        || label.starts_with("Δ ")));
}

#[test]
fn signed_differences_respect_units_and_missing_samples() {
    assert_eq!(
        analog_readings([Some(1.), Some(2.5)], "V", 4),
        ["1.0000 V", "2.5000 V", "+1.5000 V"]
    );
    assert_eq!(
        analog_readings([Some(0.003), Some(0.001)], "A", 4),
        ["3.0000 mA", "1.0000 mA", "-2.0000 mA"]
    );
    assert_eq!(
        analog_readings([Some(0.), None], "V", 2),
        ["0.00 V", "—", "—"]
    );
}

#[test]
fn bus_plateaus_labels_and_cursors_share_the_same_values() {
    let ctx = Context::default();
    let mut d = Data::default();
    d.meta = serde_json::json!({"stop_s":1., "last_time_s":1.});
    d.digital.push(Lane {
        name: "Q[3:0]".into(),
        visible: true,
        events: vec![
            (0., 0, "0000".into()),
            (0.2, 0, "1010".into()),
            (0.5, 0, "1111".into()),
            (0.7, 0, "0101".into()),
            (0.9, 0, "XZ01".into()),
        ],
        ..Default::default()
    });
    for (base, labels) in [
        (2, ["0000", "1010", "1111", "0101"]),
        (10, ["0", "10", "15", "5"]),
        (16, ["0x0", "0xA", "0xF", "0x5"]),
    ] {
        let mut view = View {
            base,
            ..Default::default()
        };
        let shapes = render_plot(&ctx, &d, &mut view, vec![]).shapes;
        let plot = shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Rect(r) if r.fill == PLOT_BG => Some(TraceLayout::new(r.rect).plot),
                _ => None,
            })
            .unwrap();
        let top = plot.top() + 8.;
        let bottom = plot.bottom() - 8.;
        let y = |v: f32| bottom - (bottom - top) * v / 15.;
        let text_rect = |label: &str| {
            shapes
                .iter()
                .find_map(|s| match &s.shape {
                    Shape::Text(t) if t.galley.text() == label => Some(t.visual_bounding_rect()),
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing {label}"))
        };
        for ((start, end, value), label) in [
            (0., 0.2, 0.),
            (0.2, 0.5, 10.),
            (0.5, 0.7, 15.),
            (0.7, 0.9, 5.),
        ]
        .into_iter()
        .zip(labels)
        {
            let x0 = view.x(plot, start);
            let x1 = view.x(plot, end);
            assert!(shapes.iter().any(|s| matches!(&s.shape,
                Shape::LineSegment{points:[a,b],stroke} if stroke.color==signal_color(0)
                    && a.distance(pos2(x0,y(value)))<0.1 && b.distance(pos2(x1,y(value)))<0.1)));
            let label = text_rect(label);
            assert!(label.left() >= x0 && label.right() <= x1 && plot.contains_rect(label));
            assert!(label.bottom() < y(value) || label.top() > y(value));
        }
        assert!(plot.contains_rect(text_rect("XZ01")));
        for (color, value) in CURSORS.into_iter().zip([10., 5.]) {
            let markers = shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    Shape::Circle(c) if c.fill == color && plot.contains(c.center) => {
                        Some(c.center.y)
                    }
                    _ => None,
                })
                .collect::<Vec<_>>();
            assert_eq!(markers.len(), 1);
            assert!((markers[0] - y(value)).abs() < 0.1);
        }
    }
    assert_eq!(logic_level(&"1".repeat(64), 5., 25.), Some(5.));
    assert_eq!(logic_level("0X01", 5., 25.), None);
    assert_eq!(logic_level("Z100", 5., 25.), None);
}

#[test]
fn trace_headers_and_markers_follow_their_own_scales() {
    let mut d = Data::open(std::path::Path::new("../examples/divider/results")).unwrap();
    d.analog[0].points = vec![[0., 0.], [0.002, 4.]];
    d.analog[1].points = vec![[0., 0.004], [0.002, 0.]];
    d.digital.push(Lane {
        bus: None,
        name: "logic".into(),
        events: vec![(0., 0, "0".into()), (0.001, 0, "1".into())],
        visible: true,
    });
    for width in [290., 620., 1100.] {
        let ctx = Context::default();
        crate::design::setup(&ctx);
        let mut view = View {
            guides: true,
            ..Default::default()
        };
        view.fit(&d);
        let output = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 630.))),
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    view.show(ui, &d, None, &Plots::default(), Language::German);
                });
            },
        );
        let shapes = &output.shapes;
        for label in [
            "A  500.0000 µs",
            "B  1.5000 ms",
            "Δt  1.0000 ms",
            "1/|Δt|  1.0000 kHz",
            "Y-Hilfslinien",
        ] {
            assert!(shapes.iter().any(|s| matches!(&s.shape, Shape::Text(t)
                if t.galley.text() == label && !t.galley.elided
                && t.galley.rows.len() == 1 && s.clip_rect.contains_rect(t.visual_bounding_rect()))),
                "time controls: {label} at {width}");
        }
        let rows = shapes
            .iter()
            .filter_map(|s| match &s.shape {
                Shape::Rect(r) if r.fill == PLOT_BG => Some(r.rect),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(rows.len(), 3);
        let expected = if width < 300. {
            [
                ["A 1.00 V", "B 3.00 V", "Δ +2.00 V"],
                ["A 3.00 mA", "B 1.00 mA", "Δ -2.00 mA"],
                ["A 0", "B 1", "Δ —"],
            ]
        } else {
            [
                ["A 1.0000 V", "B 3.0000 V", "Δ +2.0000 V"],
                ["A 3.0000 mA", "B 1.0000 mA", "Δ -2.0000 mA"],
                ["A 0", "B 1", "Δ —"],
            ]
        };
        for (index, (rect, labels)) in rows.into_iter().zip(expected).enumerate() {
            let layout = TraceLayout::new(rect);
            let mut right = rect.left();
            for label in labels {
                let text = shapes
                    .iter()
                    .find_map(|s| match &s.shape {
                        Shape::Text(t) if t.galley.text() == label => Some(t),
                        _ => None,
                    })
                    .unwrap_or_else(|| panic!("missing {label} at {width}"));
                let bounds = text.visual_bounding_rect();
                assert!(
                    !text.galley.elided && rect.contains_rect(bounds),
                    "{label} at {width}"
                );
                assert!(bounds.left() >= right && bounds.bottom() <= layout.plot.top());
                right = bounds.right();
            }
            for (i, color) in CURSORS.into_iter().enumerate() {
                let point = shapes
                    .iter()
                    .find_map(|s| match &s.shape {
                        Shape::Circle(c) if c.fill == color && rect.contains(c.center) => {
                            Some(c.center)
                        }
                        _ => None,
                    })
                    .expect("cursor marker");
                assert!((point.x - view.x(rect, view.cursor[i])).abs() < 0.1);
                let below_center = (index == 1) == (i == 1);
                assert_eq!(point.y > layout.plot.center().y, below_center);
            }
        }
    }
}

#[test]
fn cursor_stays_at_the_click_even_near_a_sample() {
    let ctx = Context::default();
    let d = Data::open(std::path::Path::new("../examples/divider/results")).unwrap();
    let mut view = View::default();
    view.fit(&d);
    let row = plot_frame(&ctx, &d, &mut view, vec![])[0];
    let pos = row.center() + vec2(4., 0.);
    for pressed in [true, false] {
        plot_frame(
            &ctx,
            &d,
            &mut view,
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ],
        );
    }
    assert!((view.x(row, view.cursor[0]) - pos.x).abs() < 0.01);
    assert_eq!(view.cursor[1], 0.75 * view.span);
}

fn mouse(pos: Pos2, button: PointerButton, pressed: bool, modifiers: Modifiers) -> Vec<Event> {
    vec![
        Event::PointerMoved(pos),
        Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers,
        },
    ]
}

#[test]
fn range_zoom_spans_all_lanes_in_either_direction() {
    let mut d = Data::open(std::path::Path::new("../examples/divider/results")).unwrap();
    d.digital.push(Lane {
        name: "test".into(),
        visible: true,
        ..Default::default()
    });
    for (button, modifiers) in [
        (PointerButton::Middle, Modifiers::NONE),
        (PointerButton::Primary, Modifiers::SHIFT),
    ] {
        let ctx = Context::default();
        let mut view = View::default();
        view.fit(&d);
        view.zoom(0.5, 0.5);
        let cursors = view.cursor;
        let (start, span) = (view.start, view.span);
        let rows = plot_frame(&ctx, &d, &mut view, vec![]);
        let a = pos2(rows[0].left() + rows[0].width() * 0.25, rows[0].center().y);
        let b = pos2(rows[2].left() + rows[2].width() * 0.75, rows[2].center().y);
        let (from, to) = if modifiers.shift { (b, a) } else { (a, b) };
        render_plot(&ctx, &d, &mut view, mouse(from, button, true, modifiers));
        let preview = render_plot(&ctx, &d, &mut view, vec![Event::PointerMoved(to)]);
        let rect = preview
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Rect(r) if r.fill == RANGE_FILL => Some(r.rect),
                _ => None,
            })
            .unwrap();
        assert_eq!((rect.left(), rect.right()), (a.x, b.x));
        assert!(rect.top() <= rows[0].top() && rect.bottom() >= rows[2].bottom() - 1.);
        assert_eq!((view.start, view.span), (start, span));
        // Releasing Shift before the mouse button must not start a cursor drag.
        render_plot(
            &ctx,
            &d,
            &mut view,
            mouse(to, button, false, Modifiers::NONE),
        );
        assert!(!view.selecting_range());
        assert!((view.start - (start + span * 0.25)).abs() < 1e-12);
        assert!((view.span - span * 0.5).abs() < 1e-12);
        assert_eq!(view.cursor, cursors);
    }
}

#[test]
fn escape_cancels_the_range_until_release_and_tiny_drags_do_nothing() {
    let ctx = Context::default();
    let d = Data::open(std::path::Path::new("../examples/divider/results")).unwrap();
    let mut view = View::default();
    view.fit(&d);
    let before = (view.start, view.span, view.cursor);
    let from = plot_frame(&ctx, &d, &mut view, vec![])[0].center();
    let frame = |view: &mut View, events| render_plot(&ctx, &d, view, events);
    for distance in [100., 1.] {
        frame(
            &mut view,
            mouse(from, PointerButton::Primary, true, Modifiers::SHIFT),
        );
        let to = from + vec2(distance, 0.);
        frame(&mut view, vec![Event::PointerMoved(to)]);
        if distance > 1. {
            let output = frame(
                &mut view,
                vec![Event::Key {
                    key: Key::Escape,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::SHIFT,
                }],
            );
            assert!(
                !output
                    .shapes
                    .iter()
                    .any(|s| matches!(&s.shape, Shape::Rect(r) if r.fill == RANGE_FILL))
            );
            frame(&mut view, vec![Event::PointerMoved(to + vec2(20., 0.))]);
        }
        frame(
            &mut view,
            mouse(to, PointerButton::Primary, false, Modifiers::NONE),
        );
        assert!(!view.selecting_range());
        assert_eq!((view.start, view.span, view.cursor), before);
    }
}

#[test]
fn double_click_restores_the_full_range_and_preserves_both_cursors() {
    let ctx = Context::default();
    let d = Data::open(std::path::Path::new("../examples/divider/results")).unwrap();
    let mut view = View::default();
    view.fit(&d);
    view.zoom(0.25, 0.3);
    view.active = 1;
    view.cursor = [0.00012, 0.00078];
    let cursors = view.cursor;
    let pos = plot_frame(&ctx, &d, &mut view, vec![])[1].center();
    for pressed in [true, false, true, false] {
        render_plot(
            &ctx,
            &d,
            &mut view,
            mouse(pos, PointerButton::Primary, pressed, Modifiers::NONE),
        );
    }
    assert_eq!((view.start, view.span), (0., view.duration));
    assert_eq!(view.cursor, cursors);
}

#[test]
fn plot_scrollbar_is_visible_without_hover_and_can_be_dragged() {
    let rect = |output: &FullOutput, color| {
        output.shapes.iter().find_map(|s| match &s.shape {
            Shape::Rect(r) if r.fill == color => Some(r.rect),
            _ => None,
        })
    };
    for theme in [Theme::Light, Theme::Dark] {
        let ctx = Context::default();
        crate::design::setup(&ctx);
        ctx.set_theme(theme);
        let mut d = Data::open(std::path::Path::new("../examples/divider/results")).unwrap();
        let mut view = View::default();
        view.fit(&d);
        let cursors = view.cursor;
        let fit = render_plot(&ctx, &d, &mut view, vec![]);
        assert!(rect(&fit, SCROLL_TRACK).is_none());
        for i in 0..10 {
            d.digital.push(Lane {
                name: format!("bit{i}"),
                visible: true,
                ..Default::default()
            });
        }
        let idle = render_plot(&ctx, &d, &mut view, vec![]);
        let track = rect(&idle, SCROLL_TRACK).unwrap();
        let grip = rect(&idle, SCROLL_GRIP).unwrap();
        assert!(grip.width() >= 14. && grip.height() >= 34.);
        assert!(track.left() > rect(&idle, PLOT_BG).unwrap().right());
        let start = grip.center();
        let end = pos2(start.x, track.bottom() - grip.height() / 2.);
        let button = |pos, pressed| Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: Modifiers::NONE,
        };
        render_plot(
            &ctx,
            &d,
            &mut view,
            vec![Event::PointerMoved(start), button(start, true)],
        );
        render_plot(&ctx, &d, &mut view, vec![Event::PointerMoved(end)]);
        render_plot(&ctx, &d, &mut view, vec![button(end, false)]);
        let bottom = render_plot(&ctx, &d, &mut view, vec![Event::PointerGone]);
        assert!((rect(&bottom, SCROLL_GRIP).unwrap().bottom() - track.bottom()).abs() < 1.);
        assert!(
            bottom
                .shapes
                .iter()
                .any(|s| matches!(&s.shape, Shape::Text(t)
            if t.galley.text() == "bit9" && s.clip_rect.contains_rect(t.visual_bounding_rect())))
        );
        assert_eq!(view.cursor, cursors);
        d.digital.clear();
        let fit = render_plot(&ctx, &d, &mut view, vec![]);
        assert!(rect(&fit, SCROLL_TRACK).is_none());
    }
}

#[test]
fn wheel_zoom_uses_one_time_window_for_all_rows() {
    let ctx = Context::default();
    let mut d = Data::open(std::path::Path::new("../examples/divider/results")).unwrap();
    for i in 0..8 {
        d.digital.push(crate::data::Lane {
            name: format!("bit{i}"),
            visible: true,
            ..Default::default()
        });
    }
    let mut view = View::default();
    view.fit(&d);
    let full = view.span;
    let cursors = view.cursor;
    let frame = |view: &mut View, events| plot_frame(&ctx, &d, view, events);
    let wheel = |pos, lines| {
        vec![
            Event::PointerMoved(pos),
            Event::MouseWheel {
                unit: MouseWheelUnit::Line,
                delta: vec2(0., lines),
                modifiers: Modifiers::NONE,
            },
        ]
    };
    frame(&mut view, vec![]);
    let rows = frame(&mut view, vec![]);
    let x = rows[0].left() + rows[0].width() * 0.75;
    let gap = pos2(x, (rows[0].bottom() + rows[1].top()) * 0.5);
    let anchor = full * 0.75;
    let positions = [
        pos2(x, rows[0].center().y),
        gap,
        pos2(x, rows[2].center().y),
        pos2(x, rows[0].top() - 10.),
    ];
    for pos in positions {
        frame(&mut view, wheel(pos, 1.));
        assert!(view.span < full);
        assert!((view.start + 0.75 * view.span - anchor).abs() < 1e-12);
        let zoomed = view.span;
        frame(&mut view, vec![]);
        assert_eq!(view.span, zoomed);
        frame(&mut view, wheel(pos, -1.));
        assert!((view.span - full).abs() < 1e-12);
        assert!(view.start.abs() < 1e-12);
    }
    frame(&mut view, wheel(pos2(x, 15.), 1.));
    assert!((view.span - full).abs() < 1e-12);
    frame(&mut view, wheel(gap, -8.));
    assert_eq!((view.start, view.span), (0., full));
    frame(&mut view, wheel(gap, 1.));
    assert!(view.span < full);
    assert_eq!(view.cursor, cursors);
}

/// Invisible rows still occupy space for scrolling and drag destinations.
#[test]
fn offscreen_rows_skip_trace_preparation() {
    let ctx = Context::default();
    let mut view = View::default();
    let _ = ctx.run(RawInput::default(), |ctx| {
        CentralPanel::default().show(ctx, |ui| {
            let top = ui.cursor().top();
            ui.set_clip_rect(ui.clip_rect().with_max_y(top + 45.));
            let (first, partial) = view.row(ui, 80., 2, 1, 0., false);
            assert!(partial.is_some());
            view.reveal = Some("last".into());
            let (second, hidden) = view.row(ui, 80., 2, 2, 0., true);
            assert!(second.top() >= first.bottom());
            assert!(second.height() > first.height());
            assert!(hidden.is_none());
            assert!(view.reveal.is_none());
        });
    });
}
