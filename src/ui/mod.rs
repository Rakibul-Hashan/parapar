//! The application window. It shows engine snapshots and sends commands back.
mod about;
mod computers;
mod devices;
mod extend;
mod pairing;
mod phones;
mod pages;
mod remote;
mod shapes;
mod theme;
mod tray;
mod updates;
mod widgets;

use anyhow::{anyhow, Context as _, Result};
use eframe::egui::{self, vec2, Align, ColorImage, Frame, Layout, Margin, Rect, RichText, Sense, TextureHandle, TextureOptions, Ui, UiBuilder, ViewportCommand};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use parapar::engine::{Engine, IncomingStage, Pairing, PhoneUse, Snapshot};
use parapar::platform::windows::{self as system, MainWindow, SingleInstance, WindowsPlatform};
use parapar::settings::Settings;
use parapar::platform::ExtraMonitors;
use std::path::PathBuf;
use std::time::Instant;
use std::sync::{mpsc, Arc, OnceLock, Weak};
use theme::{icon, Palette};

/// The logo with the name of the app, and some space.
const NAME_WIDTH: f32 = 124.0;
/// The room for the two round buttons in the top bar.
const BUTTONS_WIDTH: f32 = 92.0;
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
    system::monitor::disconnect_all();
    system::install::refresh();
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
            .with_inner_size([1140.0, 740.0])
            .with_min_inner_size([1040.0, 640.0])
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
            Ok(Box::new(App::new(&creation.egui_ctx, engine, window, options.hidden)?))
        }),
    )
    .map_err(|error| anyhow!("{error}"))
}

impl Shell {
    /// Runs on any thread, including the input hook, so it must be quick.
    fn engine_changed(&self) {
        self.context.request_repaint();
        let Some(snapshot) = self.engine.upgrade().map(|engine| engine.snapshot()) else { return };
        // Someone is waiting for the PIN or an answer; both are useless in a hidden window.
        let is_asked = snapshot.incoming.is_some_and(|incoming| {
            matches!(incoming.stage, IncomingStage::ShowCode(_) | IncomingStage::Asking)
        });
        if is_asked || matches!(snapshot.pairing, Pairing::ShowPin { .. }) {
            self.window.show();
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Computers,
    Extend,
    Phones,
    Team,
    Switching,
    Clipboard,
    Control,
    General,
    About,
}

impl Page {
    const TABS: [(Page, &'static str); 9] = [
        (Page::Computers, "Computers"),
        (Page::Extend, "Extend"),
        (Page::Phones, "Phone"),
        (Page::Team, "Team"),
        (Page::Switching, "Switching"),
        (Page::Clipboard, "Clipboard"),
        (Page::Control, "Mouse & display"),
        (Page::General, "General"),
        (Page::About, "About"),
    ];
}

struct App {
    engine: Arc<Engine>,
    window: MainWindow,
    logo: TextureHandle,
    grain: TextureHandle,
    starts_hidden: bool,
    page: Page,
    /// What the About page shows.
    about: about::Section,
    /// Edited copy; sent to the engine whenever it differs from `applied`.
    settings: Settings,
    applied: Settings,
    port_in_use: u16,
    starts_with_windows: bool,
    is_installed: bool,
    canvas: computers::Canvas,
    address: String,
    visit_address: String,
    /// When the internet address was copied.
    copied: Option<Instant>,
    allow_always: bool,
    pin: String,
    confirm_leave: bool,
    /// Set while the display driver is being installed or removed.
    driver_change: Option<mpsc::Receiver<Result<()>>>,
    /// The additional monitors of Windows, and when they were looked up.
    extra: Option<(Instant, ExtraMonitors)>,
    updates: updates::Updates,
    error: Option<String>,
}

impl App {
    fn new(context: &egui::Context, engine: Arc<Engine>, window: MainWindow, starts_hidden: bool) -> Result<Self> {
        let settings = engine.settings();
        let logo = image::load_from_memory(ICON)?.resize(96, 96, image::imageops::FilterType::Lanczos3).into_rgba8();
        let logo = ColorImage::from_rgba_unmultiplied([96, 96], &logo);
        Ok(Self {
            updates: updates::Updates::start(context, engine.clone(), window),
            engine,
            window,
            logo: context.load_texture("logo", logo, TextureOptions::LINEAR),
            grain: shapes::load_grain(context),
            starts_hidden,
            page: Page::Computers,
            about: about::Section::default(),
            port_in_use: settings.port,
            applied: settings.clone(),
            settings,
            starts_with_windows: system::starts_with_windows(),
            is_installed: system::install::is_installed(),
            canvas: computers::Canvas::default(),
            address: String::new(),
            visit_address: String::new(),
            copied: None,
            allow_always: false,
            pin: String::new(),
            confirm_leave: false,
            driver_change: None,
            extra: None,
            error: None,
        })
    }

    fn top_bar(&mut self, ui: &mut Ui, snapshot: &Snapshot, palette: &Palette) {
        let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::hover());
        let part = |layout| UiBuilder::new().max_rect(bar).layout(layout);
        // The width of the tabs is known after the first frame.
        let id = ui.scope_id().with("tabs");
        let width: f32 = ui.data(|data| data.get_temp(id)).unwrap_or(840.0);
        // Narrow windows have room for the symbols beside the tabs, but not for the words.
        let has_room = bar.width() - width >= 2.0 * NAME_WIDTH;
        ui.scope_builder(part(Layout::left_to_right(Align::Center)), |ui| {
            ui.add(egui::Image::new(&self.logo).fit_to_exact_size(vec2(32.0, 32.0)));
            if has_room {
                ui.label(theme::bold("Parapar", 19.0));
            }
        });
        ui.scope_builder(part(Layout::right_to_left(Align::Center)), |ui| {
            let (symbol, label) = if snapshot.locked {
                (icon::PLAY, "Sharing is paused. Click to resume.")
            } else {
                (icon::PAUSE, "Pause sharing. The pointer stays on this screen.")
            };
            if widgets::round_button(ui, symbol, label, snapshot.locked, palette).clicked() {
                self.engine.set_locked(!snapshot.locked);
            }
            if widgets::round_button(ui, icon::REFRESH, "Look for a new version", false, palette).clicked() {
                self.show_updates();
            }
            if snapshot.locked && has_room {
                ui.label(RichText::new("Paused").color(palette.muted));
            }
        });
        // In the middle, but never under the two buttons.
        let center = bar.center().x.min(bar.right() - BUTTONS_WIDTH - width / 2.0);
        let tabs = Rect::from_center_size(egui::pos2(center, bar.center().y), vec2(width, bar.height()));
        let builder = UiBuilder::new().max_rect(tabs).layout(Layout::left_to_right(Align::Center));
        let shown = ui.scope_builder(builder, |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for (page, label) in Page::TABS {
                if widgets::pill(ui, label, self.page == page, palette).clicked() {
                    self.page = page;
                }
            }
        });
        ui.data_mut(|data| data.insert_temp(id, shown.response.rect.width()));
        ui.add_space(18.0);
    }

    fn banners(&mut self, ui: &mut Ui, snapshot: &Snapshot, palette: &Palette) {
        if let Some(name) = &snapshot.controlled_by {
            widgets::banner(ui, &format!("{name} is controlling this computer"), palette.good, palette);
        }
        if let Some(name) = &snapshot.showing {
            widgets::banner(ui, &format!("{name} is using this screen as a monitor"), palette.good, palette);
        }
        for (_, name, _) in snapshot.phones.iter().filter(|(.., purpose)| *purpose == PhoneUse::Controls) {
            widgets::banner(ui, &format!("{name} is controlling this computer"), palette.good, palette);
        }
        self.visitor_banner(ui, snapshot, palette);
        self.update_banner(ui, palette);
        if !self.is_installed && self.settings.offer_install {
            widgets::card(ui, palette, |ui| self.install_row(ui, true, palette));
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
    /// Runs in a hidden window as well.
    fn logic(&mut self, _: &egui::Context, _: &mut eframe::Frame) {
        self.finish_update();
    }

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
        self.finish_driver_change();
        let snapshot = self.engine.snapshot();
        let palette = Palette::current(ui, self.grain.id());
        shapes::background(ui.painter(), ui.max_rect(), &palette);
        egui::CentralPanel::default().frame(Frame::new().inner_margin(Margin { left: 28, right: 28, top: 20, bottom: 0 })).show(
            ui,
            |ui| {
                self.top_bar(ui, &snapshot, &palette);
                self.banners(ui, &snapshot, &palette);
                if self.page == Page::Computers {
                    self.computers_page(ui, &snapshot, &palette);
                } else {
                    self.settings_page(ui, &snapshot, &palette);
                }
            },
        );
        self.pairing_dialog(&context, &snapshot, &palette);
        self.remote_dialogs(&context, &snapshot, &palette);

        if self.settings != self.applied {
            self.engine.update_settings(&self.settings);
            self.applied = self.settings.clone();
            theme::apply_preference(&context, self.settings.theme);
        }
        // Latency and nearby computers change without an event.
        context.request_repaint_after(std::time::Duration::from_secs(1));
    }
}
