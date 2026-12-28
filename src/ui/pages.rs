//! Settings pages.
use super::shapes::{self, Art, Gradient};
use super::theme::{self, Palette};
use super::{system, widgets, App, Page};
use eframe::egui::{self, vec2, Margin, Rect, RichText, TextEdit, Ui, UiBuilder};
use parapar::engine::{Incoming, IncomingStage, Snapshot};
use parapar::platform::Projection;
use parapar::settings::{Modifier, Theme};

const HERO_WIDTH: f32 = 292.0;
const GAP: f32 = 16.0;

impl App {
    /// Settings on the left, and what they amount to on the right.
    pub fn settings_page(&mut self, ui: &mut Ui, snapshot: &Snapshot, palette: &Palette) {
        let page = self.page;
        let (title, subtitle) = match page {
            Page::Extend => ("Extend", "Use the screen of another computer as a monitor of this one."),
            Page::Phones => ("Phone", "Show an Android phone on this PC, or control this PC from the phone."),
            Page::Team => ("Team", "See and control the PC of a teammate, if they allow it."),
            Page::Switching => ("Switching", "How the pointer moves from one computer to another."),
            Page::Clipboard => ("Clipboard", "Copy on one computer, paste on another."),
            Page::Control => ("Mouse & display", "While you control another computer from this one."),
            Page::News => ("What's new", "Every change, newest version first."),
            Page::General | Page::Computers => ("General", "This computer and its connections."),
        };
        widgets::title(ui, title, subtitle, palette);
        let area = ui.available_rect_before_wrap();
        let (left, right) = area.split_left_right_at_x(area.right() - HERO_WIDTH);
        let hero = Rect::from_min_size(right.min, vec2(HERO_WIDTH, (area.height() - 24.0).min(400.0)));
        let (label, text, colors, art) = self.summary(snapshot);
        widgets::hero(ui, hero, label, &text, colors, art, palette);
        ui.scope_builder(UiBuilder::new().max_rect(left.with_max_x(left.right() - GAP)), |ui| {
            widgets::scroll(ui, title, |ui| {
                match page {
                    Page::Extend => self.extend_page(ui, snapshot, palette),
                    Page::Phones => self.phones_page(ui, snapshot, palette),
                    Page::Team => self.team_page(ui, snapshot, palette),
                    Page::Switching => self.switching_page(ui, palette),
                    Page::Clipboard => self.clipboard_page(ui, palette),
                    Page::Control => self.control_page(ui, palette),
                    Page::News => {
                        self.update_card(ui, palette);
                        news_page(ui, palette);
                    },
                    Page::General | Page::Computers => self.general_page(ui, snapshot, palette),
                }
                ui.add_space(18.0);
            });
        });
    }

    /// The current settings of a page in one sentence.
    fn summary(&self, snapshot: &Snapshot) -> (&'static str, String, &'static Gradient, Art) {
        let s = &self.settings;
        match self.page {
            Page::Extend => {
                let count = |wanted| {
                    let shown = snapshot.computers.iter().filter_map(|c| c.projection);
                    shown.filter(|&(projection, is_shown)| is_shown && projection == wanted).count()
                };
                let text = match (count(Projection::Extend), count(Projection::Duplicate)) {
                    (0, 0) => "Every computer shows its own desktop",
                    (0, _) => "This desktop is also shown on another computer",
                    (1, _) => "This desktop continues on another computer",
                    _ => "This desktop continues on other computers",
                };
                ("Now", text.into(), &shapes::VIOLET, Art::Fans)
            }
            Page::Phones => {
                let text = match (snapshot.phones.len(), s.accept_phones) {
                    (0, false) => "Phones cannot connect to this PC",
                    (0, true) => "No phone is connected",
                    (1, _) => "One phone is connected",
                    _ => "Several phones are connected",
                };
                ("Now", text.into(), &shapes::TEAL, Art::Chain)
            }
            Page::Team => {
                let open = snapshot.team.iter().filter(|mate| mate.session.is_some()).count();
                let text = match (&snapshot.incoming, open) {
                    (Some(Incoming { name, stage: IncomingStage::Active { .. }, .. }), _) => {
                        format!("{name} sees this computer")
                    }
                    (_, 0) => "Nobody sees this computer".into(),
                    (_, 1) => "You are connected to one teammate".into(),
                    (_, count) => format!("You are connected to {count} teammates"),
                };
                ("Now", text, &shapes::CORAL, Art::Chain)
            }
            Page::Switching => {
                let key = match s.switching.modifier {
                    Modifier::None => "",
                    Modifier::Ctrl => " while you hold Ctrl",
                    Modifier::Alt => " while you hold Alt",
                    Modifier::Shift => " while you hold Shift",
                };
                let text = match (s.switching.at_edges, s.switching.edge_delay_ms) {
                    (false, _) if s.switching.hotkeys => "The pointer crosses only with a keyboard shortcut".into(),
                    (false, _) => "The pointer stays on this computer".into(),
                    (true, 0) => format!("The pointer crosses at the edge{key}"),
                    (true, delay) => format!("The pointer crosses after {delay} ms at the edge{key}"),
                };
                ("Now", text, &shapes::AMBER, Art::Rings)
            }
            Page::Clipboard => {
                let text = match (s.exchange.clipboard, s.exchange.files) {
                    (false, _) => "Nothing you copy leaves this computer".into(),
                    (true, false) => "Text and pictures are shared, files are not".into(),
                    (true, true) => format!("Text, pictures and files up to {} MB are shared", s.exchange.max_megabytes),
                };
                ("Now", text, &shapes::TEAL, Art::Sunrise)
            }
            Page::Control => {
                let text = format!("The pointer moves at {:.2}× speed on other computers", s.control.pointer_speed);
                ("Now", text, &shapes::PINK, Art::Fans)
            }
            Page::News => ("Installed", format!("Version {}", env!("CARGO_PKG_VERSION")), &shapes::CORAL, Art::Rings),
            Page::General | Page::Computers => {
                ("Seen by others as", s.name.clone(), &shapes::VIOLET, Art::Chain)
            }
        }
    }

    fn switching_page(&mut self, ui: &mut Ui, palette: &Palette) {
        let s = &mut self.settings.switching;
        widgets::card(ui, palette, |ui| {
            let detail = "Push the pointer past the side of a screen.";
            widgets::toggle_row(ui, "Switch at screen edges", detail, &mut s.at_edges, palette);
            ui.add_enabled_ui(s.at_edges, |ui| {
                widgets::divider(ui, palette);
                let detail = "Wait this long at the edge, to avoid switching by accident.";
                widgets::row(ui, "Edge delay", detail, palette, |ui| {
                    widgets::slider(ui, &mut s.edge_delay_ms, 0..=1000, 50.0, " ms", palette);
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
                    ui.label(theme::bold(keys, 14.0).color(palette.muted));
                });
            }
        });
    }

    fn clipboard_page(&mut self, ui: &mut Ui, palette: &Palette) {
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
                    widgets::slider(ui, &mut s.max_megabytes, 10..=2000, 10.0, " MB", palette);
                });
            });
        });
    }

    fn control_page(&mut self, ui: &mut Ui, palette: &Palette) {
        let s = &mut self.settings.control;
        widgets::card(ui, palette, |ui| {
            widgets::row(ui, "Pointer speed", "", palette, |ui| {
                widgets::slider(ui, &mut s.pointer_speed, 0.25..=4.0, 0.05, "×", palette);
            });
            widgets::divider(ui, palette);
            widgets::row(ui, "Scroll speed", "", palette, |ui| {
                widgets::slider(ui, &mut s.scroll_speed, 0.25..=4.0, 0.05, "×", palette);
            });
            widgets::divider(ui, palette);
            widgets::toggle_row(ui, "Reverse scroll direction", "", &mut s.invert_scroll, palette);
        });
        widgets::card(ui, palette, |ui| {
            let detail = "Makes it obvious which computer has the pointer.";
            widgets::toggle_row(ui, "Darken these screens while away", detail, &mut s.dim, palette);
        });
    }

    fn general_page(&mut self, ui: &mut Ui, snapshot: &Snapshot, palette: &Palette) {
        widgets::card(ui, palette, |ui| {
            widgets::row(ui, "Name", "Shown on the other computers.", palette, |ui| {
                ui.add(TextEdit::singleline(&mut self.settings.name).margin(Margin::symmetric(14, 8)).desired_width(190.0));
            });
            widgets::divider(ui, palette);
            let addresses: Vec<String> = parapar::net::local_addresses().iter().map(ToString::to_string).collect();
            let addresses = if addresses.is_empty() { "Not connected".to_owned() } else { addresses.join(", ") };
            widgets::row(ui, "IP address", "", palette, |ui| {
                ui.label(RichText::new(addresses).color(palette.muted));
            });
            widgets::divider(ui, palette);
            let detail = "Lists phones, Macs, printers and PCs without Parapar as well.";
            widgets::toggle_row(ui, "Find all devices on this network", detail, &mut self.settings.find_devices, palette);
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

    pub fn replace(&mut self, as_administrator: bool) {
        self.engine.update_settings(&self.settings);
        self.engine.save_now();
        // Nobody wants a window that opens by itself.
        let arguments = if self.window.is_shown() { "" } else { "--hidden" };
        match system::start_replacement(as_administrator, arguments) {
            Ok(()) => super::tray::quit(),
            Err(error) => self.error = Some(error.to_string()),
        }
    }
}

/// The change log that is also shipped as a file, newest version first.
fn news_page(ui: &mut Ui, palette: &Palette) {
    // The part before the first version only explains the file.
    for release in include_str!("../../CHANGELOG.md").split("\n## ").skip(1) {
        let mut lines = release.lines();
        widgets::card(ui, palette, |ui| {
            ui.add_space(6.0);
            let version = lines.next().unwrap_or_default().replace(['[', ']'], "");
            ui.label(theme::bold(&version, 18.0));
            for line in lines.filter(|line| !line.trim().is_empty()) {
                if let Some(heading) = line.strip_prefix("### ") {
                    ui.add_space(6.0);
                    ui.label(theme::bold(heading, 14.0).color(palette.muted));
                } else if let Some(item) = line.strip_prefix("- ") {
                    ui.horizontal_top(|ui| {
                        ui.label(RichText::new("•").color(palette.muted));
                        ui.add(egui::Label::new(item.replace("**", "").replace('`', "")).wrap());
                    });
                } else {
                    ui.label(line);
                }
            }
            ui.add_space(6.0);
        });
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
