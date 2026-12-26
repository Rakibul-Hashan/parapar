//! Small controls shared by all pages.
use super::theme::{bold, bold_family, Palette};
use eframe::egui::{
    self, Align, Align2, Color32, CursorIcon, FontId, Frame, Layout, Margin, Rect, Response, RichText, Sense, Stroke, Ui,
    Vec2,
};
use parapar::clipboard::Progress;

pub fn nav_item(ui: &mut Ui, label: &str, selected: bool, palette: &Palette) -> Response {
    let (area, response) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 38.0), Sense::click());
    let fill = if selected {
        palette.surface
    } else if response.hovered() {
        palette.desk
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(area, 10.0, fill);
    if response.has_focus() {
        ui.painter().rect_stroke(area, 10.0, Stroke::new(1.5, palette.brand), egui::StrokeKind::Inside);
    }
    let (font, color) = if selected {
        (FontId::new(14.0, bold_family()), palette.text)
    } else {
        (FontId::proportional(14.0), palette.muted)
    };
    ui.painter().text(area.left_center() + Vec2::new(14.0, 0.0), Align2::LEFT_CENTER, label, font, color);
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Tab, true, selected, label)
    });
    response.on_hover_cursor(CursorIcon::PointingHand)
}

pub fn toggle(ui: &mut Ui, on: &mut bool, palette: &Palette) -> Response {
    let (area, mut response) = ui.allocate_exact_size(Vec2::new(40.0, 22.0), Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    let position = ui.ctx().animate_bool_responsive(response.id, *on);
    let track = if *on { palette.brand } else { palette.muted.gamma_multiply(0.55) };
    ui.painter().rect_filled(area, 11.0, track);
    let x = egui::lerp(area.left() + 11.0..=area.right() - 11.0, position);
    ui.painter().circle_filled(egui::pos2(x, area.center().y), 8.0, Color32::WHITE);
    if response.has_focus() {
        ui.painter().rect_stroke(area.expand(2.0), 13.0, Stroke::new(1.5, palette.brand), egui::StrokeKind::Outside);
    }
    let state = *on;
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Switch, true, state, ""));
    response.on_hover_cursor(CursorIcon::PointingHand)
}

pub fn primary_button(ui: &mut Ui, label: &str, palette: &Palette) -> Response {
    ui.add(
        egui::Button::new(bold(label, 14.0).color(palette.on_brand)).fill(palette.brand).stroke(Stroke::NONE),
    )
    .on_hover_cursor(CursorIcon::PointingHand)
}

pub fn title(ui: &mut Ui, text: &str, subtitle: &str, palette: &Palette) {
    ui.label(bold(text, 22.0));
    ui.add_space(-4.0);
    ui.label(RichText::new(subtitle).color(palette.muted));
    ui.add_space(10.0);
}

pub fn card<R>(ui: &mut Ui, palette: &Palette, content: impl FnOnce(&mut Ui) -> R) -> R {
    let result = Frame::new()
        .fill(palette.surface)
        .corner_radius(14)
        .inner_margin(Margin::symmetric(18, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            content(ui)
        })
        .inner;
    ui.add_space(6.0);
    result
}

/// A setting: what it does on the left, its control on the right.
pub fn row(ui: &mut Ui, label: &str, detail: &str, palette: &Palette, control: impl FnOnce(&mut Ui)) {
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.set_width((ui.available_width() - 230.0).max(200.0));
            ui.spacing_mut().item_spacing.y = 2.0;
            if detail.is_empty() {
                // Lines the text up with the middle of the control.
                ui.add_space(6.0);
            }
            ui.label(RichText::new(label));
            if !detail.is_empty() {
                ui.label(RichText::new(detail).size(12.5).color(palette.muted));
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), control);
    });
    ui.add_space(6.0);
}

pub fn divider(ui: &mut Ui, palette: &Palette) {
    let (area, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(area, 0.0, palette.line.gamma_multiply(0.6));
}

pub fn toggle_row(ui: &mut Ui, label: &str, detail: &str, on: &mut bool, palette: &Palette) {
    row(ui, label, detail, palette, |ui| {
        toggle(ui, on, palette);
    });
}

pub fn banner(ui: &mut Ui, text: &str, color: Color32, palette: &Palette) {
    Frame::new().fill(palette.surface).corner_radius(10).inner_margin(Margin::symmetric(14, 9)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            let (area, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
            ui.painter().circle_filled(area.center(), 5.0, color);
            ui.label(text);
        });
    });
    ui.add_space(6.0);
}

pub fn transfer(ui: &mut Ui, sending: bool, name: &str, progress: Progress, palette: &Palette) {
    let megabytes = |bytes: u64| bytes as f64 / (1024.0 * 1024.0);
    let direction = if sending { "Sending to" } else { "Receiving from" };
    Frame::new().fill(palette.surface).corner_radius(10).inner_margin(Margin::symmetric(14, 10)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(format!("{direction} {name}"));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let text = format!("{:.0} of {:.0} MB", megabytes(progress.done), megabytes(progress.total));
                ui.label(RichText::new(text).color(palette.muted));
            });
        });
        let (area, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 6.0), Sense::hover());
        ui.painter().rect_filled(area, 3.0, palette.desk);
        let share = (progress.done as f32 / progress.total.max(1) as f32).clamp(0.0, 1.0);
        let done = Rect::from_min_size(area.min, Vec2::new(area.width() * share, area.height()));
        ui.painter().rect_filled(done, 3.0, palette.brand);
    });
    ui.add_space(6.0);
}
