//! The main page: every computer's screens, arranged by dragging.
use super::theme::{bold, bold_family, paint_pointer, Palette};
use super::{widgets, App};
use eframe::egui::{
    self, pos2, vec2, Align, Align2, CursorIcon, FontId, Frame, Layout, Margin, Pos2, Rect, RichText, Sense, Stroke,
    StrokeKind, Ui, Vec2,
};
use parapar::engine::{Computer, Snapshot};
use parapar::geometry::{Point, Rect as Pixels};
use parapar::layout::{self, NodeId};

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
        let room = area.shrink2(vec2(56.0, 44.0));
        let (width, height) = (content.width() as f32, content.height() as f32);
        // The cap keeps a single monitor from filling the whole page.
        let scale = (room.width() / width).min(room.height() / height).min(0.115);
        let middle = vec2(
            (content.left + content.right) as f32 / 2.0,
            (content.top + content.bottom) as f32 / 2.0,
        );
        Self { scale, origin: area.center() - middle * scale }
    }

    fn rect(&self, r: Pixels) -> Rect {
        let at = |x: i32, y: i32| self.origin + vec2(x as f32, y as f32) * self.scale;
        Rect::from_min_max(at(r.left, r.top), at(r.right, r.bottom)).shrink(2.0)
    }
}

impl App {
    pub fn computers_page(&mut self, ui: &mut Ui, snapshot: &Snapshot, palette: &Palette) {
        let subtitle = "Drag the screens to match your desk. The pointer crosses where they touch.";
        widgets::title(ui, "Computers", subtitle, palette);
        let alone = snapshot.computers.len() < 2;
        let below = 64.0 + 104.0 + 42.0 * snapshot.nearby.len().min(3) as f32;
        let height = (ui.available_height() - below).max(170.0);
        self.canvas_view(ui, snapshot, height, palette);
        ui.add_space(4.0);
        self.selected_computer(ui, snapshot, palette);
        self.connect_card(ui, snapshot, alone, palette);
    }

    fn canvas_view(&mut self, ui: &mut Ui, snapshot: &Snapshot, height: f32, palette: &Palette) {
        let (area, background) =
            ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
        ui.painter().rect_filled(area, 14.0, palette.desk);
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
                FontId::proportional(14.0),
                palette.muted,
            );
            return;
        };
        let view = self.canvas.drag.as_ref().map_or_else(|| View::fit(area, bounds), |drag| drag.view);
        let painter = ui.painter().with_clip_rect(area);

        for computer in &snapshot.computers {
            let id = computer.placement.id;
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
                        painter.rect(
                            view.rect(monitor.offset(offset)),
                            8.0,
                            palette.brand.gamma_multiply(0.15),
                            Stroke::new(2.0, palette.brand),
                            StrokeKind::Inside,
                        );
                    }
                }
            }
            let selected = self.canvas.selected == Some(id) && snapshot.computers.len() > 1;
            for (i, screen) in screens.iter().enumerate() {
                let is_first = i == 0;
                paint_screen(ui, &painter, screen.translate(moved), computer, i, is_first, selected, palette);
            }
        }
    }

    fn selected_computer(&mut self, ui: &mut Ui, snapshot: &Snapshot, palette: &Palette) {
        let selected = self
            .canvas
            .selected
            .and_then(|id| snapshot.computers.iter().find(|c| c.placement.id == id))
            .or_else(|| snapshot.computers.iter().find(|c| !c.is_me && c.online))
            .or_else(|| snapshot.computers.iter().find(|c| c.is_me));
        let Some(computer) = selected else { return };
        Frame::new().fill(palette.surface).corner_radius(12).inner_margin(Margin::symmetric(16, 8)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.set_height(34.0);
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                let (dot, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                let color = if computer.online { palette.brand } else { palette.muted };
                ui.painter().circle_filled(dot.center(), 5.0, color);
                ui.label(bold(&computer.placement.name, 14.0));
                ui.label(RichText::new(status(computer)).color(palette.muted));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if !computer.online {
                        if ui.button("Remove").clicked() {
                            self.engine.forget(computer.placement.id);
                        }
                    } else if !computer.is_me && ui.button("Control now").clicked() {
                        self.engine.switch_to(computer.placement.id);
                    }
                });
            });
        });
        ui.add_space(6.0);
    }

    fn connect_card(&mut self, ui: &mut Ui, snapshot: &Snapshot, alone: bool, palette: &Palette) {
        widgets::card(ui, palette, |ui| {
            ui.add_space(6.0);
            if snapshot.nearby.is_empty() {
                let text = if alone {
                    "Open Parapar on your other computer. It appears here when both are on the same network."
                } else {
                    "To add another computer, open Parapar on it."
                };
                ui.label(RichText::new(text).color(palette.muted));
            }
            egui::ScrollArea::vertical().max_height(140.0).show(ui, |ui| {
                for (name, address) in &snapshot.nearby {
                    ui.horizontal(|ui| {
                        ui.label(bold(name, 14.0));
                        ui.label(RichText::new(format!("{} · not connected yet", address.ip())).color(palette.muted));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if widgets::primary_button(ui, "Connect", palette).clicked() {
                                self.pin.clear();
                                self.engine.pair_with(address.to_string());
                            }
                        });
                    });
                }
            });
            ui.horizontal(|ui| {
                ui.label(RichText::new("Not listed? Enter its IP address").color(palette.muted));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let ready = !self.address.trim().is_empty();
                    let clicked = ui.add_enabled(ready, egui::Button::new("Connect")).clicked();
                    let field = egui::TextEdit::singleline(&mut self.address)
                        .hint_text("192.168.1.20")
                        .margin(Margin::symmetric(10, 7))
                        .desired_width(170.0);
                    let entered =
                        ui.add(field).lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
                    if ready && (clicked || entered) {
                        self.pin.clear();
                        self.engine.pair_with(self.address.trim().to_owned());
                    }
                });
            });
            ui.add_space(4.0);
        });
    }
}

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
    parts.extend(computer.latency.map(|latency| format!("{:.1} ms", latency.as_secs_f64() * 1000.0)));
    parts.join(" · ")
}

#[allow(clippy::too_many_arguments)]
fn paint_screen(
    ui: &Ui,
    painter: &egui::Painter,
    area: Rect,
    computer: &Computer,
    number: usize,
    is_first: bool,
    selected: bool,
    palette: &Palette,
) {
    let (fill, text) = if !computer.online {
        (palette.desk, palette.muted)
    } else if computer.is_me {
        (palette.brand, palette.on_brand)
    } else {
        (palette.other, palette.on_other)
    };
    let line = if selected {
        Stroke::new(2.5, palette.pointer)
    } else if computer.is_me && computer.online {
        Stroke::NONE
    } else {
        Stroke::new(1.5, palette.line)
    };
    painter.rect(area, 8.0, fill, line, StrokeKind::Inside);

    let inner = painter.with_clip_rect(area.intersect(painter.clip_rect()));
    let title = if is_first { computer.placement.name.clone() } else { format!("Screen {}", number + 1) };
    let size = (area.width() / 11.0).clamp(11.0, 17.0);
    let font = FontId::new(size, bold_family());
    // Long names shrink to fit instead of being cut off.
    let mut galley = inner.layout_no_wrap(title.clone(), font, text);
    let room = area.width() - 16.0;
    if galley.size().x > room {
        let smaller = (size * room / galley.size().x).max(9.0);
        galley = inner.layout_no_wrap(title, FontId::new(smaller, bold_family()), text);
    }
    let left = (area.center().x - galley.size().x / 2.0).max(area.left() + 8.0);
    inner.galley(pos2(left, area.center().y - galley.size().y), galley, text);

    let pixels = &computer.placement.screen.monitors[number];
    let detail = if computer.is_me && is_first {
        "This computer".to_owned()
    } else if !computer.online {
        "Offline".to_owned()
    } else {
        format!("{} × {}", pixels.width(), pixels.height())
    };
    inner.text(
        area.center() + vec2(0.0, 4.0),
        Align2::CENTER_TOP,
        detail,
        FontId::proportional((size - 3.0).max(9.5)),
        text.gamma_multiply(0.75),
    );
    if computer.controlled && is_first {
        paint_pointer(ui, area.right_top() + vec2(-26.0, 10.0), 18.0, palette);
    }
}
