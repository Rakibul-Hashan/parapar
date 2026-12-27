//! Everything on the local network, and what can be done with it.
use super::shapes;
use super::theme::{bold, icon, icon_font, Palette};
use super::{widgets, App};
use eframe::egui::{
    self, vec2, Align, Align2, Color32, FontId, Label, Layout, Margin, Rect, RichText, Sense, Stroke, Ui, UiBuilder,
};
use parapar::engine::{Device, DeviceStatus, Snapshot};
use parapar::scan::DeviceKind;

/// Height of the section with one row of cards.
pub const FIRST_ROW: f32 = 238.0;
const CARD_HEIGHT: f32 = 122.0;
const CARD_WIDTH: f32 = 226.0;
const GAP: f32 = 10.0;

pub fn symbol(kind: DeviceKind) -> &'static str {
    match kind {
        DeviceKind::WindowsLaptop | DeviceKind::MacBook => icon::LAPTOP,
        DeviceKind::WindowsPc | DeviceKind::Mac => icon::DESKTOP,
        DeviceKind::Linux => icon::LINUX,
        DeviceKind::Phone => icon::PHONE,
        DeviceKind::Tablet => icon::TABLET,
        DeviceKind::Tv => icon::TV,
        DeviceKind::Printer => icon::PRINTER,
        DeviceKind::Router => icon::WIFI,
        DeviceKind::Apple => icon::APPLE,
        DeviceKind::Other => icon::QUESTION,
    }
}

impl App {
    pub fn devices_view(&mut self, ui: &mut Ui, snapshot: &Snapshot, palette: &Palette) {
        let line = Stroke::new(1.0, palette.edge);
        widgets::area(ui, palette.panel, line, Margin { left: 18, right: 18, top: 14, bottom: 18 }, |ui| {
            self.devices_header(ui, snapshot, palette);
            ui.add_space(4.0);
            if snapshot.devices.is_empty() {
                let text = if snapshot.scanning {
                    "Looking for devices…"
                } else if self.settings.find_devices {
                    "No other device answered. Check that this computer is on the same network."
                } else {
                    "Computers with Parapar open appear here."
                };
                ui.allocate_ui_with_layout(
                    vec2(ui.available_width(), CARD_HEIGHT),
                    Layout::centered_and_justified(egui::Direction::TopDown),
                    |ui| ui.label(RichText::new(text).color(palette.muted)),
                );
                return;
            }
            let columns = ((ui.available_width() + GAP) / (CARD_WIDTH + GAP)).floor().max(1.0);
            let width = (ui.available_width() - GAP * (columns - 1.0)) / columns;
            ui.spacing_mut().item_spacing = vec2(GAP, GAP);
            for devices in snapshot.devices.chunks(columns as usize) {
                ui.horizontal(|ui| {
                    for device in devices {
                        self.device_card(ui, device, width, palette);
                    }
                });
            }
        });
    }

    fn devices_header(&mut self, ui: &mut Ui, snapshot: &Snapshot, palette: &Palette) {
        ui.horizontal(|ui| {
            ui.label(bold("On this network", 17.0));
            let (badge, _) = ui.allocate_exact_size(vec2(26.0, 22.0), Sense::hover());
            ui.painter().rect_filled(badge, 11.0, palette.ink);
            let count = snapshot.devices.len().to_string();
            ui.painter().text(badge.center(), Align2::CENTER_CENTER, count, FontId::proportional(13.0), palette.on_ink);
            if snapshot.scanning {
                ui.add(egui::Spinner::new().size(15.0).color(palette.muted));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                self.address_field(ui, palette);
                ui.add_space(6.0);
                widgets::toggle(ui, &mut self.settings.find_devices, "Find all devices", palette);
                ui.label("Find all devices").on_hover_text(
                    "Asks every address on this network what is there. Only while this page is open.",
                );
                if self.settings.find_devices
                    && widgets::round_button(ui, icon::REFRESH, "Search again", false, palette).clicked()
                {
                    self.engine.search_again();
                }
            });
        });
    }

    fn address_field(&mut self, ui: &mut Ui, palette: &Palette) {
        let ready = !self.address.trim().is_empty();
        let label = "Connect to this address";
        let clicked = widgets::round_button(ui, icon::ARROW, label, ready, palette).clicked();
        let field = egui::TextEdit::singleline(&mut self.address)
            .hint_text("Or type an IP address")
            .background_color(palette.glass)
            .margin(Margin::symmetric(16, 8))
            .desired_width(188.0);
        let entered = ui.add(field).lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
        if ready && (clicked || entered) {
            self.pin.clear();
            self.engine.pair_with(self.address.trim().to_owned());
        }
    }

    fn device_card(&mut self, ui: &mut Ui, device: &Device, width: f32, palette: &Palette) {
        let (area, _) = ui.allocate_exact_size(vec2(width, CARD_HEIGHT), Sense::hover());
        ui.painter().add(shapes::squircle(area, 22.0, palette.surface, Stroke::NONE));
        let inner = area.shrink(14.0);
        let tile = Rect::from_min_size(inner.min, vec2(40.0, 40.0));
        let is_computer = !matches!(device.status, DeviceStatus::Other);
        let color = if is_computer {
            let colors = match device.kind {
                DeviceKind::MacBook | DeviceKind::Mac => &shapes::PINK,
                DeviceKind::Linux => &shapes::TEAL,
                _ => &shapes::VIOLET,
            };
            shapes::gradient(ui.painter(), tile, 11.0, colors, palette);
            Color32::WHITE
        } else {
            ui.painter().add(shapes::squircle(tile, 11.0, palette.field, Stroke::NONE));
            palette.text
        };
        ui.painter().text(tile.center(), Align2::CENTER_CENTER, symbol(device.kind), icon_font(21.0), color);

        let corner = Rect::from_min_max(egui::pos2(tile.right(), inner.top()), egui::pos2(inner.right(), tile.bottom()));
        // Child areas, so that they do not take space in the row of cards.
        let builder = UiBuilder::new().max_rect(corner).layout(Layout::right_to_left(Align::Center));
        let ui_corner = &mut ui.new_child(builder.id_salt(device.address));
        match device.status {
            DeviceStatus::Connected => {
                note(ui_corner, "Connected", palette);
                widgets::dot(ui_corner, palette.good);
            }
            DeviceStatus::Ready(address) => {
                if ui_corner.add(widgets::primary("Connect", palette)).clicked() {
                    self.pin.clear();
                    self.engine.pair_with(address.to_string());
                }
            }
            DeviceStatus::NeedsParapar => note(ui_corner, "Open Parapar there", palette),
            DeviceStatus::Unsupported => note(ui_corner, "Not supported yet", palette),
            DeviceStatus::Other => {}
        }

        let text = Rect::from_min_max(egui::pos2(inner.left(), tile.bottom() + 8.0), inner.max);
        let ui = &mut ui.new_child(UiBuilder::new().id_salt(("text", device.address)).max_rect(text).layout(Layout::top_down(Align::Min)));
        ui.spacing_mut().item_spacing.y = 1.0;
        let kind = device.kind.label();
        let name = device.name.as_deref().unwrap_or(kind);
        ui.add(Label::new(bold(name, 15.5)).truncate());
        let detail = match &device.name {
            Some(_) if device.kind != DeviceKind::Other => format!("{kind} · {}", device.address),
            _ => device.address.to_string(),
        };
        ui.add(Label::new(RichText::new(detail).size(13.0).color(palette.muted)).truncate());
    }
}

fn note(ui: &mut Ui, text: &str, palette: &Palette) {
    ui.label(RichText::new(text).size(13.0).color(palette.muted));
}
