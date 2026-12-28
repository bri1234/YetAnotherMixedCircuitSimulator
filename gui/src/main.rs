//! Desktop front end.
#![forbid(unsafe_code)]
mod data;
mod editor;
mod i18n;
mod run;
mod view;
mod worker;
use data::Data;
use eframe::egui::*;
use std::path::Path;
use view::{View, si};
use yacs::input::text;
/// State belonging to the active desktop window.
#[derive(Default)]
struct App {
    preferences: i18n::Preferences,
    editor: editor::Editor,
    run: run::Run,
    data: Data,
    view: View,
    message: String,
    smoke_test: bool,
}
impl App {
    /// Replace the current selection only after a successful read.
    fn open(&mut self, path: &Path) {
        match Data::open(path) {
            Ok(d) => {
                self.run.attempts.clear();
                self.data = d;
                self.view = View::default();
                self.view.fit(&self.data);
                self.message.clear();
            }
            Err(e) => self.message = format!("{e:#}"),
        }
    }
    /// Display the navigation bar, status and signal workspace.
    fn show(&mut self, ctx: &Context) {
        if self.run.settings {
            self.run
                .settings(ctx, &mut self.message, &mut self.preferences);
        }
        let lang = self.preferences.language();
        if self.editor.open {
            self.editor.show(ctx, lang);
        }
        if let Err(e) = self.poll(ctx) {
            self.message = format!("{e:#}");
        }
        TopBottomPanel::top("tools").show(ctx, |ui| {
            ui.add_space(6.);
            ui.horizontal_wrapped(|ui| {
                ui.heading(RichText::new("YACS").color(Color32::from_rgb(91, 224, 182)));
                ui.separator();
                ui.toggle_value(&mut self.editor.open, lang.t("models"));
                if let Err(e) = self.run.tools(ui, lang) {
                    self.message = format!("{e:#}");
                }
                if self.run.worker.is_none()
                    && ui.button(lang.t("open_results")).clicked()
                    && let Some(path) = rfd::FileDialog::new().pick_folder()
                {
                    self.open(&path);
                }
                if self.run.worker.is_none() && ui.button(lang.t("reload")).clicked() {
                    self.open(&self.data.dir.clone());
                }
            });
            ui.add_space(6.);
        });
        TopBottomPanel::bottom("status").show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.strong(lang.t(text(&self.data.meta["status"])));
                ui.monospace(si(self.data.last(), "s"));
                if let Some(stop) = self.data.meta["stop_s"].as_f64() {
                    ui.add(
                        ProgressBar::new((self.data.last() / stop) as f32)
                            .desired_width(104.)
                            .show_percentage(),
                    );
                }
                if let Some(a) = self
                    .run
                    .attempts
                    .iter()
                    .rev()
                    .find(|a| a.rejection.is_none())
                {
                    ui.monospace(format!("h  {}", si(a.target - a.start, "s")));
                }
                ui.label(self.data.dir.display().to_string());
            });
            if !self.message.is_empty() {
                ui.colored_label(Color32::LIGHT_RED, lang.t(&self.message));
            }
        });
        SidePanel::left("measurements")
            .default_width(228.)
            .show(ctx, |ui| {
                ScrollArea::vertical().show(ui, |ui| self.view.side(ui, &mut self.data, lang));
            });
        CentralPanel::default().show(ctx, |ui| {
            if self.run.diagnostics {
                self.view.attempts(ui, &self.run.attempts, lang);
            }
            self.view.show(ui, &self.data, lang)
        });
    }
}
impl eframe::App for App {
    /// Redraw the workspace in response to input.
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        self.show(ctx);
        if self.smoke_test {
            assert!(self.message.is_empty(), "{}", self.message);
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }
}
/// Start a native window using a supplied result path or the NAND fixture.
fn main() -> eframe::Result {
    let smoke_test = std::env::args_os()
        .nth(1)
        .is_some_and(|s| s == "--smoke-test");
    let opts = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_visible(!smoke_test)
            .with_inner_size([1220., 780.])
            .with_min_inner_size([760., 500.]),
        ..Default::default()
    };
    eframe::run_native(
        "YetAnotherCircuitSim",
        opts,
        Box::new(move |cc| {
            cc.egui_ctx.set_visuals(Visuals::dark());
            let mut app = App {
                smoke_test,
                ..Default::default()
            };
            let requested = std::env::args_os().nth(if smoke_test { 2 } else { 1 });
            let path = requested
                .as_deref()
                .map(Path::new)
                .unwrap_or_else(|| Path::new("examples/digital/results"));
            let path = if requested.is_none() && !path.exists() {
                Path::new(env!("CARGO_MANIFEST_DIR")).join("../examples/digital/results")
            } else {
                path.to_owned()
            };
            let path = path.as_path();
            if path.is_file() {
                if let Err(e) = app.run.load(path) {
                    app.message = format!("{e:#}");
                }
            } else {
                app.open(path);
                if let Some(p) = path.parent() {
                    let _ = app.run.load(&p.join("simulation.json"));
                    app.run.settings = false;
                }
            }
            Ok(Box::new(app))
        }),
    )
}
/// Exercise the layout and painter using an offscreen egui frame.
#[test]
fn render() {
    let ctx = Context::default();
    let mut app = App::default();
    for dir in ["divider", "digital"] {
        app.open(Path::new(&format!("../examples/{dir}/results")));
        let output = ctx.run(RawInput::default(), |ctx| app.show(ctx));
        assert!(app.message.is_empty() && output.shapes.len() > 20);
    }
}
