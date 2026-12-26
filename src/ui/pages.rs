//! Settings pages.
use super::theme::{self, Palette};
use super::{system, widgets, App};
use eframe::egui::{self, Margin, RichText, Slider, TextEdit, Ui};
use parapar::engine::Snapshot;
use parapar::settings::{Modifier, Theme};

impl App {
    pub fn switching_page(&mut self, ui: &mut Ui, palette: &Palette) {
        widgets::title(ui, "Switching", "How the pointer moves from one computer to another.", palette);
        let s = &mut self.settings.switching;
        widgets::card(ui, palette, |ui| {
            let detail = "Push the pointer past the side of a screen.";
            widgets::toggle_row(ui, "Switch at screen edges", detail, &mut s.at_edges, palette);
            ui.add_enabled_ui(s.at_edges, |ui| {
                widgets::divider(ui, palette);
                let detail = "Wait this long at the edge, to avoid switching by accident.";
                widgets::row(ui, "Edge delay", detail, palette, |ui| {
                    ui.add(Slider::new(&mut s.edge_delay_ms, 0..=1000).step_by(50.0).suffix(" ms"));
                });
                widgets::divider(ui, palette);
                widgets::row(ui, "Only while holding a key", "", palette, |ui| {
                    choice(
                        ui,
                        "modifier",
                        &mut s.modifier,
                        &[
                            (Modifier::None, "No key"),
                            (Modifier::Ctrl, "Ctrl"),
                            (Modifier::Alt, "Alt"),
                            (Modifier::Shift, "Shift"),
                        ],
                    );
                });
                widgets::divider(ui, palette);
                let detail = "Corners hold the Start button and window controls.";
                widgets::toggle_row(ui, "Do not switch in corners", detail, &mut s.skip_corners, palette);
                widgets::divider(ui, palette);
                let detail = "Keeps the pointer here during games, videos and presentations.";
                widgets::toggle_row(ui, "Do not switch from full-screen apps", detail, &mut s.skip_fullscreen, palette);
                widgets::divider(ui, palette);
                let detail = "Leaving the last screen brings you to the first one.";
                widgets::toggle_row(ui, "Go around", detail, &mut s.wrap_around, palette);
            });
        });
        widgets::card(ui, palette, |ui| {
            let detail = "Hold Ctrl + Alt + Shift and press a key.";
            widgets::toggle_row(ui, "Keyboard shortcuts", detail, &mut s.hotkeys, palette);
            for (keys, action) in [
                ("Arrow", "Go to the computer on that side"),
                ("Backspace", "Return to this computer"),
                ("L", "Keep the pointer on this screen, or release it"),
            ] {
                widgets::divider(ui, palette);
                widgets::row(ui, action, "", palette, |ui| {
                    ui.label(super::theme::bold(keys, 13.0).color(palette.muted));
                });
            }
        });
    }

    pub fn clipboard_page(&mut self, ui: &mut Ui, palette: &Palette) {
        widgets::title(ui, "Clipboard", "Copy on one computer, paste on another.", palette);
        let s = &mut self.settings.exchange;
        widgets::card(ui, palette, |ui| {
            let detail = "Text, formatted text and pictures. Passwords copied from a password manager stay here.";
            widgets::toggle_row(ui, "Share the clipboard", detail, &mut s.clipboard, palette);
            ui.add_enabled_ui(s.clipboard, |ui| {
                widgets::divider(ui, palette);
                let detail = "Copy files or folders in Explorer and paste them on another computer.";
                widgets::toggle_row(ui, "Include files", detail, &mut s.files, palette);
                widgets::divider(ui, palette);
                let detail = "Anything larger is not sent. This also limits what this computer accepts.";
                widgets::row(ui, "Size limit", detail, palette, |ui| {
                    ui.add(Slider::new(&mut s.max_megabytes, 10..=2000).logarithmic(true).suffix(" MB"));
                });
            });
        });
    }

    pub fn control_page(&mut self, ui: &mut Ui, palette: &Palette) {
        widgets::title(ui, "Mouse & display", "While you control another computer from this one.", palette);
        let s = &mut self.settings.control;
        widgets::card(ui, palette, |ui| {
            widgets::row(ui, "Pointer speed", "", palette, |ui| {
                ui.add(Slider::new(&mut s.pointer_speed, 0.25..=4.0).step_by(0.05).suffix("×"));
            });
            widgets::divider(ui, palette);
            widgets::row(ui, "Scroll speed", "", palette, |ui| {
                ui.add(Slider::new(&mut s.scroll_speed, 0.25..=4.0).step_by(0.05).suffix("×"));
            });
            widgets::divider(ui, palette);
            widgets::toggle_row(ui, "Reverse scroll direction", "", &mut s.invert_scroll, palette);
        });
        widgets::card(ui, palette, |ui| {
            let detail = "Makes it obvious which computer has the pointer.";
            widgets::toggle_row(ui, "Darken these screens while away", detail, &mut s.dim, palette);
        });
    }

    pub fn general_page(&mut self, ui: &mut Ui, snapshot: &Snapshot, palette: &Palette) {
        widgets::title(ui, "General", "This computer and its connections.", palette);
        widgets::card(ui, palette, |ui| {
            widgets::row(ui, "Name", "Shown on the other computers.", palette, |ui| {
                ui.add(TextEdit::singleline(&mut self.settings.name).margin(Margin::symmetric(10, 7)).desired_width(190.0));
            });
            widgets::divider(ui, palette);
            let addresses: Vec<String> = parapar::net::local_addresses().iter().map(ToString::to_string).collect();
            let addresses = if addresses.is_empty() { "Not connected".to_owned() } else { addresses.join(", ") };
            widgets::row(ui, "IP address", "", palette, |ui| {
                ui.label(RichText::new(addresses).color(palette.muted));
            });
            widgets::divider(ui, palette);
            widgets::row(ui, "Appearance", "", palette, |ui| {
                let themes = [(Theme::System, "Same as Windows"), (Theme::Light, "Light"), (Theme::Dark, "Dark")];
                choice(ui, "theme", &mut self.settings.theme, &themes);
            });
        });
        widgets::card(ui, palette, |ui| {
            let mut starts = self.starts_with_windows;
            let detail = "Opens in the notification area, without a window.";
            widgets::toggle_row(ui, "Start with Windows", detail, &mut starts, palette);
            if starts != self.starts_with_windows {
                match system::set_starts_with_windows(starts) {
                    Ok(()) => self.starts_with_windows = starts,
                    Err(error) => self.error = Some(error.to_string()),
                }
            }
            widgets::divider(ui, palette);
            let detail = "Needed for controlling programs on this computer that run as administrator.";
            widgets::row(ui, "Administrator rights", detail, palette, |ui| {
                if system::is_elevated() {
                    ui.label(RichText::new("On").color(palette.muted));
                } else if ui.button("Restart as administrator").clicked() {
                    self.replace(true);
                }
            });
        });
        widgets::card(ui, palette, |ui| {
            let detail = "Must be allowed by the firewall. Other computers find it by themselves.";
            widgets::row(ui, "Network port", detail, palette, |ui| {
                if self.settings.port != self.port_in_use && ui.button("Restart to use it").clicked() {
                    self.replace(false);
                }
                ui.add(egui::DragValue::new(&mut self.settings.port).range(1024..=65535));
            });
            for address in &snapshot.addresses {
                widgets::divider(ui, palette);
                widgets::row(ui, address, "Connected by address.", palette, |ui| {
                    if ui.button("Remove").clicked() {
                        self.engine.remove_address(address);
                    }
                });
            }
            widgets::divider(ui, palette);
            let detail = "Disconnects this computer from all others. They need a new PIN to connect again.";
            widgets::row(ui, "Leave this group", detail, palette, |ui| {
                if !self.confirm_leave {
                    self.confirm_leave = ui.button("Leave").clicked();
                    return;
                }
                if ui.button(RichText::new("Yes, leave").color(palette.danger)).clicked() {
                    self.engine.leave_group();
                    self.confirm_leave = false;
                }
                if ui.button("Stay").clicked() {
                    self.confirm_leave = false;
                }
            });
        });
    }

    /// The change log that is also shipped as a file, newest version first.
    pub fn news_page(&self, ui: &mut Ui, palette: &Palette) {
        let version = format!("You are using version {}.", env!("CARGO_PKG_VERSION"));
        widgets::title(ui, "What's new", &version, palette);
        // The part before the first version only explains the file.
        for release in include_str!("../../CHANGELOG.md").split("\n## ").skip(1) {
            let mut lines = release.lines();
            widgets::card(ui, palette, |ui| {
                ui.add_space(6.0);
                let version = lines.next().unwrap_or_default().replace(['[', ']'], "");
                ui.label(theme::bold(&version, 16.0));
                for line in lines.filter(|line| !line.trim().is_empty()) {
                    if let Some(heading) = line.strip_prefix("### ") {
                        ui.add_space(6.0);
                        ui.label(theme::bold(heading, 13.5).color(palette.brand));
                    } else if let Some(item) = line.strip_prefix("- ") {
                        ui.horizontal_top(|ui| {
                            ui.label(RichText::new("•").color(palette.muted));
                            ui.add(egui::Label::new(item.replace('`', "")).wrap());
                        });
                    } else {
                        ui.label(line);
                    }
                }
                ui.add_space(6.0);
            });
        }
    }

    fn replace(&mut self, as_administrator: bool) {
        self.engine.update_settings(&self.settings);
        self.engine.save_now();
        match system::start_replacement(as_administrator, "") {
            Ok(()) => super::tray::quit(),
            Err(error) => self.error = Some(error.to_string()),
        }
    }
}

fn choice<T: Copy + PartialEq>(ui: &mut Ui, id: &str, value: &mut T, options: &[(T, &str)]) {
    let current = options.iter().find(|(option, _)| option == value).map_or("", |(_, label)| label);
    egui::ComboBox::from_id_salt(id).selected_text(current).width(150.0).show_ui(ui, |ui| {
        for (option, label) in options {
            ui.selectable_value(value, *option, *label);
        }
    });
}
