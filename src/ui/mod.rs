//! The application window. It shows engine snapshots and sends commands back.
mod computers;
mod pairing;
mod pages;
mod theme;
mod tray;
mod widgets;

use anyhow::{anyhow, Context as _, Result};
use eframe::egui::{self, Align, Frame, Layout, Margin, Panel, RichText, Sense, Ui, Vec2, ViewportCommand};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use parapar::engine::{Engine, Pairing, Snapshot};
use parapar::platform::windows::{self as system, MainWindow, SingleInstance, WindowsPlatform};
use parapar::settings::Settings;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock, Weak};
use theme::Palette;

const ICON: &[u8] = include_bytes!("../../assets/icon.png");

#[derive(Default)]
struct Options {
    hidden: bool,
    replace: bool,
    folder: Option<PathBuf>,
}

fn parse_options() -> Result<Options> {
    let mut options = Options::default();
    let mut arguments = std::env::args().skip(1);
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "--hidden" => options.hidden = true,
            "--replace" => options.replace = true,
            "--folder" => options.folder = Some(arguments.next().context("--folder needs a path")?.into()),
            other => return Err(anyhow!("Unknown option {other}")),
        }
    }
    Ok(options)
}

/// What engine callbacks need once the window exists.
struct Shell {
    context: egui::Context,
    window: MainWindow,
    engine: Weak<Engine>,
}

pub fn run() -> Result<()> {
    let options = parse_options()?;
    let Some(instance) = SingleInstance::acquire(options.replace) else { return Ok(()) };
    let platform = Arc::new(WindowsPlatform::new());
    let folder = options.folder.map_or_else(Settings::default_folder, Ok)?;

    let shell: Arc<OnceLock<Shell>> = Arc::default();
    let engine = Engine::new(
        folder.join("settings.toml"),
        std::env::temp_dir().join("Parapar"),
        platform.clone(),
        Box::new({
            let shell = shell.clone();
            move || {
                if let Some(shell) = shell.get() {
                    shell.engine_changed();
                }
            }
        }),
    );

    let icon = image::load_from_memory(ICON)?.into_rgba8();
    let (width, height) = icon.dimensions();
    let native = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Parapar")
            .with_inner_size([980.0, 660.0])
            .with_min_inner_size([860.0, 580.0])
            .with_icon(egui::IconData { rgba: icon.into_raw(), width, height }),
        centered: true,
        ..Default::default()
    };
    eframe::run_native(
        "Parapar",
        native,
        Box::new(move |creation| {
            theme::install(&creation.egui_ctx);
            theme::apply_preference(&creation.egui_ctx, engine.settings().theme);
            let RawWindowHandle::Win32(handle) = creation.window_handle()?.as_raw() else {
                return Err("unexpected window type".into());
            };
            let window = MainWindow(handle.hwnd.get());
            if options.hidden {
                window.set_cloaked(true);
            }
            let _ = shell.set(Shell {
                context: creation.egui_ctx.clone(),
                window,
                engine: Arc::downgrade(&engine),
            });
            std::thread::spawn(move || loop {
                instance.wait_for_show_request();
                window.show();
            });
            engine.start();
            let capture = engine.clone();
            std::thread::spawn(move || {
                let handler = capture.clone();
                // Without the hooks this computer can still be controlled by others.
                if let Err(error) = platform.capture(Box::new(move |event| handler.handle(event))) {
                    system::show_error(&format!("The mouse and keyboard cannot be shared from here: {error}"));
                }
            });
            tray::install(&engine, window)?;
            Ok(Box::new(App::new(engine, window, options.hidden)))
        }),
    )
    .map_err(|error| anyhow!("{error}"))
}

impl Shell {
    /// Runs on any thread, including the input hook, so it must be quick.
    fn engine_changed(&self) {
        self.context.request_repaint();
        // Someone is waiting for the PIN; it is useless in a hidden window.
        let engine = self.engine.upgrade();
        if engine.is_some_and(|engine| matches!(engine.snapshot().pairing, Pairing::ShowPin { .. })) {
            self.window.show();
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Computers,
    Switching,
    Clipboard,
    Control,
    General,
    News,
}

impl Page {
    const ALL: [(Page, &'static str); 6] = [
        (Page::Computers, "Computers"),
        (Page::Switching, "Switching"),
        (Page::Clipboard, "Clipboard"),
        (Page::Control, "Mouse & display"),
        (Page::General, "General"),
        (Page::News, "What's new"),
    ];
}

struct App {
    engine: Arc<Engine>,
    window: MainWindow,
    starts_hidden: bool,
    page: Page,
    /// Edited copy; sent to the engine whenever it differs from `applied`.
    settings: Settings,
    applied: Settings,
    port_in_use: u16,
    starts_with_windows: bool,
    canvas: computers::Canvas,
    address: String,
    pin: String,
    confirm_leave: bool,
    error: Option<String>,
}

impl App {
    fn new(engine: Arc<Engine>, window: MainWindow, starts_hidden: bool) -> Self {
        let settings = engine.settings();
        Self {
            engine,
            window,
            starts_hidden,
            page: Page::Computers,
            port_in_use: settings.port,
            applied: settings.clone(),
            settings,
            starts_with_windows: system::starts_with_windows(),
            canvas: computers::Canvas::default(),
            address: String::new(),
            pin: String::new(),
            confirm_leave: false,
            error: None,
        }
    }

    fn sidebar(&mut self, ui: &mut Ui, snapshot: &Snapshot, palette: &Palette) {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.add_space(10.0);
            let (area, _) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::hover());
            theme::paint_logo(ui, area, palette);
            ui.label(theme::bold("Parapar", 18.0).color(palette.text));
        });
        ui.add_space(22.0);
        for (page, label) in Page::ALL {
            if widgets::nav_item(ui, label, self.page == page, palette).clicked() {
                self.page = page;
            }
        }
        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
            ui.add_space(2.0);
            Frame::new().fill(palette.surface).corner_radius(10).inner_margin(Margin::symmetric(12, 10)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.set_height(34.0);
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    let mut active = !snapshot.locked;
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.label(theme::bold(if active { "Sharing on" } else { "Paused" }, 13.0));
                        let detail = if active { "Pointer can cross" } else { "Pointer stays here" };
                        ui.label(RichText::new(detail).size(11.5).color(palette.muted));
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::toggle(ui, &mut active, palette).changed() {
                            self.engine.set_locked(!active);
                        }
                    });
                });
            });
        });
    }

    fn banners(&mut self, ui: &mut Ui, snapshot: &Snapshot, palette: &Palette) {
        if let Some(name) = &snapshot.controlled_by {
            widgets::banner(ui, &format!("{name} is controlling this computer"), palette.pointer, palette);
        }
        if let Some((sending, name, progress)) = &snapshot.transfer {
            widgets::transfer(ui, *sending, name, *progress, palette);
        }
        let problem = snapshot.network_error.as_ref().or(self.error.as_ref()).or(snapshot.notice.as_ref());
        if let Some(text) = problem {
            widgets::banner(ui, text, palette.danger, palette);
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        let context = ui.ctx().clone();
        if context.input(|input| input.viewport().close_requested()) {
            // Closing the window leaves sharing on; the tray menu quits.
            context.send_viewport_cmd(ViewportCommand::CancelClose);
            self.window.hide();
        }
        if self.starts_hidden {
            // eframe always shows the window after the first frame, so it starts
            // cloaked and is hidden as soon as that has happened.
            if context.cumulative_frame_nr() > 0 {
                self.window.hide();
                self.starts_hidden = false;
            } else {
                context.request_repaint();
            }
        }
        let snapshot = self.engine.snapshot();
        let palette = Palette::current(ui);

        Panel::left("navigation")
            .resizable(false)
            .exact_size(212.0)
            .show_separator_line(false)
            .frame(Frame::new().fill(palette.background).inner_margin(Margin { left: 14, right: 8, top: 18, bottom: 14 }))
            .show(ui, |ui| self.sidebar(ui, &snapshot, &palette));

        egui::CentralPanel::default()
            .frame(Frame::new().fill(palette.background).inner_margin(Margin { left: 14, right: 22, top: 20, bottom: 18 }))
            .show(ui, |ui| {
                self.banners(ui, &snapshot, &palette);
                match self.page {
                    Page::Computers => self.computers_page(ui, &snapshot, &palette),
                    page => {
                        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| match page {
                            Page::Switching => self.switching_page(ui, &palette),
                            Page::Clipboard => self.clipboard_page(ui, &palette),
                            Page::Control => self.control_page(ui, &palette),
                            Page::News => self.news_page(ui, &palette),
                            _ => self.general_page(ui, &snapshot, &palette),
                        });
                    }
                }
            });
        self.pairing_dialog(&context, &snapshot, &palette);

        if self.settings != self.applied {
            self.engine.update_settings(&self.settings);
            self.applied = self.settings.clone();
            theme::apply_preference(&context, self.settings.theme);
        }
        // Latency and nearby computers change without an event.
        context.request_repaint_after(std::time::Duration::from_secs(1));
    }
}
