//! Colours, fonts and the look of standard controls.
use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, FontTweak, RichText, Stroke, TextureId,
    Theme, ThemePreference, Ui, Visuals,
};
use parapar::settings;
use std::sync::Arc;

#[derive(Clone, Copy)]
pub struct Palette {
    pub is_dark: bool,
    pub background: Color32,
    /// Colour of the background at the bottom of the window.
    pub background_end: Color32,
    /// Large translucent areas.
    pub panel: Color32,
    /// Cards that hold text and controls.
    pub surface: Color32,
    /// Buttons and fields on a card.
    pub field: Color32,
    /// Buttons directly on the background.
    pub glass: Color32,
    /// Light that catches the edge of glass.
    pub edge: Color32,
    pub line: Color32,
    pub text: Color32,
    pub muted: Color32,
    /// Fill of the most important buttons and of the selected page.
    pub ink: Color32,
    pub on_ink: Color32,
    pub good: Color32,
    pub danger: Color32,
    pub scrim: Color32,
    pub grain: TextureId,
}

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

const fn white(alpha: u8) -> Color32 {
    Color32::from_rgba_premultiplied(alpha, alpha, alpha, alpha)
}

const LIGHT: Palette = Palette {
    is_dark: false,
    background: rgb(0xE0E1E5),
    background_end: rgb(0xC6D1EE),
    panel: white(105),
    surface: rgb(0xFDFDFE),
    field: rgb(0xEDEEF2),
    glass: white(135),
    edge: white(215),
    line: rgb(0xE2E4EA),
    text: rgb(0x141518),
    muted: rgb(0x595D68),
    ink: rgb(0x141518),
    on_ink: rgb(0xFFFFFF),
    good: rgb(0x2FC45A),
    danger: rgb(0xD8371F),
    scrim: Color32::from_rgba_premultiplied(0x96, 0x9A, 0xA6, 0xB4),
    grain: TextureId::Managed(0),
};

const DARK: Palette = Palette {
    is_dark: true,
    background: rgb(0x16171B),
    background_end: rgb(0x1E2438),
    panel: white(11),
    surface: rgb(0x2B2E37),
    field: rgb(0x3A3E49),
    glass: white(18),
    edge: white(34),
    line: rgb(0x3D414D),
    text: rgb(0xF2F3F6),
    muted: rgb(0xA6AAB6),
    ink: rgb(0xF2F3F6),
    on_ink: rgb(0x141518),
    good: rgb(0x3AD367),
    danger: rgb(0xFF7A63),
    scrim: Color32::from_rgba_premultiplied(0, 0, 0, 0xB0),
    grain: TextureId::Managed(0),
};

impl Palette {
    pub fn current(ui: &Ui, grain: TextureId) -> Self {
        Self { grain, ..if ui.visuals().dark_mode { DARK } else { LIGHT } }
    }

    fn visuals(&self, base: Visuals) -> Visuals {
        let mut v = base;
        v.override_text_color = Some(self.text);
        v.panel_fill = self.background;
        v.window_fill = self.surface;
        v.window_stroke = Stroke::new(1.0, self.line);
        v.window_corner_radius = CornerRadius::same(20);
        v.menu_corner_radius = CornerRadius::same(18);
        v.extreme_bg_color = self.field;
        v.slider_trailing_fill = true;
        v.selection.bg_fill = rgb(if self.is_dark { 0x4B5CA8 } else { 0xC3CEF6 });
        v.selection.stroke = Stroke::new(1.0, self.text);
        v.hyperlink_color = self.text;
        let hovered = self.field.lerp_to_gamma(self.text, 0.08);
        for (widget, fill, line) in [
            (&mut v.widgets.noninteractive, self.surface, Stroke::new(1.0, self.line)),
            (&mut v.widgets.inactive, self.field, Stroke::NONE),
            (&mut v.widgets.hovered, hovered, Stroke::NONE),
            (&mut v.widgets.active, hovered, Stroke::new(1.0, self.muted)),
            (&mut v.widgets.open, hovered, Stroke::NONE),
        ] {
            widget.bg_fill = fill;
            widget.weak_bg_fill = fill;
            widget.bg_stroke = line;
            widget.fg_stroke = Stroke::new(1.5, self.text);
            widget.corner_radius = CornerRadius::same(18);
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
    add("light", FontData::from_static(include_bytes!("../../assets/fonts/Urbanist-Regular.ttf")));
    add("regular", FontData::from_static(include_bytes!("../../assets/fonts/Urbanist-Medium.ttf")));
    add("bold", FontData::from_static(include_bytes!("../../assets/fonts/Urbanist-SemiBold.ttf")));
    let icons = FontData::from_static(include_bytes!("../../assets/fonts/Phosphor-subset.ttf"));
    add("icons", icons.tweak(FontTweak { y_offset_factor: 0.0, ..Default::default() }));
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
    fonts.families.insert(FontFamily::Name("bold".into()), family("bold"));
    fonts.families.insert(FontFamily::Name("light".into()), family("light"));
    fonts.families.insert(FontFamily::Name("icons".into()), vec!["icons".into()]);
    context.set_fonts(fonts);

    context.set_visuals_of(Theme::Light, LIGHT.visuals(Visuals::light()));
    context.set_visuals_of(Theme::Dark, DARK.visuals(Visuals::dark()));
    context.all_styles_mut(|style| {
        for (kind, font) in &mut style.text_styles {
            font.size = match kind {
                egui::TextStyle::Heading => 22.0,
                egui::TextStyle::Small => 13.0,
                _ => 15.0,
            };
        }
        style.spacing.button_padding = egui::vec2(16.0, 7.0);
        style.spacing.interact_size.y = 34.0;
        style.spacing.item_spacing = egui::vec2(8.0, 8.0);
        style.spacing.slider_width = 130.0;
        style.spacing.slider_rail_height = 6.0;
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

pub fn bold_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

/// For large text.
pub fn light_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("light".into()))
}

pub fn icon_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("icons".into()))
}

pub fn bold(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).font(bold_font(size))
}

/// Glyphs in the icon font.
pub mod icon {
    pub const PAUSE: &str = "\u{E39E}";
    pub const PLAY: &str = "\u{E3D0}";
    pub const REFRESH: &str = "\u{E094}";
    pub const LAPTOP: &str = "\u{E586}";
    pub const DESKTOP: &str = "\u{E560}";
    pub const PHONE: &str = "\u{E1E0}";
    pub const TABLET: &str = "\u{E1E6}";
    pub const TV: &str = "\u{EAE6}";
    pub const PRINTER: &str = "\u{E3DC}";
    pub const WIFI: &str = "\u{E4EA}";
    pub const APPLE: &str = "\u{E516}";
    pub const LINUX: &str = "\u{EB02}";
    pub const QUESTION: &str = "\u{E3E8}";
    pub const ARROW: &str = "\u{E06C}";
    pub const POINTER: &str = "\u{E1DC}";
    pub const LEFT: &str = "\u{E138}";
    pub const RIGHT: &str = "\u{E13A}";
    pub const UP: &str = "\u{E13C}";
    pub const DOWN: &str = "\u{E136}";
    pub const COFFEE: &str = "\u{E1C2}";
    pub const GLOBE: &str = "\u{E288}";
    pub const LINKEDIN: &str = "\u{E2EE}";
    pub const FACEBOOK: &str = "\u{E226}";
}
