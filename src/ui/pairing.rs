//! Dialogs for connecting a new computer.
use super::theme::{bold, Palette};
use super::App;
use eframe::egui::{self, Align, Button, Layout, Margin, RichText, Spinner, TextEdit, Ui};
use parapar::engine::{Pairing, Snapshot};

impl App {
    pub fn pairing_dialog(&mut self, context: &egui::Context, snapshot: &Snapshot, palette: &Palette) {
        if snapshot.pairing == Pairing::Idle {
            return;
        }
        let frame = egui::Frame::new().fill(palette.surface).corner_radius(18).inner_margin(Margin::same(28));
        let response = egui::Modal::new(egui::Id::unique("pairing")).frame(frame).show(context, |ui| {
            ui.set_width(360.0);
            ui.spacing_mut().item_spacing.y = 10.0;
            match &snapshot.pairing {
                Pairing::Idle => {}
                Pairing::ShowPin { name, pin } => {
                    ui.label(bold(format!("{name} wants to connect"), 19.0));
                    ui.label(RichText::new("Type this PIN on that computer:").color(palette.muted));
                    ui.vertical_centered(|ui| {
                        ui.add_space(6.0);
                        let (first, second) = pin.split_at(3);
                        ui.label(bold(format!("{first} {second}"), 46.0).color(palette.brand));
                        ui.add_space(6.0);
                    });
                    let warning = "The two computers will be able to control each other. Cancel if you did not start this.";
                    ui.label(RichText::new(warning).size(12.5).color(palette.muted));
                    self.close_button(ui, "Cancel");
                }
                Pairing::Connecting | Pairing::Checking => {
                    ui.horizontal(|ui| {
                        ui.add(Spinner::new().color(palette.brand));
                        ui.label("Connecting…");
                    });
                    self.close_button(ui, "Cancel");
                }
                Pairing::EnterPin { name } => self.enter_pin(ui, name, palette),
                Pairing::Failed(reason) => {
                    ui.label(bold("Could not connect", 19.0));
                    ui.label(RichText::new(explain(reason)).color(palette.muted));
                    self.close_button(ui, "Close");
                }
                Pairing::Done(_) => {
                    ui.label(bold("Connected", 19.0));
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
        ui.label(bold(format!("Enter the PIN shown on {name}"), 19.0));
        let field = TextEdit::singleline(&mut self.pin)
            .font(egui::FontId::new(34.0, super::theme::bold_family()))
            .align(egui::Align2::CENTER_CENTER)
            .margin(Margin::symmetric(10, 10))
            .desired_width(f32::INFINITY);
        let response = ui.add(field);
        response.request_focus();
        self.pin.retain(|c| c.is_ascii_digit());
        self.pin.truncate(6);
        let ready = self.pin.len() == 6;
        button_row(ui, |ui| {
            let connect = Button::new(bold("Connect", 14.0).color(palette.on_brand)).fill(palette.brand);
            let clicked = ui.add_enabled(ready, connect).clicked();
            if ready && (clicked || ui.input(|input| input.key_pressed(egui::Key::Enter))) {
                self.engine.enter_pin(std::mem::take(&mut self.pin));
            }
            if ui.button("Cancel").clicked() {
                self.engine.dismiss_pairing();
            }
        });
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
fn button_row(ui: &mut Ui, buttons: impl FnOnce(&mut Ui)) {
    let size = egui::vec2(ui.available_width(), 34.0);
    ui.allocate_ui_with_layout(size, Layout::right_to_left(Align::Center), buttons);
}

/// Adds what to do about it to the most common failures.
fn explain(reason: &str) -> String {
    if reason.starts_with("the PIN is not correct") {
        "The PIN did not match. Connect again to get a new one.".into()
    } else if reason.starts_with("cannot reach") {
        "That computer did not answer. Check that Parapar is open there and that Windows Firewall allows it on \
         private networks."
            .into()
    } else {
        format!("Reason: {reason}.")
    }
}

