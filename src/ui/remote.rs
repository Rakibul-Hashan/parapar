//! The computers of teammates: seeing and controlling them, and letting them in.
use super::shapes;
use super::theme::{bold, bold_font, icon, icon_font, Palette};
use super::{devices, pairing, widgets, App};
use eframe::egui::{self, vec2, Align2, Color32, Margin, RichText, Sense, Spinner, TextEdit, Ui};
use parapar::engine::{Dialog, Incoming, IncomingStage, InternetStatus, Snapshot, Teammate};
use parapar::internet;

impl App {
    pub fn team_page(&mut self, ui: &mut Ui, snapshot: &Snapshot, palette: &Palette) {
        widgets::card(ui, palette, |ui| {
            if snapshot.team.is_empty() {
                let detail = "Teammates on the same Wi-Fi appear here when Parapar 0.8 is open on their computer. For \
                              others, turn on Internet access below.";
                widgets::row(ui, "Nobody found yet", detail, palette, |_| ());
            }
            for (index, mate) in snapshot.team.iter().enumerate() {
                if index > 0 {
                    widgets::divider(ui, palette);
                }
                self.teammate_row(ui, mate, palette);
            }
        });
        widgets::card(ui, palette, |ui| self.internet_rows(ui, snapshot, palette));
        let confirmed: Vec<_> = snapshot.team.iter().filter_map(|mate| Some((mate, mate.always?))).collect();
        if !confirmed.is_empty() {
            widgets::card(ui, palette, |ui| {
                for (index, (mate, always)) in confirmed.into_iter().enumerate() {
                    if index > 0 {
                        widgets::divider(ui, palette);
                    }
                    self.always_row(ui, mate, always, palette);
                }
            });
        }
        widgets::card(ui, palette, |ui| {
            let detail = "Others can ask to see or control this computer. Turn this off to let nobody in, not even \
                          those who need no question.";
            widgets::toggle_row(ui, "Let teammates ask", detail, &mut self.settings.accept_remote, palette);
            widgets::divider(ui, palette);
            let detail = "Paste the internet address that your teammate sent you, or type an IP address.";
            widgets::row(ui, "Connect by address", detail, palette, |ui| self.visit_field(ui, palette));
        });
        widgets::card(ui, palette, |ui| {
            let detail = "The first time, your teammate tells you a code. After that they only click Allow, or let you \
                          in without being asked. Their computer must be on and unlocked, with Parapar open.";
            widgets::row(ui, "How it works", detail, palette, |_| ());
            widgets::divider(ui, palette);
            let detail = "Click into it to type there. Text you copy with Ctrl+C there can be pasted here, and the \
                          other way round.";
            widgets::row(ui, "In the window of a teammate", detail, palette, |_| ());
        });
    }

    fn internet_rows(&mut self, ui: &mut Ui, snapshot: &Snapshot, palette: &Palette) {
        let detail = "For teammates on another Wi-Fi. Both of you turn this on. The free public servers of iroh.computer \
                      help the two computers find each other. They see the IP addresses, never your screen or keys.";
        widgets::toggle_row(ui, "Internet access", detail, &mut self.settings.internet, palette);
        if !self.settings.internet {
            return;
        }
        widgets::divider(ui, palette);
        let address = internet::address(&self.settings.internet_key);
        let detail = match &snapshot.internet {
            InternetStatus::Online => "Send it to your teammate. They paste it under Connect by address.".to_owned(),
            InternetStatus::Failed(reason) => format!("Not available: {reason}. Trying again."),
            InternetStatus::Off | InternetStatus::Connecting => "Connecting to the internet…".to_owned(),
        };
        widgets::row(ui, "Your internet address", &detail, palette, |ui| {
            let is_copied = self.copied.is_some_and(|at| at.elapsed().as_secs() < 3);
            let label = if is_copied { "Copied" } else { "Copy" };
            if ui.add(widgets::primary(label, palette)).on_hover_text(&address).clicked() {
                ui.copy_text(address.clone());
                self.copied = Some(std::time::Instant::now());
            }
            let color = if snapshot.internet == InternetStatus::Online { palette.good } else { palette.muted };
            widgets::dot(ui, color);
        });
    }

    /// Whether a teammate gets into this computer without a question.
    fn always_row(&self, ui: &mut Ui, mate: &Teammate, always: Option<bool>, palette: &Palette) {
        let detail = match always {
            None => "You are asked every time.",
            Some(true) => "Can use this computer at any time, also while nobody is here.",
            Some(false) => "Can watch this screen at any time, also while nobody is here.",
        };
        let mut is_on = always.is_some();
        let label = format!("Let {} in without asking", mate.name);
        widgets::toggle_row(ui, &label, detail, &mut is_on, palette);
        if is_on != always.is_some() {
            self.engine.set_always(mate.id, is_on.then_some(true));
        }
    }

    fn visit_field(&mut self, ui: &mut Ui, palette: &Palette) {
        let ready = !self.visit_address.trim().is_empty();
        let label = "Ask for access to this address";
        let clicked = widgets::round_button(ui, icon::ARROW, label, ready, palette).clicked();
        let field = TextEdit::singleline(&mut self.visit_address)
            .hint_text("Address")
            .background_color(palette.field)
            .margin(Margin::symmetric(14, 8))
            .desired_width(150.0);
        let entered = ui.add(field).lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
        if ready && (clicked || entered) {
            self.visit(self.visit_address.trim().to_owned());
        }
    }

    fn visit(&mut self, address: String) {
        self.pin.clear();
        self.engine.visit(address);
    }

    fn teammate_row(&mut self, ui: &mut Ui, mate: &Teammate, palette: &Palette) {
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let (tile, _) = ui.allocate_exact_size(vec2(44.0, 44.0), Sense::hover());
            let color = if mate.is_nearby || mate.is_on_internet {
                shapes::gradient(ui.painter(), tile, 12.0, &shapes::CORAL, palette);
                Color32::WHITE
            } else {
                ui.painter().rect_filled(tile, 12.0, palette.field);
                palette.muted
            };
            ui.painter().text(tile.center(), Align2::CENTER_CENTER, devices::symbol(mate.kind), icon_font(23.0), color);
            ui.add_space(6.0);
            ui.vertical(|ui| {
                ui.set_width((ui.available_width() - 200.0).max(140.0));
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.add_space(2.0);
                ui.add(egui::Label::new(bold(&mate.name, 16.0)).truncate());
                let detail = match mate.session {
                    Some(true) => "You control it",
                    Some(false) => "You see it",
                    None if mate.is_nearby && mate.is_known => "On this network",
                    None if mate.is_nearby => "Needs a code the first time",
                    None if mate.is_on_internet => "Over the internet",
                    None => "Not found on this network",
                };
                ui.label(RichText::new(detail).size(13.5).color(palette.muted));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if mate.session.is_some() {
                    if ui.add(widgets::primary("Stop", palette)).clicked() {
                        self.engine.end_visit(mate.id);
                    }
                    return;
                }
                if let Some(address) = &mate.address {
                    if ui.add(widgets::primary("Connect", palette)).clicked() {
                        self.visit(address.clone());
                    }
                }
                let is_saved = self.engine.settings().teammates.iter().any(|saved| saved.id == mate.id);
                if is_saved && ui.button("Forget").on_hover_text("Ask for a code again next time").clicked() {
                    self.engine.forget_teammate(mate.id);
                }
            });
        });
        ui.add_space(8.0);
    }

    /// Who sees this computer, on every page.
    pub fn visitor_banner(&self, ui: &mut Ui, snapshot: &Snapshot, palette: &Palette) {
        let Some(Incoming { name, stage: IncomingStage::Active { control }, .. }) = &snapshot.incoming else { return };
        let text = if *control { "is controlling this computer" } else { "is seeing this computer" };
        egui::Frame::new().fill(palette.surface).corner_radius(20).inner_margin(Margin::symmetric(18, 7)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                widgets::dot(ui, palette.good);
                ui.label(format!("{name} {text}"));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(widgets::primary("Stop", palette)).clicked() {
                        self.engine.end_visitor();
                    }
                });
            });
        });
        ui.add_space(6.0);
    }

    pub fn remote_dialogs(&mut self, context: &egui::Context, snapshot: &Snapshot, palette: &Palette) {
        if let Some(incoming) = &snapshot.incoming {
            if matches!(incoming.stage, IncomingStage::ShowCode(_) | IncomingStage::Asking) {
                return modal(context, "visitor", palette, |ui| self.visitor_dialog(ui, incoming, palette));
            }
        }
        // The choice is made anew for every request.
        self.allow_always = false;
        if snapshot.dialog != Dialog::Idle {
            modal(context, "visit", palette, |ui| self.visit_dialog(ui, &snapshot.dialog, palette));
        }
    }

    fn visitor_dialog(&mut self, ui: &mut Ui, incoming: &Incoming, palette: &Palette) {
        let Incoming { name, address, stage } = incoming;
        let note = |ui: &mut Ui, text: &str| ui.label(RichText::new(text).size(13.5).color(palette.muted));
        if let IncomingStage::ShowCode(code) = stage {
            ui.label(bold(format!("{name} asks for access"), 22.0));
            ui.label(RichText::new("If you know them, tell them this code:").color(palette.muted));
            let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), 118.0), Sense::hover());
            shapes::gradient(ui.painter(), area, 24.0, &shapes::CORAL, palette);
            let (first, second) = code.split_at(3);
            let code = format!("{first} {second}");
            ui.painter().text(area.center(), Align2::CENTER_CENTER, code, bold_font(58.0), Color32::WHITE);
            note(ui, &format!("From {address}. The code alone does not let them in; you are asked once more."));
            pairing::button_row(ui, |ui| {
                if ui.button("Refuse").clicked() {
                    self.engine.end_visitor();
                }
            });
            self.allow_always = false;
            return;
        }
        ui.label(bold(format!("Let {name} in?"), 22.0));
        let text = "They will see everything on this screen until one of you stops. A sign with a Stop button stays at \
                    the top of the screen.";
        ui.label(RichText::new(text).color(palette.muted));
        ui.horizontal(|ui| {
            widgets::toggle(ui, &mut self.allow_always, "Do not ask again", palette);
            ui.label(format!("Do not ask again for {name}"));
        });
        if self.allow_always {
            note(ui, "They can then connect at any time, also while nobody is here. Change it on the Team page.");
        }
        ui.add_space(4.0);
        let wide = vec2(ui.available_width(), 40.0);
        if ui.add_sized(wide, widgets::primary("Allow mouse and keyboard", palette)).clicked() {
            self.engine.answer_visitor(Some(true), std::mem::take(&mut self.allow_always));
        }
        if ui.add_sized(wide, egui::Button::new("Only let them watch")).clicked() {
            self.engine.answer_visitor(Some(false), std::mem::take(&mut self.allow_always));
        }
        if ui.add_sized(wide, egui::Button::new("Refuse")).clicked() {
            self.engine.answer_visitor(None, std::mem::take(&mut self.allow_always));
        }
        note(ui, &format!("From {address}"));
    }

    fn visit_dialog(&mut self, ui: &mut Ui, dialog: &Dialog, palette: &Palette) {
        let wait = |ui: &mut Ui, text: String| {
            ui.horizontal(|ui| {
                ui.add(Spinner::new().color(palette.text));
                ui.label(text);
            });
        };
        let label = match dialog {
            Dialog::Idle => return,
            Dialog::EnterCode { name } => {
                ui.label(bold(format!("Enter the code from {name}"), 22.0));
                ui.label(RichText::new("It is on their screen now. Call or ask them.").color(palette.muted));
                if let Some(code) = self.pin_field(ui, palette) {
                    match code {
                        Some(code) => self.engine.enter_code(code),
                        None => self.engine.dismiss_visit(),
                    }
                }
                return;
            }
            Dialog::Connecting { name } => {
                wait(ui, format!("Connecting to {name}…"));
                "Cancel"
            }
            Dialog::Waiting { name } => {
                wait(ui, format!("Waiting for {name} to allow it…"));
                "Cancel"
            }
            Dialog::Failed { name, reason } => {
                ui.label(bold(format!("No access to {name}"), 22.0));
                ui.label(RichText::new(pairing::explain(reason)).color(palette.muted));
                "Close"
            }
        };
        pairing::button_row(ui, |ui| {
            if ui.button(label).clicked() {
                self.engine.dismiss_visit();
            }
        });
    }
}

fn modal(context: &egui::Context, id: &str, palette: &Palette, content: impl FnOnce(&mut Ui)) {
    let frame = egui::Frame::new().fill(palette.surface).corner_radius(34).inner_margin(Margin::same(28));
    let modal = egui::Modal::new(egui::Id::unique(id)).frame(frame).backdrop_color(palette.scrim);
    modal.show(context, |ui| {
        ui.set_width(380.0);
        ui.spacing_mut().item_spacing.y = 10.0;
        content(ui);
    });
}
