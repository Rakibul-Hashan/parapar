//! Looks for new versions and installs them after a click.
use super::theme::Palette;
use super::{system, widgets, App};
use eframe::egui::{Context, ProgressBar, Spinner, Ui};
use parapar::engine::Engine;
use parapar::update::{self, Release, Version};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// GitHub's answer is a few kilobytes.
const MAX_ANSWER: u64 = 1024 * 1024;
/// Starting with Windows, the network needs a moment.
const FIRST_CHECK: Duration = Duration::from_secs(15);
const NEXT_CHECK: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Clone)]
enum State {
    Unknown,
    Checking,
    Newest,
    Available(Release),
    Downloading(Release, f32),
    /// The new program is in place and has to be started.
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
    pub fn start(context: &Context, engine: Arc<Engine>) -> Self {
        let updates = Self { state: Arc::new(Mutex::new(State::Unknown)), context: context.clone() };
        let background = updates.clone();
        std::thread::spawn(move || {
            std::thread::sleep(FIRST_CHECK);
            if let Ok(program) = std::env::current_exe() {
                update::remove_previous(&program);
            }
            loop {
                if engine.settings().find_updates {
                    background.look(false);
                }
                std::thread::sleep(NEXT_CHECK);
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
            if matches!(*state, State::Checking | State::Downloading(..) | State::Installed) {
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

    fn install(&self, release: Release) {
        self.set(State::Downloading(release.clone(), 0.0));
        let updates = self.clone();
        std::thread::spawn(move || {
            // Asks again: the release may have changed since it was found.
            let result = find_release().and_then(|newest| updates.download(&newest));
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
    Release::parse(&system::http::get(update::SOURCE, MAX_ANSWER, |_| ())?)
}

impl App {
    /// Starts the new version once it is in place.
    pub fn finish_update(&mut self) {
        if matches!(self.updates.state(), State::Installed) {
            self.updates.set(State::Unknown);
            self.replace(false);
        }
    }

    /// On every page, but only when there is something to do.
    pub fn update_banner(&mut self, ui: &mut Ui, palette: &Palette) {
        if matches!(self.updates.state(), State::Available(_) | State::Downloading(..) | State::Failed(_, Some(_))) {
            widgets::card(ui, palette, |ui| self.update_row(ui, palette));
        }
    }

    pub fn update_card(&mut self, ui: &mut Ui, palette: &Palette) {
        let is_in_banner =
            matches!(self.updates.state(), State::Available(_) | State::Downloading(..) | State::Failed(_, Some(_)));
        widgets::card(ui, palette, |ui| {
            if !is_in_banner {
                self.update_row(ui, palette);
                widgets::divider(ui, palette);
            }
            let detail = "Asks GitHub once a day. Nothing is downloaded or installed until you click.";
            widgets::toggle_row(ui, "Tell me about new versions", detail, &mut self.settings.find_updates, palette);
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
            State::Downloading(release, share) => {
                let title = format!("Downloading version {}", release.version);
                let detail = format!("{:.1} MB. Parapar restarts when it is done.", release.size as f64 / 1e6);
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
        if ui.button("Download page").on_hover_text(update::DOWNLOAD_PAGE).clicked() {
            if let Err(error) = system::open_page(update::DOWNLOAD_PAGE) {
                self.error = Some(error.to_string());
            }
        }
    }
}
