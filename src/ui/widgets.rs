//! Controls shared by all pages.
use super::shapes::{self, Art, Gradient};
use super::theme::{bold, bold_font, icon_font, light_font, Palette};
use eframe::egui::{
    self, vec2, Align, Align2, style::HandleShape, Button, Color32, CornerRadius, CursorIcon, DragValue, FontId, Frame, Layout, Margin, Rect, Response, RichText,
    Sense, Shape, Slider, Stroke, StrokeKind, Ui, Vec2,
};
use parapar::clipboard::Progress;
use std::ops::RangeInclusive;

pub const CARD_RADIUS: f32 = 26.0;

/// A rounded button on the background. The selected one is filled.
pub fn pill(ui: &mut Ui, label: &str, selected: bool, palette: &Palette) -> Response {
    let font = if selected { bold_font(14.5) } else { FontId::proportional(14.5) };
    let galley = ui.painter().layout_no_wrap(label.to_owned(), font, Color32::PLACEHOLDER);
    let (area, response) = ui.allocate_exact_size(vec2(galley.size().x + 30.0, 36.0), Sense::click());
    let shown = ui.ctx().animate_bool_responsive(response.id, selected);
    let glass = if response.hovered() { palette.edge } else { palette.glass };
    ui.painter().rect(
        area,
        18.0,
        glass.lerp_to_gamma(palette.ink, shown),
        Stroke::new(1.0, palette.edge.lerp_to_gamma(palette.ink, shown)),
        StrokeKind::Inside,
    );
    focus_ring(ui, &response, area, palette);
    let color = palette.text.lerp_to_gamma(palette.on_ink, shown);
    ui.painter().galley(area.center() - galley.size() / 2.0, galley, color);
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, selected, label));
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// A round button with an icon. `label` explains it on hover.
pub fn round_button(ui: &mut Ui, icon: &str, label: &str, selected: bool, palette: &Palette) -> Response {
    let (area, response) = ui.allocate_exact_size(Vec2::splat(36.0), Sense::click());
    let (fill, line, color) = if selected {
        (palette.ink, palette.ink, palette.on_ink)
    } else if response.hovered() {
        (palette.edge, palette.edge, palette.text)
    } else {
        (palette.glass, palette.edge, palette.text)
    };
    ui.painter().rect(area, 18.0, fill, Stroke::new(1.0, line), StrokeKind::Inside);
    ui.painter().text(area.center(), Align2::CENTER_CENTER, icon, icon_font(18.0), color);
    focus_ring(ui, &response, area, palette);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    response.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(label)
}

fn focus_ring(ui: &Ui, response: &Response, area: Rect, palette: &Palette) {
    if response.has_focus() {
        ui.painter().rect_stroke(area.expand(2.5), 20.0, Stroke::new(1.5, palette.text), StrokeKind::Outside);
    }
}

pub fn toggle(ui: &mut Ui, on: &mut bool, label: &str, palette: &Palette) -> Response {
    let (area, mut response) = ui.allocate_exact_size(vec2(44.0, 26.0), Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    let position = ui.ctx().animate_bool_responsive(response.id, *on);
    let off = palette.muted.gamma_multiply(0.45);
    ui.painter().rect_filled(area, 13.0, off.lerp_to_gamma(palette.ink, position));
    let x = egui::lerp(area.left() + 13.0..=area.right() - 13.0, position);
    let knob = Color32::WHITE.lerp_to_gamma(palette.on_ink, position);
    ui.painter().circle_filled(egui::pos2(x, area.center().y), 9.5, knob);
    focus_ring(ui, &response, area, palette);
    let state = *on;
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Switch, true, state, label));
    response.on_hover_cursor(CursorIcon::PointingHand)
}

pub fn primary(label: &str, palette: &Palette) -> Button<'static> {
    Button::new(bold(label, 14.5).color(palette.on_ink)).fill(palette.ink).stroke(Stroke::NONE)
}

pub fn title(ui: &mut Ui, text: &str, subtitle: &str, palette: &Palette) {
    ui.spacing_mut().item_spacing.y = 0.0;
    ui.label(RichText::new(text).font(light_font(40.0)));
    ui.label(RichText::new(subtitle).color(palette.muted));
    ui.add_space(16.0);
    ui.spacing_mut().item_spacing.y = 8.0;
}

/// Draws a squircle behind content whose height is not known yet.
pub fn area<R>(
    ui: &mut Ui,
    fill: Color32,
    line: Stroke,
    margin: Margin,
    content: impl FnOnce(&mut Ui) -> R,
) -> egui::InnerResponse<R> {
    let behind = ui.painter().add(Shape::Noop);
    let result = Frame::new().inner_margin(margin).show(ui, |ui| {
        ui.set_width(ui.available_width());
        content(ui)
    });
    ui.painter().set(behind, shapes::squircle(result.response.rect, CARD_RADIUS, fill, line));
    result
}

pub fn card<R>(ui: &mut Ui, palette: &Palette, content: impl FnOnce(&mut Ui) -> R) -> R {
    let result = area(ui, palette.surface, Stroke::NONE, Margin::symmetric(22, 10), content).inner;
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
            ui.label(label);
            if !detail.is_empty() {
                ui.label(RichText::new(detail).size(13.5).color(palette.muted));
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), control);
    });
    ui.add_space(6.0);
}

/// Scrolls vertically, with the bar beside the content instead of on it.
pub fn scroll(ui: &mut Ui, id: &str, content: impl FnOnce(&mut Ui)) {
    const BAR: f32 = 14.0;
    let area = ui.available_rect_before_wrap();
    let wider = area.with_max_x(area.right() + BAR);
    ui.scope_builder(egui::UiBuilder::new().max_rect(wider), |ui| {
        egui::ScrollArea::vertical().id_salt(id).auto_shrink([false, false]).show(ui, |ui| {
            ui.set_width(area.width());
            content(ui);
        });
    });
}

pub fn divider(ui: &mut Ui, palette: &Palette) {
    let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(area, 0.0, palette.line);
}

pub fn toggle_row(ui: &mut Ui, label: &str, detail: &str, on: &mut bool, palette: &Palette) {
    row(ui, label, detail, palette, |ui| {
        toggle(ui, on, label, palette);
    });
}

/// A slider with its value beside it, for a right-to-left row.
pub fn slider<N: egui::emath::Numeric>(
    ui: &mut Ui,
    value: &mut N,
    range: RangeInclusive<N>,
    step: f64,
    unit: &str,
    palette: &Palette,
) {
    let slider = Slider::new(value, range.clone())
        .show_value(false)
        .step_by(step)
        // Wide ranges need finer control at the lower end.
        .logarithmic(range.start().to_f64() > 1.0)
        .handle_shape(HandleShape::Circle);
    ui.scope(|ui| {
        let visuals = ui.visuals_mut();
        visuals.selection.bg_fill = palette.ink;
        for widget in [&mut visuals.widgets.inactive, &mut visuals.widgets.hovered, &mut visuals.widgets.active] {
            widget.corner_radius = CornerRadius::same(3);
            widget.fg_stroke = Stroke::new(3.0, palette.ink);
        }
        ui.add(slider);
    });
    ui.add(DragValue::new(value).range(range).speed(step).suffix(unit));
}

/// A gradient card that sums up a page in a sentence.
pub fn hero(ui: &Ui, area: Rect, label: &str, text: &str, colors: &Gradient, art: Art, palette: &Palette) {
    let painter = ui.painter();
    shapes::gradient(painter, area, 36.0, colors, palette);
    let inner = area.shrink(26.0);
    painter.text(inner.left_top(), Align2::LEFT_TOP, label, bold_font(15.0), Color32::from_rgb(0x2A, 0x1C, 0x18));
    let galley = painter.layout(text.to_owned(), FontId::proportional(25.0), Color32::WHITE, inner.width());
    let top = inner.bottom() - galley.size().y;
    let room = Rect::from_min_max(egui::pos2(inner.left(), inner.top() + 26.0), egui::pos2(inner.right(), top - 14.0));
    if room.height() > 50.0 {
        shapes::art(painter, room.shrink2(vec2(12.0, 6.0)), art);
    }
    painter.galley(egui::pos2(inner.left(), top), galley, Color32::WHITE);
}

pub fn banner(ui: &mut Ui, text: &str, color: Color32, palette: &Palette) {
    Frame::new().fill(palette.surface).corner_radius(20).inner_margin(Margin::symmetric(18, 9)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            dot(ui, color);
            ui.label(text);
        });
    });
    ui.add_space(6.0);
}

pub fn dot(ui: &mut Ui, color: Color32) {
    let (area, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
    ui.painter().circle_filled(area.center(), 4.5, color);
}

pub fn transfer(ui: &mut Ui, sending: bool, name: &str, progress: Progress, palette: &Palette) {
    let megabytes = |bytes: u64| bytes as f64 / (1024.0 * 1024.0);
    let direction = if sending { "Sending to" } else { "Receiving from" };
    Frame::new().fill(palette.surface).corner_radius(20).inner_margin(Margin::symmetric(18, 10)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(format!("{direction} {name}"));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let text = format!("{:.0} of {:.0} MB", megabytes(progress.done), megabytes(progress.total));
                ui.label(RichText::new(text).color(palette.muted));
            });
        });
        let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), 6.0), Sense::hover());
        ui.painter().rect_filled(area, 3.0, palette.field);
        let share = (progress.done as f32 / progress.total.max(1) as f32).clamp(0.0, 1.0);
        let done = Rect::from_min_size(area.min, vec2(area.width() * share, area.height()));
        ui.painter().rect_filled(done, 3.0, palette.good);
    });
    ui.add_space(6.0);
}
