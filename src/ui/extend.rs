//! Using the screens of other computers as monitors of this one.
use super::shapes;
use super::theme::{bold, icon_font, Palette};
use super::{devices, system, widgets, App};
use eframe::egui::{self, vec2, Align2, Button, Color32, RichText, Sense, Spinner, Ui};
use parapar::engine::{Computer, Snapshot};
use parapar::platform::windows::monitor;
use parapar::platform::{ExtraMonitors, Projection};
use std::sync::mpsc;
use std::time::{Duration, Instant};

impl App {
    pub fn extend_page(&mut self, ui: &mut Ui, snapshot: &Snapshot, palette: &Palette) {
        let extra = self.extra_monitors();
        if self.driver_change.is_some() || !matches!(extra, ExtraMonitors::Available(_)) {
            widgets::card(ui, palette, |ui| self.driver_row(ui, extra, palette));
        }
        widgets::card(ui, palette, |ui| {
            let mut others = snapshot.computers.iter().filter(|c| !c.is_me && c.online).peekable();
            if others.peek().is_none() {
                let detail = "Connect a computer on the Computers page first. Parapar must be open there.";
                widgets::row(ui, "No computer is connected", detail, palette, |_| ());
            }
            let mut is_first = true;
            for computer in others {
                if !std::mem::take(&mut is_first) {
                    widgets::divider(ui, palette);
                }
                self.monitor_row(ui, computer, extra, palette);
            }
        });
        widgets::card(ui, palette, |ui| {
            let detail = "Computers you are connected with can extend or duplicate their desktop here.";
            let on = &mut self.settings.accept_screens;
            widgets::toggle_row(ui, "Let others use this screen", detail, on, palette);
            widgets::divider(ui, palette);
            let detail = "Change the size, scale and position of every monitor.";
            widgets::row(ui, "Windows display settings", detail, palette, |ui| {
                if ui.button("Open").clicked() {
                    if let Err(error) = system::open_display_settings() {
                        self.error = Some(error.to_string());
                    }
                }
            });
            if matches!(extra, ExtraMonitors::Available(_)) && monitor::is_ours() {
                widgets::divider(ui, palette);
                let detail = "Removes the display driver that Parapar installed.";
                let is_in_use = snapshot.computers.iter().any(|c| matches!(c.projection, Some((Projection::Extend, _))));
                widgets::row(ui, "Additional monitors", detail, palette, |ui| {
                    if ui.add_enabled(!is_in_use && self.driver_change.is_none(), Button::new("Remove")).clicked() {
                        self.change_driver(ui.ctx(), monitor::REMOVE_OPTION);
                    }
                });
            }
        });
    }

    /// Asking Windows takes too long to do it for every frame.
    fn extra_monitors(&mut self) -> ExtraMonitors {
        match self.extra {
            Some((at, extra)) if at.elapsed() < Duration::from_secs(1) => extra,
            _ => {
                let extra = self.engine.extra_monitors();
                self.extra = Some((Instant::now(), extra));
                extra
            }
        }
    }

    fn driver_row(&mut self, ui: &mut Ui, extra: ExtraMonitors, palette: &Palette) {
        if self.driver_change.is_some() {
            let detail = "Answer the questions from Windows. The screen may flicker for a moment.";
            return widgets::row(ui, "Changing the display driver", detail, palette, |ui| {
                ui.add(Spinner::new().size(20.0).color(palette.muted));
            });
        }
        if extra == ExtraMonitors::Unsupported {
            let detail = "There is no display driver for computers with an ARM processor. Duplicating works.";
            return widgets::row(ui, "This computer cannot be extended", detail, palette, |_| ());
        }
        let detail = "Windows needs a display driver for this. Installing it once takes administrator rights. \
                      It is the open source Virtual Display Driver, signed by SignPath Foundation.";
        widgets::row(ui, "Set up additional monitors", detail, palette, |ui| {
            if ui.add(widgets::primary("Install", palette)).clicked() {
                self.change_driver(ui.ctx(), monitor::INSTALL_OPTION);
            }
        });
    }

    fn monitor_row(&mut self, ui: &mut Ui, computer: &Computer, extra: ExtraMonitors, palette: &Palette) {
        let id = computer.placement.id;
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let (tile, _) = ui.allocate_exact_size(vec2(44.0, 44.0), Sense::hover());
            shapes::gradient(ui.painter(), tile, 12.0, &shapes::VIOLET, palette);
            let symbol = devices::symbol(computer.kind);
            ui.painter().text(tile.center(), Align2::CENTER_CENTER, symbol, icon_font(23.0), Color32::WHITE);
            ui.add_space(6.0);
            ui.vertical(|ui| {
                ui.set_width((ui.available_width() - 200.0).max(140.0));
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.add_space(2.0);
                ui.add(egui::Label::new(bold(&computer.placement.name, 16.0)).truncate());
                let screen = computer.placement.screen.monitors[0];
                let detail = match computer.projection {
                    Some((_, false)) => "Starting…".to_owned(),
                    Some((Projection::Extend, true)) => "Additional monitor of this computer".to_owned(),
                    Some((Projection::Duplicate, true)) => "Shows the same as the main monitor".to_owned(),
                    None => format!("{} × {}", screen.width(), screen.height()),
                };
                ui.label(RichText::new(detail).size(13.5).color(palette.muted));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if computer.projection.is_some() {
                    if ui.add(widgets::primary("Stop", palette)).clicked() {
                        self.engine.stop_projection(id);
                    }
                    return;
                }
                let can_extend = matches!(extra, ExtraMonitors::Available(_)) && self.driver_change.is_none();
                let extend = ui.add_enabled(can_extend, widgets::primary("Extend", palette));
                if extend.on_disabled_hover_text("Set up additional monitors first").clicked() {
                    self.engine.start_projection(id, Projection::Extend);
                }
                let duplicate = ui.button("Duplicate").on_hover_text("Show the same picture on both screens");
                if duplicate.clicked() {
                    self.engine.start_projection(id, Projection::Duplicate);
                }
            });
        });
        ui.add_space(8.0);
    }

    /// Runs beside the window, which stays usable during the questions.
    fn change_driver(&mut self, context: &egui::Context, option: &'static str) {
        let (sender, receiver) = mpsc::channel();
        self.driver_change = Some(receiver);
        self.error = None;
        let context = context.clone();
        std::thread::spawn(move || {
            let _ = sender.send(monitor::change_driver(option));
            context.request_repaint();
        });
    }

    pub fn finish_driver_change(&mut self) {
        let Some(result) = self.driver_change.as_ref().and_then(|receiver| receiver.try_recv().ok()) else { return };
        self.driver_change = None;
        self.extra = None;
        self.error = result.err().map(|error| format!("Display driver: {error:#}"));
    }
}
