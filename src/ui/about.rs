//! What Parapar is, what changed, what is planned and who makes it.
use super::shapes::{self, Art, Gradient};
use super::theme::{bold, icon, icon_font, Palette};
use super::{system, widgets, App};
use eframe::egui::{vec2, Align, Align2, Button, Color32, Label, Layout, RichText, Sense, Ui};

const COFFEE: &str = "https://www.buymeacoffee.com/rakibulhashanrabbi";
const SOURCE: &str = "https://github.com/Rakibul-Hashan/parapar";

struct Link {
    symbol: &'static str,
    colors: &'static Gradient,
    label: &'static str,
    address: &'static str,
}

const MAKER: [Link; 3] = [
    Link { symbol: icon::GLOBE, colors: &shapes::TEAL, label: "Website", address: "https://rakibulhashanrabbi.com/" },
    Link {
        symbol: icon::LINKEDIN,
        colors: &shapes::VIOLET,
        label: "LinkedIn",
        address: "https://www.linkedin.com/in/rakibulhashanrabbi/",
    },
    Link {
        symbol: icon::FACEBOOK,
        colors: &shapes::PINK,
        label: "Facebook",
        address: "https://www.facebook.com/rakibulhashanrabbi/",
    },
];

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Section {
    #[default]
    Parapar,
    News,
    Roadmap,
}

impl Section {
    const ALL: [(Section, &'static str); 3] =
        [(Section::Parapar, "Parapar"), (Section::News, "What's new"), (Section::Roadmap, "Roadmap")];

    pub fn heading(self) -> (&'static str, &'static str) {
        match self {
            Section::Parapar => ("About", "What Parapar is, and who makes it."),
            Section::News => ("What's new", "Every change, newest version first."),
            Section::Roadmap => ("Roadmap", "What is planned. The order can change, and there are no dates."),
        }
    }

    pub fn summary(self) -> (&'static str, String, &'static Gradient, Art) {
        match self {
            Section::Parapar => {
                ("Support", "If you like Parapar, you can buy its maker a coffee".into(), &shapes::AMBER, Art::Sunrise)
            }
            Section::News => {
                ("Installed", format!("Version {}", env!("CARGO_PKG_VERSION")), &shapes::CORAL, Art::Rings)
            }
            Section::Roadmap => ("Planned", "Parapar for Mac, and more".into(), &shapes::VIOLET, Art::Fans),
        }
    }
}

impl App {
    pub fn about_sections(&mut self, ui: &mut Ui, palette: &Palette) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for (section, label) in Section::ALL {
                if widgets::pill(ui, label, self.about == section, palette).clicked() {
                    self.about = section;
                }
            }
        });
        ui.add_space(6.0);
    }

    pub fn about_page(&mut self, ui: &mut Ui, palette: &Palette) {
        match self.about {
            Section::Parapar => self.maker_page(ui, palette),
            Section::News => {
                self.update_card(ui, palette);
                document(ui, include_str!("../../CHANGELOG.md"), palette);
            }
            Section::Roadmap => document(ui, include_str!("../../ROADMAP.md"), palette),
        }
    }

    fn maker_page(&mut self, ui: &mut Ui, palette: &Palette) {
        widgets::card(ui, palette, |ui| {
            let title = format!("Parapar {}", env!("CARGO_PKG_VERSION"));
            let detail = "One mouse, keyboard and clipboard for your PCs and your Android phone. Free and open source.";
            widgets::row(ui, &title, detail, palette, |ui| {
                if ui.button("Source code").on_hover_text(SOURCE).clicked() {
                    self.open_link(SOURCE);
                }
            });
        });
        widgets::card(ui, palette, |ui| {
            let coffee = Link { symbol: icon::COFFEE, colors: &shapes::AMBER, label: "Buy me a coffee", address: COFFEE };
            self.link_row(ui, &coffee, "A small gift, if you like Parapar.", true, palette);
        });
        widgets::card(ui, palette, |ui| {
            ui.add_space(6.0);
            ui.label(bold("Made by Rakibul Hashan Rabbi", 16.0));
            for (i, link) in MAKER.iter().enumerate() {
                if i > 0 {
                    widgets::divider(ui, palette);
                }
                let shown = link.address.trim_start_matches("https://").trim_start_matches("www.").trim_end_matches('/');
                self.link_row(ui, link, shown, false, palette);
            }
        });
    }

    fn link_row(&mut self, ui: &mut Ui, link: &Link, detail: &str, is_primary: bool, palette: &Palette) {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let (tile, _) = ui.allocate_exact_size(vec2(42.0, 42.0), Sense::hover());
            shapes::gradient(ui.painter(), tile, 13.0, link.colors, palette);
            ui.painter().text(tile.center(), Align2::CENTER_CENTER, link.symbol, icon_font(22.0), Color32::WHITE);
            ui.add_space(6.0);
            ui.vertical(|ui| {
                ui.set_width((ui.available_width() - 110.0).max(200.0));
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(link.label);
                ui.label(RichText::new(detail).size(13.5).color(palette.muted));
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let button = if is_primary { widgets::primary("Open", palette) } else { Button::new("Open") };
                if ui.add(button).on_hover_text(link.address).clicked() {
                    self.open_link(link.address);
                }
            });
        });
        ui.add_space(6.0);
    }

    fn open_link(&mut self, address: &str) {
        if let Err(error) = system::open_page(address) {
            self.error = Some(error.to_string());
        }
    }
}

/// A Markdown file that is also shipped with the source, one card for each `##` heading.
fn document(ui: &mut Ui, text: &str, palette: &Palette) {
    // The part before the first heading only explains the file.
    for part in text.split("\n## ").skip(1) {
        let mut lines = part.lines();
        widgets::card(ui, palette, |ui| {
            ui.add_space(6.0);
            let heading = lines.next().unwrap_or_default().replace(['[', ']'], "");
            ui.label(bold(heading, 18.0));
            for line in lines.filter(|line| !line.trim().is_empty()) {
                if let Some(heading) = line.strip_prefix("### ") {
                    ui.add_space(6.0);
                    ui.label(bold(heading, 14.0).color(palette.muted));
                } else if let Some(item) = line.strip_prefix("- ") {
                    ui.horizontal_top(|ui| {
                        ui.label(RichText::new("•").color(palette.muted));
                        ui.add(Label::new(item.replace("**", "").replace('`', "")).wrap());
                    });
                } else {
                    ui.label(line);
                }
            }
            ui.add_space(6.0);
        });
    }
}
