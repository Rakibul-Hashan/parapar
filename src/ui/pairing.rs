//! Dialogs for connecting a new computer.
use super::shapes;
use super::theme::{bold, bold_font, Palette};
use super::{widgets, App};
use eframe::egui::{self, vec2, Align, Align2, Color32, Layout, Margin, RichText, Sense, Spinner, TextEdit, Ui};
use parapar::engine::{Pairing, Snapshot};

impl App {
    pub fn pairing_dialog(&mut self, context: &egui::Context, snapshot: &Snapshot, palette: &Palette) {
        if snapshot.pairing == Pairing::Idle {
            return;
        }
        let frame = egui::Frame::new().fill(palette.surface).corner_radius(34).inner_margin(Margin::same(28));
        let modal = egui::Modal::new(egui::Id::unique("pairing")).frame(frame).backdrop_color(palette.scrim);
        let response = modal.show(context, |ui| {
            ui.set_width(360.0);
            ui.spacing_mut().item_spacing.y = 10.0;
            match &snapshot.pairing {
                Pairing::Idle => {}
                Pairing::ShowPin { name, pin } => {
                    ui.label(bold(format!("{name} wants to connect"), 22.0));
                    ui.label(RichText::new("Type this PIN there:").color(palette.muted));
                    let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), 118.0), Sense::hover());
                    shapes::gradient(ui.painter(), area, 24.0, &shapes::VIOLET, palette);
                    let (first, second) = pin.split_at(3);
                    let pin = format!("{first} {second}");
                    let center = area.center();
                    ui.painter().text(center, Align2::CENTER_CENTER, pin, bold_font(58.0), Color32::WHITE);
                    let warning = "Both devices will be able to control each other. Cancel if you did not start this.";
                    ui.label(RichText::new(warning).size(13.5).color(palette.muted));
                    self.close_button(ui, "Cancel");
                }
                Pairing::Connecting | Pairing::Checking => {
                    ui.horizontal(|ui| {
                        ui.add(Spinner::new().color(palette.text));
                        ui.label("Connecting…");
                    });
                    self.close_button(ui, "Cancel");
                }
                Pairing::EnterPin { name } => self.enter_pin(ui, name, palette),
                Pairing::Failed(reason) => {
                    ui.label(bold("Could not connect", 22.0));
                    ui.label(RichText::new(explain(reason)).color(palette.muted));
                    self.close_button(ui, "Close");
                }
                Pairing::Done(_) => {
                    ui.label(bold("Connected", 22.0));
                    let text = "Drag the screens to match your desk, then move the pointer across the edge.";
                    ui.label(RichText::new(text).color(palette.muted));
                    self.close_button(ui, "Done");
                }
            }
        });
        let is_finished = matches!(snapshot.pairing, Pairing::Done(_) | Pairing::Failed(_));
        if is_finished && response.should_close() {
            self.engine.dismiss_pairing();
        }
    }

    fn enter_pin(&mut self, ui: &mut Ui, name: &str, palette: &Palette) {
        ui.label(bold(format!("Enter the PIN shown on {name}"), 22.0));
        match self.pin_field(ui, palette) {
            Some(Some(pin)) => self.engine.enter_pin(pin),
            Some(None) => self.engine.dismiss_pairing(),
            None => {}
        }
    }

    /// Six digits and two buttons. Returns the digits when they are complete
    /// and confirmed, and Some(None) if the user cancels.
    pub fn pin_field(&mut self, ui: &mut Ui, palette: &Palette) -> Option<Option<String>> {
        let field = TextEdit::singleline(&mut self.pin)
            .font(bold_font(38.0))
            .align(Align2::CENTER_CENTER)
            .margin(Margin::symmetric(10, 10))
            .desired_width(f32::INFINITY);
        let response = ui.add(field);
        response.request_focus();
        self.pin.retain(|c| c.is_ascii_digit());
        self.pin.truncate(6);
        let ready = self.pin.len() == 6;
        let mut result = None;
        button_row(ui, |ui| {
            let clicked = ui.add_enabled(ready, widgets::primary("Connect", palette)).clicked();
            if ready && (clicked || ui.input(|input| input.key_pressed(egui::Key::Enter))) {
                result = Some(Some(std::mem::take(&mut self.pin)));
            }
            if ui.button("Cancel").clicked() {
                result = Some(None);
            }
        });
        result
    }

    fn close_button(&self, ui: &mut Ui, label: &str) {
        button_row(ui, |ui| {
            if ui.button(label).clicked() {
                self.engine.dismiss_pairing();
            }
        });
    }
}

/// Buttons on the right, without claiming all the height that is left.
pub fn button_row(ui: &mut Ui, buttons: impl FnOnce(&mut Ui)) {
    let size = vec2(ui.available_width(), 34.0);
    ui.allocate_ui_with_layout(size, Layout::right_to_left(Align::Center), buttons);
}

/// Adds what to do about it to the most common failures.
pub fn explain(reason: &str) -> String {
    if reason.starts_with("the PIN is not correct") {
        "The PIN did not match. Connect again to get a new one.".into()
    } else if reason.starts_with("the code is not correct") {
        "The code did not match. Connect again to get a new one.".into()
    } else if reason.starts_with("cannot be found on the internet") {
        "That computer did not answer. Check that it is on, that Parapar is open there and that Internet access is \
         turned on under Team."
            .into()
    } else if reason.starts_with("cannot reach") {
        "That computer did not answer. Check that Parapar is open there and that Windows Firewall allows it on \
         private networks."
            .into()
    } else {
        format!("Reason: {reason}.")
    }
}

