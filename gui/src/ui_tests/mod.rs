//! Exercise the real desktop controls in headless egui frames.
use crate::i18n::Preferences;
use std::{collections::BTreeMap, path::Path};

mod plots;
mod simulation;
mod workspace;

/// Locate labels and send each click in its own frame.
fn click(
    ctx: &eframe::egui::Context,
    app: &mut crate::App,
    controls: &[&str],
) -> BTreeMap<String, eframe::egui::Pos2> {
    use eframe::egui::{Event, Modifiers, PointerButton, RawInput, Shape};

    let mut frame = |events| {
        let input = RawInput {
            events,
            ..Default::default()
        };
        ctx.run(input, |ctx| app.show(ctx))
            .shapes
            .into_iter()
            .filter_map(|s| {
                if let Shape::Text(t) = s.shape {
                    Some((
                        t.galley.text().to_owned(),
                        t.visual_bounding_rect().center(),
                    ))
                } else {
                    None
                }
            })
            .collect::<BTreeMap<_, _>>()
    };
    frame(vec![]);
    let mut labels = frame(vec![]);
    for key in controls {
        let pos = *labels
            .get(*key)
            .unwrap_or_else(|| panic!("missing {key}: {:?}", labels.keys()));
        for pressed in [true, false] {
            frame(vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ]);
        }
        frame(vec![]);
        labels = frame(vec![]);
    }
    labels
}

/// Replace the contents of the focused edit field.
fn replace_text(ctx: &eframe::egui::Context, app: &mut crate::App, value: &str) {
    use eframe::egui::{Event, Key, Modifiers, RawInput};
    let _ = ctx.run(
        RawInput {
            events: vec![
                Event::Key {
                    key: Key::A,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::COMMAND,
                },
                Event::Text(value.to_owned()),
            ],
            ..Default::default()
        },
        |ctx| app.show(ctx),
    );
}
