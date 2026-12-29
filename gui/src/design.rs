//! Shared colour system and reusable oscilloscope artwork.
use Color32 as C;
use eframe::egui::*;

pub const MINT: C = C::from_rgb(73, 224, 189);
pub const INK: C = C::from_rgb(11, 28, 38);
pub fn accent(ui: &Ui) -> C {
    if ui.visuals().dark_mode {
        MINT
    } else {
        C::from_rgb(0, 104, 94)
    }
}
pub fn warning(ui: &Ui) -> C {
    if ui.visuals().dark_mode {
        C::from_rgb(255, 191, 99)
    } else {
        C::from_rgb(153, 81, 8)
    }
}

pub fn setup(ctx: &Context) {
    // Keep egui's built-in fallback fonts for symbols not in the system typeface.
    let mut fonts = FontDefinitions::default();
    for path in [
        "C:/Windows/Fonts/segoeui.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    ] {
        if let Ok(bytes) = std::fs::read(path) {
            fonts
                .font_data
                .insert("ui".into(), FontData::from_owned(bytes).into());
            fonts
                .families
                .get_mut(&FontFamily::Proportional)
                .unwrap()
                .insert(0, "ui".into());
            break;
        }
    }
    ctx.set_fonts(fonts);
    for theme in [Theme::Light, Theme::Dark] {
        ctx.style_mut_of(theme, |s| {
            let dark = theme == Theme::Dark;
            let v = &mut s.visuals;
            let pick = |a, b| if dark { a } else { b };
            v.panel_fill = pick(C::from_rgb(17, 26, 38), C::from_rgb(245, 248, 251));
            v.window_fill = pick(C::from_rgb(24, 36, 51), C::WHITE);
            v.extreme_bg_color = pick(C::from_rgb(10, 18, 29), C::WHITE);
            v.faint_bg_color = pick(C::from_rgb(24, 37, 53), C::from_rgb(234, 241, 247));
            v.widgets.noninteractive.bg_stroke = Stroke::new(
                1_f32,
                pick(C::from_rgb(48, 65, 84), C::from_rgb(205, 217, 228)),
            );
            v.widgets.noninteractive.fg_stroke.color =
                pick(C::from_rgb(189, 205, 222), C::from_rgb(56, 74, 92));
            let fg = pick(C::from_rgb(232, 242, 250), C::from_rgb(22, 42, 61));
            let base = pick(C::from_rgb(34, 50, 68), C::from_rgb(230, 237, 244));
            let hover = pick(C::from_rgb(43, 70, 89), C::from_rgb(210, 230, 240));
            for (w, color) in [
                (&mut v.widgets.inactive, base),
                (&mut v.widgets.hovered, hover),
                (&mut v.widgets.active, hover),
                (&mut v.widgets.open, hover),
            ] {
                w.corner_radius = CornerRadius::same(6);
                w.weak_bg_fill = color;
                w.bg_fill = color;
                w.fg_stroke.color = fg;
            }
            v.selection.bg_fill = pick(C::from_rgb(21, 86, 83), C::from_rgb(184, 238, 224));
            v.selection.stroke = Stroke::new(1.5_f32, pick(MINT, C::from_rgb(0, 88, 78)));
            v.hyperlink_color = v.selection.stroke.color;
            v.error_fg_color = pick(C::from_rgb(255, 143, 127), C::from_rgb(180, 45, 34));
            v.warn_fg_color = pick(C::from_rgb(255, 191, 99), C::from_rgb(153, 81, 8));
            s.spacing.item_spacing = vec2(8., 7.);
            s.spacing.button_padding = vec2(10., 6.);
            s.spacing.interact_size.y = 26.;
            s.spacing.scroll.floating = true;
            for (style, height) in [
                (TextStyle::Small, 12.),
                (TextStyle::Body, 15.),
                (TextStyle::Button, 15.),
                (TextStyle::Heading, 19.),
            ] {
                s.text_styles.insert(style, FontId::proportional(height));
            }
        });
    }
}
pub fn primary(label: &str) -> Button<'_> {
    Button::new(RichText::new(label).strong().color(INK))
        .fill(MINT)
        .min_size(vec2(82., 31.))
}

/// Mirror the panel icon when the user docks the channel list on the right.
pub fn sidebar_button(ui: &mut Ui, label: &str, open: bool, right: bool) -> Response {
    let mut job = text::LayoutJob::default();
    job.append(
        label,
        24.,
        TextFormat::simple(TextStyle::Button.resolve(ui.style()), C::PLACEHOLDER),
    );
    let response = ui.add(Button::new(job).selected(open).corner_radius(5.));
    let center = response.rect.left_center() + vec2(ui.spacing().button_padding.x + 9., 0.);
    let icon = Rect::from_center_size(center, vec2(18., 15.));
    let color = if open {
        accent(ui)
    } else {
        ui.style().interact(&response).text_color()
    };
    let stroke = Stroke::new(1.4_f32, color);
    let p = ui.painter();
    p.rect_stroke(icon, 2., stroke, StrokeKind::Inside);
    let side = if right { 1. } else { -1. };
    let divider = center.x + 3. * side;
    p.vline(divider, icon.y_range().shrink(1.), stroke);
    if open {
        p.rect_filled(
            Rect::from_center_size(center + vec2(5.5 * side, 0.), vec2(4., 13.)),
            0.,
            color,
        );
    }
    let direction = if open { side } else { -side };
    let arrow = center - vec2(3. * side, 0.);
    p.line(
        vec![
            arrow + vec2(-1.5 * direction, -3.),
            arrow + vec2(1.5 * direction, 0.),
            arrow + vec2(-1.5 * direction, 3.),
        ],
        stroke,
    );
    response
}
pub fn panel(ctx: &Context) -> Frame {
    Frame::side_top_panel(&ctx.style()).inner_margin(Margin::same(12))
}
pub fn card(ui: &Ui) -> Frame {
    Frame::new()
        .fill(ui.visuals().window_fill)
        .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
        .corner_radius(10)
        .inner_margin(14)
}
/// Illustrative traces for the launch screen and example picker only.
pub fn traces(p: &Painter, r: Rect, kind: &str) {
    let p = p.with_clip_rect(r);
    p.rect_filled(r, 8, INK);
    for i in 1..16 {
        let f = i as f32 / 16.;
        p.vline(
            r.left() + f * r.width(),
            r.y_range(),
            Stroke::new(1_f32, C::from_rgb(24, 53, 64)),
        );
        if i % 2 == 0 {
            p.hline(
                r.x_range(),
                r.top() + f * r.height(),
                Stroke::new(1_f32, C::from_rgb(24, 53, 64)),
            );
        }
    }
    for (i, c) in [MINT, C::from_rgb(114, 179, 255), C::from_rgb(248, 183, 94)]
        .into_iter()
        .enumerate()
    {
        let points = (0..=360)
            .map(|k| {
                let x = k as f32 / 360.;
                let phase = (x * 4. + 0.18).fract();
                let y = match kind {
                    "rc" => 1. - (-x * (3. + i as f32 * 3.)).exp(),
                    "diode-rc" => (x * 14. + i as f32 * 0.5).sin().max(0.),
                    "divider" => 0.85 - i as f32 * 0.28,
                    "mixed" if i > 0 => 0.5 - 0.49 * ((phase - 0.5) * 16.).tanh(),
                    "digital" if i == 1 => 1.,
                    "shift" => ((x * 5. - i as f32 * 0.24).rem_euclid(1.) < 0.44) as u8 as f32,
                    "quad" => ((x * 2. + i as f32 * 0.08).fract() < 0.45) as u8 as f32,
                    _ => ((x * 8. / 2f32.powi(i as i32) + 0.12).fract() > 0.5) as u8 as f32,
                };
                pos2(
                    r.left() + x * r.width(),
                    r.top() + r.height() * (0.30 + i as f32 * 0.29 - y * 0.18),
                )
            })
            .collect::<Vec<_>>();
        p.add(Shape::line(points, Stroke::new(1.8_f32, c)));
    }
}

/// Compact line drawings stay sharp across display scales.
pub fn glyph(ui: &mut Ui, name: &str) {
    let (r, _) = ui.allocate_exact_size(Vec2::splat(30.), Sense::hover());
    let p = ui.painter();
    let c = accent(ui);
    let st = Stroke::new(1.7_f32, c);
    p.rect_filled(r, 7, c.gamma_multiply(0.10));
    let pt = |x, y| r.center() + vec2(x, y);
    let path =
        |a: &[(f32, f32)]| p.add(Shape::line(a.iter().map(|&(x, y)| pt(x, y)).collect(), st));
    match name {
        "examples" => {
            for x in [-5., 4.] {
                for y in [-5., 4.] {
                    p.rect_stroke(
                        Rect::from_center_size(pt(x, y), Vec2::splat(6.)),
                        1,
                        st,
                        StrokeKind::Middle,
                    );
                }
            }
        }
        "import_any" => {
            p.rect_stroke(r.shrink(9.), 2, st, StrokeKind::Middle);
            for f in [-3., 3.] {
                for s in [-1., 1.] {
                    p.line_segment([pt(f, s * 6.), pt(f, s * 10.)], st);
                    p.line_segment([pt(s * 6., f), pt(s * 10., f)], st);
                }
            }
        }
        "open_job" => {
            path(&[
                (-9., 6.),
                (-9., -7.),
                (-3., -7.),
                (0., -4.),
                (9., -4.),
                (9., 6.),
                (-9., 6.),
            ]);
        }
        _ => {
            path(&[
                (-10., 1.),
                (-5., 1.),
                (-2., -7.),
                (2., 7.),
                (5., -1.),
                (10., -1.),
            ]);
        }
    }
}
