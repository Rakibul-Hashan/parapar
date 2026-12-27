//! Squircles, grainy gradients and line art.
use super::theme::Palette;
use eframe::egui::epaint::{Vertex, WHITE_UV};
use eframe::egui::{self, pos2, vec2, Color32, ColorImage, Mesh, Painter, Pos2, Rect, Shape, Stroke, TextureOptions, Vec2};

const GRAIN_SIZE: usize = 128;
const CORNER_STEPS: usize = 14;

/// Colours placed inside a unit square, blended by distance.
pub struct Gradient([(f32, f32, u32); 5]);

/// The lower part is deep enough for white text.
pub const AMBER: Gradient = Gradient([
    (0.0, 0.0, 0xE3B23F),
    (1.0, 0.0, 0xF3CB52),
    (0.55, 0.42, 0xD98A35),
    (0.0, 1.0, 0xA94A22),
    (1.0, 1.0, 0xB4591F),
]);
pub const VIOLET: Gradient = Gradient([
    (0.0, 0.0, 0x86B7F7),
    (1.0, 0.0, 0xCDB2F7),
    (0.55, 0.42, 0x8A8FEC),
    (0.0, 1.0, 0x3F57BE),
    (1.0, 1.0, 0x8447A8),
]);
pub const PINK: Gradient = Gradient([
    (0.0, 0.0, 0xF7B7C0),
    (1.0, 0.0, 0xF08BB0),
    (0.55, 0.42, 0xE2648F),
    (0.0, 1.0, 0xB02E66),
    (1.0, 1.0, 0xB93F55),
]);
pub const TEAL: Gradient = Gradient([
    (0.0, 0.0, 0x83DCCB),
    (1.0, 0.0, 0xB2E08D),
    (0.55, 0.42, 0x4DB3A0),
    (0.0, 1.0, 0x17706F),
    (1.0, 1.0, 0x2B7A4C),
]);
pub const CORAL: Gradient = Gradient([
    (0.0, 0.0, 0xF8BE96),
    (1.0, 0.0, 0xF4A0B4),
    (0.55, 0.42, 0xEE7453),
    (0.0, 1.0, 0xB53A2A),
    (1.0, 1.0, 0xA83A5E),
]);

impl Gradient {
    fn at(&self, x: f32, y: f32) -> Color32 {
        let (mut sum, mut total) = ([0.0; 3], 0.0);
        for (cx, cy, color) in self.0 {
            let distance = (x - cx).powi(2) + (y - cy).powi(2);
            let near = distance + 0.06;
            // The same as `near.powf(-1.5)`, but much faster.
            let weight = 1.0 / (near * near.sqrt());
            for (i, channel) in sum.iter_mut().enumerate() {
                *channel += weight * (color >> (16 - 8 * i) & 0xFF) as f32;
            }
            total += weight;
        }
        let [r, g, b] = sum.map(|channel| (channel / total).round() as u8);
        Color32::from_rgb(r, g, b)
    }
}

/// The outline of a rectangle with corners that curve in gradually.
fn outline(area: Rect, radius: f32) -> Vec<Pos2> {
    // The curve starts further out than on a round corner of the same size.
    let reach = (radius * 1.5).min(area.width() / 2.0).min(area.height() / 2.0);
    let corners = [
        (area.right_bottom(), vec2(1.0, 1.0), false),
        (area.left_bottom(), vec2(-1.0, 1.0), true),
        (area.left_top(), vec2(-1.0, -1.0), false),
        (area.right_top(), vec2(1.0, -1.0), true),
    ];
    let mut points = Vec::with_capacity(4 * (CORNER_STEPS + 1));
    for (corner, direction, is_reversed) in corners {
        let center = corner - direction * reach;
        for step in 0..=CORNER_STEPS {
            let step = if is_reversed { CORNER_STEPS - step } else { step };
            let (sin, cos) = (step as f32 / CORNER_STEPS as f32 * std::f32::consts::FRAC_PI_2).sin_cos();
            points.push(center + direction * reach * vec2(cos.max(0.0).powf(0.72), sin.max(0.0).powf(0.72)));
        }
    }
    points.dedup_by(|a, b| a.distance(*b) < 0.01);
    points
}

pub fn squircle(area: Rect, radius: f32, fill: Color32, line: Stroke) -> Shape {
    Shape::convex_polygon(outline(area, radius), fill, line)
}

pub fn gradient(painter: &Painter, area: Rect, radius: f32, gradient: &Gradient, palette: &Palette) {
    const RINGS: usize = 9;
    let points = outline(area, radius);
    let count = points.len() as u32;
    let color = |p: Pos2| {
        let color = gradient.at((p.x - area.left()) / area.width(), (p.y - area.top()) / area.height());
        if palette.is_dark { color.lerp_to_gamma(Color32::BLACK, 0.12) } else { color }
    };
    let center = area.center();
    let mut mesh = Mesh::default();
    mesh.colored_vertex(center, color(center));
    for ring in 1..=RINGS {
        for point in &points {
            let p = center + (*point - center) * (ring as f32 / RINGS as f32);
            mesh.colored_vertex(p, color(p));
        }
    }
    // A last ring that fades out smooths the edge.
    let soft = 1.0 / painter.pixels_per_point();
    for point in &points {
        mesh.colored_vertex(*point + (*point - center).normalized() * soft, Color32::TRANSPARENT);
    }
    for i in 0..count {
        let next = (i + 1) % count;
        mesh.add_triangle(0, 1 + i, 1 + next);
        for ring in 0..RINGS as u32 {
            let (inner, outer) = (1 + ring * count, 1 + (ring + 1) * count);
            mesh.add_triangle(inner + i, outer + i, outer + next);
            mesh.add_triangle(inner + i, outer + next, inner + next);
        }
    }
    painter.add(Shape::mesh(mesh));
    painter.add(grain(&points, center, painter.pixels_per_point(), palette));
    painter.add(Shape::closed_line(
        outline(area.shrink(0.75), radius),
        Stroke::new(1.0, Color32::from_white_alpha(if palette.is_dark { 40 } else { 110 })),
    ));
}

fn grain(points: &[Pos2], center: Pos2, pixels_per_point: f32, palette: &Palette) -> Shape {
    let mut mesh = Mesh::with_texture(palette.grain);
    for point in std::iter::once(&center).chain(points) {
        let uv = (point.to_vec2() * pixels_per_point / GRAIN_SIZE as f32).to_pos2();
        mesh.vertices.push(Vertex { pos: *point, uv, color: Color32::WHITE });
    }
    let count = points.len() as u32;
    for i in 0..count {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % count);
    }
    Shape::mesh(mesh)
}

/// Fine noise that is repeated over gradients.
pub fn load_grain(context: &egui::Context) -> egui::TextureHandle {
    let mut seed = 0x2545_F491u32;
    let pixels = (0..GRAIN_SIZE * GRAIN_SIZE)
        .map(|_| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            let strength = (seed >> 8 & 0xFF) as u8;
            if seed & 1 == 0 { Color32::from_white_alpha(strength / 15) } else { Color32::from_black_alpha(strength / 18) }
        })
        .collect();
    let options = TextureOptions { wrap_mode: egui::TextureWrapMode::Repeat, ..TextureOptions::NEAREST };
    context.load_texture("grain", ColorImage::new([GRAIN_SIZE; 2], pixels), options)
}

/// Grey that turns a little blue towards the bottom.
pub fn background(painter: &Painter, area: Rect, palette: &Palette) {
    let mut mesh = Mesh::default();
    let middle = area.top() + area.height() * 0.45;
    for (y, left, right) in [
        (area.top(), palette.background, palette.background),
        (middle, palette.background, palette.background),
        (area.bottom(), palette.background_end, palette.background_end.lerp_to_gamma(palette.background, 0.45)),
    ] {
        for (x, color) in [(area.left(), left), (area.right(), right)] {
            mesh.vertices.push(Vertex { pos: pos2(x, y), uv: WHITE_UV, color });
        }
    }
    for i in [0, 2] {
        mesh.add_triangle(i, i + 1, i + 2);
        mesh.add_triangle(i + 1, i + 2, i + 3);
    }
    painter.add(Shape::mesh(mesh));
}

#[derive(Clone, Copy)]
pub enum Art {
    /// Rings lying flat, like a signal around a point.
    Rings,
    /// Circles in a row that overlap.
    Chain,
    /// Two fans meeting in the middle.
    Fans,
    /// Arcs over a horizon.
    Sunrise,
}

/// Fits the drawing into `area`, keeping its shape.
pub fn art(painter: &Painter, area: Rect, art: Art) {
    let size = area.width().min(area.height() * 2.2) / 2.0;
    let c = area.center();
    let thin = Stroke::new(1.0, Color32::from_white_alpha(120));
    let faint = Stroke::new(1.0, Color32::from_white_alpha(70));
    let dot = |p: Pos2, radius: f32| {
        painter.circle_filled(p, radius, Color32::WHITE);
    };
    let ellipse = |center: Pos2, radius: Vec2, stroke: Stroke| {
        painter.add(Shape::ellipse_stroke(center, radius, stroke));
    };
    match art {
        Art::Rings => {
            for i in 1..=5 {
                let r = size * i as f32 / 5.0;
                ellipse(c, vec2(r, r * 0.34), if i % 2 == 0 { faint } else { thin });
            }
            dot(c, 2.5);
            for (x, y) in [(-1.0, 0.0), (0.8, 0.0), (0.0, 0.34)] {
                dot(c + vec2(x, y) * size, 1.8);
            }
        }
        Art::Chain => {
            let r = size * 0.42;
            for i in -2..=2 {
                let x = i as f32 * r * 0.62;
                ellipse(c + vec2(x, 0.0), Vec2::splat(r), if i == 0 { thin } else { faint });
            }
            painter.line_segment([c - vec2(size, 0.0), c + vec2(size, 0.0)], faint);
            for x in [-1.0, 0.0, 1.0] {
                dot(c + vec2(x * size, 0.0), 2.2);
            }
        }
        Art::Fans => {
            let (w, h) = (size * 0.8, size * 0.42);
            for i in 0..=8 {
                let y = h * (i as f32 / 4.0 - 1.0);
                painter.line_segment([c + vec2(-w, y), c + vec2(w, -y)], if i % 4 == 0 { thin } else { faint });
            }
            for side in [-1.0, 1.0] {
                ellipse(c + vec2(side * w, 0.0), vec2(size * 0.09, h), thin);
            }
            dot(c, 2.5);
        }
        Art::Sunrise => {
            let base = c + vec2(0.0, size * 0.22);
            for (i, x) in [-0.62, 0.0, 0.62].into_iter().enumerate() {
                let r = size * if i == 1 { 0.5 } else { 0.3 };
                let arc: Vec<Pos2> = (0..=32)
                    .map(|step| {
                        let (sin, cos) = (step as f32 / 32.0 * std::f32::consts::PI).sin_cos();
                        base + vec2(x * size + cos * r, -sin * r)
                    })
                    .collect();
                painter.add(Shape::line(arc, if i == 1 { thin } else { faint }));
                dot(base + vec2(x * size, -r), 2.0);
            }
            painter.line_segment([base - vec2(size, 0.0), base + vec2(size, 0.0)], faint);
        }
    }
}
