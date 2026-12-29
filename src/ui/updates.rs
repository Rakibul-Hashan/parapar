//! Looks for new versions and installs them, by itself or after a click.
use super::theme::Palette;
use super::{system, widgets, App};
use eframe::egui::{Context, ProgressBar, Spinner, Ui};
use parapar::engine::Engine;
use parapar::platform::windows::MainWindow;
use parapar::update::{self, Release, Version};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The list is less than a kilobyte.
const MAX_LIST: u64 = 64 * 1024;
/// Starting with Windows, the network needs a moment.
const FIRST_CHECK: Duration = Duration::from_secs(15);
const NEXT_CHECK: Duration = Duration::from_secs(60 * 60);
/// How often to see whether a restart would disturb somebody.
const NEXT_LOOK: Duration = Duration::from_secs(20);
/// Without mouse and keyboard for this long, nobody notices the restart.
const UNUSED: Duration = Duration::from_secs(5 * 60);

#[derive(Clone)]
enum State {
    Unknown,
    Checking,
    Newest,
    Available(Release),
    Downloading(Release, f32),
    /// The new program is in place. It starts when nobody uses this computer.
    Waiting(Version),
    /// The new program is in place and has to be started now.
    Installed,
    /// With the release if the download failed, and without if the search did.
    Failed(String, Option<Release>),
}

#[derive(Clone)]
pub struct Updates {
    state: Arc<Mutex<State>>,
    context: Context,
}

impl Updates {
    pub fn start(context: &Context, engine: Arc<Engine>, window: MainWindow) -> Self {
        let updates = Self { state: Arc::new(Mutex::new(State::Unknown)), context: context.clone() };
        let background = updates.clone();
        std::thread::spawn(move || {
            std::thread::sleep(FIRST_CHECK);
            if let Ok(program) = std::env::current_exe() {
                update::remove_previous(&program);
            }
            let mut last_check: Option<Instant> = None;
            loop {
                let settings = engine.settings();
                if settings.find_updates && last_check.is_none_or(|at| at.elapsed() >= NEXT_CHECK) {
                    last_check = Some(Instant::now());
                    background.look(false);
                    if settings.install_updates {
                        background.install_quietly();
                    }
                }
                let is_free = || !window.is_shown() && !engine.is_in_use() && system::unused_for() >= UNUSED;
                if matches!(background.state(), State::Waiting(_)) && is_free() {
                    background.set(State::Installed);
                }
                std::thread::sleep(NEXT_LOOK);
            }
        });
        updates
    }

    fn state(&self) -> State {
        self.state.lock().unwrap().clone()
    }

    fn set(&self, state: State) {
        *self.state.lock().unwrap() = state;
        self.context.request_repaint();
    }

    /// Nobody asked for a check in the background, so it does not report failures.
    fn look(&self, is_asked: bool) {
        {
            let mut state = self.state.lock().unwrap();
            if matches!(*state, State::Checking | State::Downloading(..) | State::Waiting(_) | State::Installed) {
                return;
            }
            *state = State::Checking;
        }
        self.context.request_repaint();
        self.set(match find_release() {
            Ok(release) if release.version > Version::current() => State::Available(release),
            Ok(_) => State::Newest,
            Err(error) if is_asked => State::Failed(format!("{error:#}"), None),
            Err(_) => State::Unknown,
        });
    }

    fn check_now(&self) {
        let updates = self.clone();
        std::thread::spawn(move || updates.look(true));
    }

    /// Leaves the restart for later. After a failure, the banner still offers the update,
    /// and a click there shows what is wrong.
    fn install_quietly(&self) {
        let State::Available(release) = self.state() else { return };
        self.set(State::Downloading(release.clone(), 0.0));
        self.set(match self.download(&release) {
            Ok(()) => State::Waiting(release.version),
            Err(_) => State::Available(release),
        });
    }

    fn install(&self, release: Release) {
        self.set(State::Downloading(release.clone(), 0.0));
        let updates = self.clone();
        std::thread::spawn(move || {
            // Asks again: the release may have changed since it was found.
            let result = find_release().and_then(|newest| {
                // An old list has a valid signature as well.
                anyhow::ensure!(newest.version > Version::current(), "This is the newest version.");
                updates.download(&newest)
            });
            updates.set(match result {
                Ok(()) => State::Installed,
                Err(error) => State::Failed(format!("{error:#}"), Some(release)),
            });
        });
    }

    fn download(&self, release: &Release) -> anyhow::Result<()> {
        let archive = system::http::get(&release.address, release.size, |bytes| {
            self.set(State::Downloading(release.clone(), bytes as f32 / release.size.max(1) as f32));
        })?;
        update::replace_program(&std::env::current_exe()?, &release.unpack(&archive)?)
    }
}

fn find_release() -> anyhow::Result<Release> {
    Release::read(&system::http::get(&Release::list_address(), MAX_LIST, |_| ())?)
}

impl App {
    /// Starts the new version once it is in place.
    pub fn finish_update(&mut self) {
        if matches!(self.updates.state(), State::Installed) {
            self.updates.set(State::Unknown);
            self.replace(false);
        }
    }

    /// Shows the answer where the versions are described.
    pub fn show_updates(&mut self) {
        self.page = super::Page::About;
        self.about = super::about::Section::News;
        self.updates.check_now();
    }

    /// For a copy that somebody opened from a download folder.
    pub fn install_row(&mut self, ui: &mut Ui, can_dismiss: bool, palette: &Palette) {
        let detail = "Puts it in the Start menu and on the desktop. After that you never download it again: it updates itself.";
        widgets::row(ui, "Install Parapar on this PC", detail, palette, |ui| {
            if ui.add(widgets::primary("Install", palette)).clicked() {
                self.engine.update_settings(&self.settings);
                self.engine.save_now();
                let result = system::install::install()
                    .and_then(|()| system::start_program(&system::install::program()?, false, ""));
                match result {
                    Ok(()) => super::tray::quit(),
                    Err(error) => self.error = Some(format!("{error:#}")),
                }
            }
            if can_dismiss && ui.button("Not now").clicked() {
                self.settings.offer_install = false;
            }
        });
    }

    /// On every page, but only when there is something to do.
    pub fn update_banner(&mut self, ui: &mut Ui, palette: &Palette) {
        if self.has_update_banner() {
            widgets::card(ui, palette, |ui| self.update_row(ui, palette));
        }
    }

    fn has_update_banner(&self) -> bool {
        matches!(
            self.updates.state(),
            State::Available(_) | State::Downloading(..) | State::Waiting(_) | State::Failed(_, Some(_))
        )
    }

    pub fn update_card(&mut self, ui: &mut Ui, palette: &Palette) {
        let is_in_banner = self.has_update_banner();
        widgets::card(ui, palette, |ui| {
            if !is_in_banner {
                self.update_row(ui, palette);
                widgets::divider(ui, palette);
            }
            let detail = "Asks GitHub every hour.";
            widgets::toggle_row(ui, "Look for new versions", detail, &mut self.settings.find_updates, palette);
            if self.settings.find_updates {
                widgets::divider(ui, palette);
                let detail = "Only versions signed by the maker of Parapar. The restart waits until this window is closed and nobody uses the PC.";
                let label = "Install new versions automatically";
                widgets::toggle_row(ui, label, detail, &mut self.settings.install_updates, palette);
            }
        });
    }

    fn update_row(&mut self, ui: &mut Ui, palette: &Palette) {
        let current = Version::current();
        match self.updates.state() {
            State::Unknown => widgets::row(ui, &format!("Version {current}"), "", palette, |ui| self.check_button(ui)),
            State::Newest => {
                let detail = "This is the newest version.";
                widgets::row(ui, &format!("Version {current}"), detail, palette, |ui| self.check_button(ui));
            }
            State::Checking | State::Installed => {
                widgets::row(ui, &format!("Version {current}"), "Looking for a new version…", palette, |ui| {
                    ui.add(Spinner::new().size(20.0).color(palette.muted));
                });
            }
            State::Available(release) => {
                let title = format!("Version {} is ready to download", release.version);
                let detail = format!("You have {current}. Parapar restarts by itself. Update your other PCs as well.");
                widgets::row(ui, &title, &detail, palette, |ui| {
                    if ui.add(widgets::primary("Update now", palette)).clicked() {
                        self.updates.install(release);
                    }
                });
            }
            State::Waiting(version) => {
                let title = format!("Version {version} is installed");
                let detail = "It starts by itself when this window is closed and nobody uses the PC.";
                widgets::row(ui, &title, detail, palette, |ui| {
                    if ui.add(widgets::primary("Restart now", palette)).clicked() {
                        self.updates.set(State::Installed);
                    }
                });
            }
            State::Downloading(release, share) => {
                let title = format!("Downloading version {}", release.version);
                let detail = format!("{:.1} MB", release.size as f64 / 1e6);
                widgets::row(ui, &title, &detail, palette, |ui| {
                    ui.add(ProgressBar::new(share).desired_width(180.0).desired_height(8.0).fill(palette.ink));
                });
            }
            State::Failed(problem, release) => {
                let title = if release.is_some() { "The update was not installed" } else { "Could not look for a new version" };
                widgets::row(ui, title, &problem, palette, |ui| {
                    if ui.button("Try again").clicked() {
                        match release {
                            Some(release) => self.updates.install(release),
                            None => self.updates.check_now(),
                        }
                    }
                    self.page_button(ui);
                });
            }
        }
    }

    fn check_button(&self, ui: &mut Ui) {
        if ui.button("Look for a new version").clicked() {
            self.updates.check_now();
        }
    }

    pub fn page_button(&mut self, ui: &mut Ui) {
        if ui.button("Download page").on_hover_text(Release::page()).clicked() {
            if let Err(error) = system::open_page(&Release::page()) {
                self.error = Some(error.to_string());
            }
        }
    }
}
