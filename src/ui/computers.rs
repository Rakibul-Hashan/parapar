//! The main page: every computer's screens, arranged by dragging.
use super::shapes::{self, Art, Gradient};
use super::theme::{bold, bold_font, icon, icon_font, Palette};
use super::{devices, widgets, App};
use eframe::egui::{
    pos2, vec2, Align, Align2, Color32, CursorIcon, FontId, Frame, Layout, Margin, Painter, Pos2, Rect, RichText,
    Sense, Stroke, Ui, UiBuilder, Vec2,
};
use parapar::engine::{Computer, Snapshot};
use parapar::geometry::{Point, Rect as Pixels};
use parapar::layout::{self, NodeId};
use std::time::Duration;

/// Space for the row under the screens.
const FOOTER: f32 = 58.0;

#[derive(Default)]
pub struct Canvas {
    selected: Option<NodeId>,
    drag: Option<Drag>,
}

/// The view stays fixed during a drag, so the picture does not shift underneath it.
struct Drag {
    id: NodeId,
    view: View,
    moved: Vec2,
}

#[derive(Clone, Copy)]
struct View {
    scale: f32,
    /// Where (0, 0) of the shared plane appears.
    origin: Pos2,
}

impl View {
    fn fit(area: Rect, content: Pixels) -> Self {
        let room = area.shrink2(vec2(48.0, 26.0));
        let (width, height) = (content.width() as f32, content.height() as f32);
        // The cap keeps a single monitor from filling the whole page.
        let scale = (room.width() / width).min(room.height() / height).min(0.19);
        let middle = vec2(
            (content.left + content.right) as f32 / 2.0,
            (content.top + content.bottom) as f32 / 2.0,
        );
        Self { scale, origin: area.center() - middle * scale }
    }

    fn rect(&self, r: Pixels) -> Rect {
        let at = |x: i32, y: i32| self.origin + vec2(x as f32, y as f32) * self.scale;
        Rect::from_min_max(at(r.left, r.top), at(r.right, r.bottom)).shrink(3.0)
    }
}

impl App {
    pub fn computers_page(&mut self, ui: &mut Ui, snapshot: &Snapshot, palette: &Palette) {
        if self.window.is_shown() {
            self.engine.watch_devices();
        }
        let visible = ui.available_height();
        widgets::scroll(ui, "computers", |ui| {
            let subtitle = "Drag the screens to match your desk. The pointer crosses where they touch.";
            widgets::title(ui, "Computers", subtitle, palette);
            // Leaves room for the first row of devices.
            let height = (visible - 88.0 - devices::FIRST_ROW).clamp(250.0, 460.0);
            self.canvas_view(ui, snapshot, height, palette);
            ui.add_space(6.0);
            self.devices_view(ui, snapshot, palette);
            ui.add_space(20.0);
        });
    }

    fn canvas_view(&mut self, ui: &mut Ui, snapshot: &Snapshot, height: f32, palette: &Palette) {
        let (area, background) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
        let line = Stroke::new(1.0, palette.edge);
        ui.painter().add(shapes::squircle(area, 34.0, palette.panel, line));
        if background.clicked() {
            self.canvas.selected = None;
        }
        // A layout to try positions on, without touching the real one.
        let mut plan = layout::Layout::default();
        plan.computers = snapshot.computers.iter().map(|c| c.placement.clone()).collect();
        let Some(bounds) = plan.bounds() else {
            ui.painter().text(
                area.center(),
                Align2::CENTER_CENTER,
                "No screen is available",
                FontId::proportional(15.0),
                palette.muted,
            );
            return;
        };
        let (screens_area, footer) = area.split_top_bottom_at_y(area.bottom() - FOOTER);
        let fitted = View::fit(screens_area, bounds);
        let view = self.canvas.drag.as_ref().map_or(fitted, |drag| drag.view);
        let painter = ui.painter().with_clip_rect(area.intersect(ui.clip_rect()));

        let mut others = 0;
        for computer in &snapshot.computers {
            let id = computer.placement.id;
            let look = if computer.is_me {
                &OWN
            } else {
                others += 1;
                &OTHERS[(others - 1) % OTHERS.len()]
            };
            let screens: Vec<Rect> = computer.placement.monitors().map(|m| view.rect(m)).collect();
            let mut moved = Vec2::ZERO;
            for (i, screen) in screens.iter().enumerate() {
                let response = ui.interact(*screen, ui.scope_id().with((id, i)), Sense::click_and_drag());
                if response.clicked() || response.drag_started() {
                    self.canvas.selected = Some(id);
                }
                if response.double_clicked() && computer.online {
                    self.engine.switch_to(id);
                }
                if response.drag_started() && snapshot.computers.len() > 1 {
                    self.canvas.drag = Some(Drag { id, view, moved: Vec2::ZERO });
                }
                if let Some(drag) = self.canvas.drag.as_mut().filter(|drag| drag.id == id) {
                    drag.moved += response.drag_delta();
                    moved = drag.moved;
                }
                if response.drag_stopped() {
                    if let Some(drag) = self.canvas.drag.take() {
                        self.engine.move_computer(id, wanted(computer, &drag));
                    }
                }
                response.on_hover_cursor(CursorIcon::Grab);
            }
            if let Some(drag) = self.canvas.drag.as_ref().filter(|drag| drag.id == id) {
                // Show where it would land.
                if let Some(offset) = plan.snap(id, wanted(computer, drag)) {
                    for monitor in &computer.placement.screen.monitors {
                        let target = view.rect(monitor.offset(offset));
                        let line = Stroke::new(1.5, palette.text.gamma_multiply(0.6));
                        painter.add(shapes::squircle(target, radius(target), palette.glass, line));
                    }
                }
            }
            let selected = self.canvas.selected == Some(id) && snapshot.computers.len() > 1;
            for (i, screen) in screens.iter().enumerate() {
                paint_screen(&painter, screen.translate(moved), computer, i, look, selected, palette);
            }
        }
        if self.canvas.drag.is_none() {
            paint_crossings(&painter, &view, snapshot, palette);
        }
        let footer = footer.shrink2(vec2(16.0, 0.0)).with_max_y(footer.bottom() - 14.0);
        self.selected_computer(&mut ui.new_child(UiBuilder::new().id_salt("footer").max_rect(footer)), snapshot, palette);
    }

    fn selected_computer(&mut self, ui: &mut Ui, snapshot: &Snapshot, palette: &Palette) {
        let selected = self
            .canvas
            .selected
            .and_then(|id| snapshot.computers.iter().find(|c| c.placement.id == id))
            .or_else(|| snapshot.computers.iter().find(|c| !c.is_me && c.online))
            .or_else(|| snapshot.computers.iter().find(|c| c.is_me));
        let Some(computer) = selected else { return };
        let margin = Margin { left: 18, right: 5, top: 5, bottom: 5 };
        Frame::new().fill(palette.surface).corner_radius(22).inner_margin(margin).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.set_height(34.0);
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                widgets::dot(ui, if computer.online { palette.good } else { palette.muted });
                ui.label(bold(&computer.placement.name, 15.0));
                ui.label(RichText::new(status(computer)).color(palette.muted));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if !computer.online {
                        if ui.button("Remove").clicked() {
                            self.engine.forget(computer.placement.id);
                        }
                    } else if computer.projection.is_some() {
                        if ui.add(widgets::primary("Stop", palette)).clicked() {
                            self.engine.stop_projection(computer.placement.id);
                        }
                    } else if !computer.is_me && ui.add(widgets::primary("Control now", palette)).clicked() {
                        self.engine.switch_to(computer.placement.id);
                    }
                });
            });
        });
    }
}

type Look = (Gradient, Art);

static OWN: Look = (shapes::AMBER, Art::Rings);
static OTHERS: [Look; 4] = [
    (shapes::VIOLET, Art::Chain),
    (shapes::PINK, Art::Fans),
    (shapes::TEAL, Art::Sunrise),
    (shapes::CORAL, Art::Rings),
];

fn wanted(computer: &Computer, drag: &Drag) -> Point {
    let moved = drag.moved / drag.view.scale;
    let offset = computer.placement.offset;
    Point { x: offset.x + moved.x.round() as i32, y: offset.y + moved.y.round() as i32 }
}

fn status(computer: &Computer) -> String {
    if computer.is_me {
        return "This computer".into();
    }
    if !computer.online {
        return "Offline".into();
    }
    let mut parts = vec!["Connected".to_owned()];
    parts.extend(computer.address.clone());
    let milliseconds = |time: Duration| format!("{:.1} ms", time.as_secs_f64() * 1000.0);
    parts.extend(computer.latency.map(milliseconds));
    parts.extend(computer.slowest.map(|time| format!("slowest {}", milliseconds(time))));
    parts.join(" · ")
}

fn radius(screen: Rect) -> f32 {
    (screen.height() * 0.17).min(26.0)
}

fn paint_screen(
    painter: &Painter,
    area: Rect,
    computer: &Computer,
    number: usize,
    (colors, art): &Look,
    selected: bool,
    palette: &Palette,
) {
    let is_first = number == 0;
    let radius = radius(area);
    if selected {
        let line = Stroke::new(2.0, palette.text);
        painter.add(shapes::squircle(area.expand(2.0), radius + 2.0, Color32::TRANSPARENT, line));
    }
    let area = area.shrink(if selected { 1.0 } else { 0.0 });
    let text = if computer.online { Color32::WHITE } else { palette.muted };
    if computer.online {
        shapes::gradient(painter, area, radius, colors, palette);
    } else {
        painter.add(shapes::squircle(area, radius, palette.glass, Stroke::new(1.0, palette.edge)));
    }

    let painter = painter.with_clip_rect(area.intersect(painter.clip_rect()));
    let inner = area.shrink((area.height() * 0.11).clamp(8.0, 18.0));
    let title = if is_first { computer.placement.name.clone() } else { format!("Screen {}", number + 1) };
    let size = (area.width() / 11.0).clamp(12.0, 21.0);
    // Long names shrink to fit instead of being cut off.
    let mut name = painter.layout_no_wrap(title.clone(), bold_font(size), text);
    if name.size().x > inner.width() {
        let smaller = (size * inner.width() / name.size().x).max(9.0);
        name = painter.layout_no_wrap(title, bold_font(smaller), text);
    }
    let pixels = &computer.placement.screen.monitors[number];
    let detail = if computer.is_me && is_first {
        "This computer".to_owned()
    } else if !computer.online {
        "Offline".to_owned()
    } else if computer.projection.is_some() {
        "Used as a monitor".to_owned()
    } else {
        format!("{} × {}", pixels.width(), pixels.height())
    };
    let detail = painter.layout_no_wrap(detail, FontId::proportional((size - 4.0).clamp(10.5, 14.5)), text);
    let detail_top = inner.bottom() - detail.size().y;
    let name_top = detail_top - name.size().y;
    painter.galley(pos2(inner.left(), detail_top), detail, text);
    painter.galley(pos2(inner.left(), name_top), name, text);

    let room = Rect::from_min_max(pos2(inner.left(), inner.top() + 4.0), pos2(inner.right(), name_top - 8.0));
    if computer.online && room.height() > 44.0 {
        shapes::art(&painter, room.shrink2(vec2(34.0, 0.0)), *art);
    }
    if !is_first {
        return;
    }
    let icon_size = (size * 1.2).min(22.0);
    if inner.height() > 60.0 {
        let symbol = devices::symbol(computer.kind);
        painter.text(inner.left_top(), Align2::LEFT_TOP, symbol, icon_font(icon_size), text);
    }
    if computer.controlled {
        let center = inner.right_top() + vec2(-icon_size * 0.6, icon_size * 0.6);
        painter.circle_filled(center, icon_size * 0.78, Color32::WHITE);
        let black = Color32::from_rgb(0x14, 0x15, 0x18);
        painter.text(center, Align2::CENTER_CENTER, icon::POINTER, icon_font(icon_size * 0.9), black);
    }
}

/// Handles between touching screens, where the pointer can cross.
fn paint_crossings(painter: &Painter, view: &View, snapshot: &Snapshot, palette: &Palette) {
    let screens: Vec<(NodeId, Pixels)> = snapshot
        .computers
        .iter()
        .filter(|computer| computer.online)
        .flat_map(|computer| computer.placement.monitors().map(|monitor| (computer.placement.id, monitor)))
        .collect();
    for (id, a) in &screens {
        for (_, b) in screens.iter().filter(|(other, _)| other != id) {
            let (top, bottom) = (a.top.max(b.top), a.bottom.min(b.bottom));
            let (left, right) = (a.left.max(b.left), a.right.min(b.right));
            let at = |x: f32, y: f32| view.origin + vec2(x, y) * view.scale;
            let (center, size, first, second, step) = if a.right == b.left && top < bottom {
                let center = at(a.right as f32, (top + bottom) as f32 / 2.0);
                (center, vec2(38.0, 24.0), icon::LEFT, icon::RIGHT, vec2(8.0, 0.0))
            } else if a.bottom == b.top && left < right {
                let center = at((left + right) as f32 / 2.0, a.bottom as f32);
                (center, vec2(24.0, 38.0), icon::UP, icon::DOWN, vec2(0.0, 8.0))
            } else {
                continue;
            };
            painter.rect_filled(Rect::from_center_size(center, size), 12.0, palette.surface);
            for (symbol, position) in [(first, center - step), (second, center + step)] {
                painter.text(position, Align2::CENTER_CENTER, symbol, icon_font(13.0), palette.text);
            }
        }
    }
}
