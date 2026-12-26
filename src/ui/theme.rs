//! Colours, fonts and shared drawing.
use eframe::egui::{
    self, pos2, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, Pos2, Rect, RichText, Shape, Stroke,
    StrokeKind, Theme, ThemePreference, Ui, Visuals,
};
use parapar::settings;
use std::sync::Arc;

/// Teal marks this computer, amber marks wherever the pointer is.
#[derive(Clone, Copy)]
pub struct Palette {
    pub background: Color32,
    pub surface: Color32,
    /// Behind the monitor arrangement.
    pub desk: Color32,
    pub line: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub brand: Color32,
    pub on_brand: Color32,
    pub other: Color32,
    pub on_other: Color32,
    pub pointer: Color32,
    pub danger: Color32,
}

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

const LIGHT: Palette = Palette {
    background: rgb(0xEDF1F1),
    surface: rgb(0xFFFFFF),
    desk: rgb(0xDDE5E5),
    line: rgb(0xCBD6D6),
    text: rgb(0x14272A),
    muted: rgb(0x5A6E71),
    brand: rgb(0x0C5F63),
    on_brand: rgb(0xFFFFFF),
    other: rgb(0xFFFFFF),
    on_other: rgb(0x14272A),
    pointer: rgb(0xF0A21A),
    danger: rgb(0xB9382C),
};

const DARK: Palette = Palette {
    background: rgb(0x10191B),
    surface: rgb(0x1A2629),
    desk: rgb(0x0B1214),
    line: rgb(0x2F4145),
    text: rgb(0xE6EEEE),
    muted: rgb(0x93A7AA),
    brand: rgb(0x1F7F83),
    on_brand: rgb(0xFFFFFF),
    other: rgb(0x27373B),
    on_other: rgb(0xE6EEEE),
    pointer: rgb(0xFFBE3D),
    danger: rgb(0xFF8A7A),
};

impl Palette {
    pub fn current(ui: &Ui) -> Self {
        if ui.visuals().dark_mode { DARK } else { LIGHT }
    }

    fn visuals(&self, base: Visuals) -> Visuals {
        let mut v = base;
        v.override_text_color = Some(self.text);
        v.panel_fill = self.background;
        v.window_fill = self.surface;
        v.window_stroke = Stroke::new(1.0, self.line);
        v.window_corner_radius = CornerRadius::same(16);
        v.extreme_bg_color = self.background;
        v.selection.bg_fill = self.brand.gamma_multiply(0.35);
        v.selection.stroke = Stroke::new(1.0, self.brand);
        v.hyperlink_color = self.brand;
        for (widget, fill, line) in [
            (&mut v.widgets.noninteractive, self.surface, self.line),
            (&mut v.widgets.inactive, self.background, self.line),
            (&mut v.widgets.hovered, self.desk, self.muted),
            (&mut v.widgets.active, self.desk, self.brand),
            (&mut v.widgets.open, self.desk, self.brand),
        ] {
            widget.bg_fill = fill;
            widget.weak_bg_fill = fill;
            widget.bg_stroke = Stroke::new(1.0, line);
            widget.fg_stroke = Stroke::new(1.0, self.text);
            widget.corner_radius = CornerRadius::same(8);
            widget.expansion = 0.0;
        }
        v
    }
}

pub fn install(context: &egui::Context) {
    let mut fonts = FontDefinitions::empty();
    let mut add = |name: &str, data: FontData| {
        fonts.font_data.insert(name.to_owned(), Arc::new(data));
    };
    add("regular", FontData::from_static(include_bytes!("../../assets/Inter-Regular.ttf")));
    add("bold", FontData::from_static(include_bytes!("../../assets/Inter-SemiBold.ttf")));
    let mut fallback = Vec::new();
    // Computer names can be in any script; Windows has fonts for most of them.
    let system_fonts = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
    for file in ["segoeui.ttf", "Nirmala.ttc", "Nirmala.ttf", "seguisym.ttf"] {
        if let Ok(data) = std::fs::read(format!(r"{system_fonts}\Fonts\{file}")) {
            add(file, FontData::from_owned(data));
            fallback.push(file.to_owned());
        }
    }
    let family = |first: &str| [vec![first.to_owned()], fallback.clone()].concat();
    fonts.families.insert(FontFamily::Proportional, family("regular"));
    fonts.families.insert(FontFamily::Monospace, family("regular"));
    fonts.families.insert(bold_family(), family("bold"));
    context.set_fonts(fonts);

    context.set_visuals_of(Theme::Light, LIGHT.visuals(Visuals::light()));
    context.set_visuals_of(Theme::Dark, DARK.visuals(Visuals::dark()));
    context.all_styles_mut(|style| {
        for (kind, font) in &mut style.text_styles {
            font.size = match kind {
                egui::TextStyle::Heading => 22.0,
                egui::TextStyle::Small => 12.0,
                _ => 14.0,
            };
        }
        style.spacing.button_padding = egui::vec2(14.0, 7.0);
        style.spacing.interact_size.y = 32.0;
        style.spacing.item_spacing = egui::vec2(8.0, 8.0);
        style.interaction.selectable_labels = false;
    });
}

pub fn apply_preference(context: &egui::Context, theme: settings::Theme) {
    context.set_theme(match theme {
        settings::Theme::System => ThemePreference::System,
        settings::Theme::Light => ThemePreference::Light,
        settings::Theme::Dark => ThemePreference::Dark,
    });
}

pub fn bold_family() -> FontFamily {
    FontFamily::Name("bold".into())
}

pub fn bold(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).family(bold_family()).size(size)
}

/// Mouse pointer with its tip at `tip`.
pub fn paint_pointer(ui: &Ui, tip: Pos2, size: f32, palette: &Palette) {
    let at = |x: f32, y: f32| tip + egui::vec2(x, y) * size;
    let edge = Stroke::new(1.5, palette.background);
    // Two convex parts, because the outline as a whole is not convex.
    let stem = vec![at(0.26, 0.62), at(0.42, 1.0), at(0.60, 0.92), at(0.44, 0.55)];
    let head = vec![at(0.0, 0.0), at(0.0, 0.88), at(0.26, 0.64), at(0.70, 0.62)];
    ui.painter().add(Shape::convex_polygon(stem, palette.pointer, edge));
    ui.painter().add(Shape::convex_polygon(head, palette.pointer, edge));
}

pub fn paint_logo(ui: &Ui, area: Rect, palette: &Palette) {
    let s = area.width() / 26.0;
    let rect = |x: f32, y: f32, w: f32, h: f32| {
        Rect::from_min_size(area.min + egui::vec2(x, y) * s, egui::vec2(w, h) * s)
    };
    ui.painter().rect_filled(rect(0.0, 3.0, 12.0, 13.0), 2.5 * s, palette.brand);
    ui.painter().rect_stroke(
        rect(15.0, 7.0, 10.0, 12.0),
        2.5 * s,
        Stroke::new(1.8 * s, palette.brand),
        StrokeKind::Inside,
    );
    paint_pointer(ui, pos2(area.left() + 9.0 * s, area.top() + 7.0 * s), 16.0 * s, palette);
}
