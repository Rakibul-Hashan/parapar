//! Phones that show their screen here, or control this computer.
use super::shapes;
use super::theme::{bold, icon, icon_font, Palette};
use super::{widgets, App};
use eframe::egui::{self, vec2, Align2, Color32, RichText, Sense, Ui};
use parapar::engine::{PhoneUse, Snapshot};
use parapar::layout::NodeId;

const STEPS: [(&str, &str); 4] = [
    ("1.  Install the app on the phone", "Open the download page on an Android phone (version 10 or newer) and choose Parapar-Android.apk. To control the phone from here, choose Parapar-Android-Control.apk."),
    ("2.  Use the same Wi-Fi", "The app lists every PC on the network that has Parapar open."),
    ("3.  Tap this PC and type the PIN", "The PIN appears here. This is needed only once."),
    ("4.  Choose what to do", "“Show on PC” opens a window here. “Control PC” shows this desktop on the phone."),
];

impl App {
    pub fn phones_page(&mut self, ui: &mut Ui, snapshot: &Snapshot, palette: &Palette) {
        if !snapshot.known_phones.is_empty() {
            widgets::card(ui, palette, |ui| {
                for (index, (id, name, is_opening)) in snapshot.known_phones.iter().enumerate() {
                    if index > 0 {
                        widgets::divider(ui, palette);
                    }
                    self.known_phone_row(ui, *id, name, *is_opening, palette);
                }
            });
        }
        if !snapshot.phones.is_empty() {
            widgets::card(ui, palette, |ui| {
                for (index, (number, name, purpose)) in snapshot.phones.iter().enumerate() {
                    if index > 0 {
                        widgets::divider(ui, palette);
                    }
                    self.phone_row(ui, *number, name, *purpose, palette);
                }
            });
        }
        widgets::card(ui, palette, |ui| {
            for (index, (label, detail)) in STEPS.iter().enumerate() {
                if index > 0 {
                    widgets::divider(ui, palette);
                }
                widgets::row(ui, label, detail, palette, |ui| {
                    if index == 0 {
                        self.page_button(ui);
                    }
                });
            }
        });
        widgets::card(ui, palette, |ui| {
            let detail = "Phones that joined with the PIN can show their screen here and control this PC.";
            widgets::toggle_row(ui, "Let phones connect", detail, &mut self.settings.accept_phones, palette);
            widgets::divider(ui, palette);
            let detail = "Seeing the phone needs no special permission. To click and type on it, install \
                          Parapar-Android-Control.apk and turn on “Parapar control” in the app.";
            widgets::row(ui, "Control the phone from here", detail, palette, |_| ());
            widgets::divider(ui, palette);
            let detail = "In that app, tap “Let my PCs open this phone” once. The phone then appears at the top of this \
                          page. Open switches its screen on, you unlock it with its PIN from here, and agree when \
                          Android asks about the screen. After a restart, unlock it once by hand. Needs Android 11.";
            widgets::row(ui, "Open it without fetching it", detail, palette, |_| ());
            widgets::divider(ui, palette);
            let detail = "Click is a tap, and the wheel scrolls. The right button is Back, the middle one is Home. \
                          Type on the keyboard, and paste with Ctrl+V.";
            widgets::row(ui, "In the window of a phone", detail, palette, |_| ());
        });
    }

    fn known_phone_row(&self, ui: &mut Ui, id: NodeId, name: &str, is_opening: bool, palette: &Palette) {
        let detail = if is_opening { "Waking it up…" } else { "Can be opened from here" };
        phone_line(ui, name, detail, palette, |ui| {
            if ui.add_enabled(!is_opening, widgets::primary("Open", palette)).clicked() {
                self.engine.open_phone(id);
            }
            if !is_opening && ui.button("Remove").clicked() {
                self.engine.forget_phone(id);
            }
        });
    }

    fn phone_row(&self, ui: &mut Ui, number: u64, name: &str, purpose: PhoneUse, palette: &Palette) {
        let detail = match purpose {
            PhoneUse::Shown => "Its screen is in a window here",
            PhoneUse::Controls => "Shows and controls this computer",
        };
        phone_line(ui, name, detail, palette, |ui| {
            if ui.add(widgets::primary("Stop", palette)).clicked() {
                self.engine.disconnect_phone(number);
            }
        });
    }
}

fn phone_line(ui: &mut Ui, name: &str, detail: &str, palette: &Palette, buttons: impl FnOnce(&mut Ui)) {
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        let (tile, _) = ui.allocate_exact_size(vec2(44.0, 44.0), Sense::hover());
        shapes::gradient(ui.painter(), tile, 12.0, &shapes::TEAL, palette);
        ui.painter().text(tile.center(), Align2::CENTER_CENTER, icon::PHONE, icon_font(23.0), Color32::WHITE);
        ui.add_space(6.0);
        ui.vertical(|ui| {
            ui.set_width((ui.available_width() - 190.0).max(140.0));
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.add_space(2.0);
            ui.add(egui::Label::new(bold(name, 16.0)).truncate());
            ui.label(RichText::new(detail).size(13.5).color(palette.muted));
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), buttons);
    });
    ui.add_space(8.0);
}
