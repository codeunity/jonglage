//! Native skin using the same artwork, type and icon set as the phone and web UI.
use super::*;
use egui::{FontFamily, Painter, TextureHandle};
use resvg::{tiny_skia, usvg};

pub const ORANGE: Color = Color::from_rgb(255, 118, 13);
pub const WARM: Color = Color::from_rgb(255, 150, 71);
pub const GREEN: Color = Color::from_rgb(100, 222, 167);
pub const MUTED: Color = Color::from_rgb(165, 173, 183);
pub const LIGHT: Color = Color::from_rgb(209, 215, 223);
pub const TILE: Color = Color::from_rgb(21, 27, 35);
pub const BG: Color = Color::from_rgb(12, 17, 22);
pub const SURFACE: Color = Color::from_rgb(33, 38, 45);
pub const LINE: Color = Color::from_rgba_premultiplied(34, 34, 34, 34);
pub const WHITE: Color = Color::WHITE;
pub const CENTER: Align2 = Align2::CENTER_CENTER;
pub const LEFT: Align2 = Align2::LEFT_CENTER;
pub const RIGHT: Align2 = Align2::RIGHT_CENTER;

// Match the translucent CSS lines when painting on the sRGB framebuffer.
pub fn white_overlay(alpha: u8) -> Color {
    Color::from_rgba_premultiplied(alpha, alpha, alpha, alpha)
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("Bold".into()))
}
pub fn regular(size: f32) -> FontId {
    FontId::proportional(size)
}
pub fn area(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w, h))
}
pub fn centered(c: Pos2, w: f32, h: f32) -> Rect {
    Rect::from_center_size(c, vec2(w, h))
}
pub fn outline(p: &Painter, r: Rect, radius: u8, color: Color) {
    p.rect_stroke(
        r,
        radius,
        Stroke::new(1_f32, color),
        egui::StrokeKind::Inside,
    );
}

fn install(ctx: &egui::Context) {
    let mut defs = egui::FontDefinitions::default();
    let mut fallback = defs.families[&FontFamily::Proportional].clone();
    for (name, file) in [
        (
            "Mona Sans",
            &include_bytes!("../../public/MonaSans-Regular.woff2")[..],
        ),
        (
            "Mona Sans Bold",
            &include_bytes!("../../public/MonaSans-Bold.woff2")[..],
        ),
    ] {
        let font = woff2_patched::convert_woff2_to_ttf(&mut &file[..]).expect("bundled Mona Sans");
        defs.font_data
            .insert(name.into(), egui::FontData::from_owned(font).into());
    }
    defs.families
        .get_mut(&FontFamily::Proportional)
        .unwrap()
        .insert(0, "Mona Sans".into());
    fallback.insert(0, "Mona Sans Bold".into());
    defs.families
        .insert(FontFamily::Name("Bold".into()), fallback);
    ctx.set_fonts(defs);
    let mut style = egui::Style {
        visuals: egui::Visuals::dark(),
        ..Default::default()
    };
    let v = &mut style.visuals;
    v.panel_fill = BG;
    v.window_fill = TILE;
    v.window_stroke = Stroke::new(1_f32, LINE);
    v.extreme_bg_color = BG;
    v.selection.bg_fill = Color::from_rgb(145, 64, 11);
    v.selection.stroke = Stroke::new(1_f32, ORANGE);
    v.hyperlink_color = WARM;
    v.widgets.noninteractive.fg_stroke.color = LIGHT;
    v.widgets.inactive.bg_fill = SURFACE;
    v.widgets.inactive.weak_bg_fill = SURFACE;
    v.widgets.hovered.bg_fill = Color::from_rgb(51, 60, 72);
    v.widgets.hovered.weak_bg_fill = v.widgets.hovered.bg_fill;
    v.widgets.active.bg_fill = Color::from_rgb(133, 66, 21);
    for state in [
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
    ] {
        state.corner_radius = 8.into();
        state.bg_stroke = Stroke::new(1_f32, LINE);
    }
    style.spacing.button_padding = vec2(12., 8.);
    style.spacing.item_spacing = vec2(9., 10.);
    style.text_styles.insert(egui::TextStyle::Button, bold(15.));
    style
        .text_styles
        .insert(egui::TextStyle::Body, regular(16.));
    style
        .text_styles
        .insert(egui::TextStyle::Heading, bold(21.));
    ctx.set_style(style);
}

fn raster(svg: &str, width: u32) -> Option<tiny_skia::Pixmap> {
    let svg = svg.replace("currentColor", "#ffffff");
    let tree =
        usvg::Tree::from_str(&svg, &usvg::Options::default(), &usvg::Resolvers::default()).ok()?;
    let scale = width as f32 / tree.size().width();
    let mut pixmap = tiny_skia::Pixmap::new(width, (tree.size().height() * scale).round() as u32)?;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    Some(pixmap)
}
pub fn window_icon() -> Option<egui::IconData> {
    let p = raster(include_str!("../../public/ball.svg"), 96)?;
    Some(egui::IconData {
        width: p.width(),
        height: p.height(),
        rgba: p
            .pixels()
            .iter()
            .flat_map(|pixel| {
                let c = pixel.demultiply();
                [c.red(), c.green(), c.blue(), c.alpha()]
            })
            .collect(),
    })
}

pub struct Assets {
    pub forest: TextureHandle,
    icons: BTreeMap<&'static str, TextureHandle>,
}
impl Assets {
    pub fn new(ctx: &egui::Context) -> Self {
        install(ctx);
        let img = image::load_from_memory(include_bytes!("../../public/forest.png"))
            .unwrap()
            .into_rgba8();
        let forest = ctx.load_texture(
            "forest",
            egui::ColorImage::from_rgba_unmultiplied(
                [img.width() as usize, img.height() as usize],
                img.as_raw(),
            ),
            egui::TextureOptions::LINEAR,
        );
        let mut icons = BTreeMap::new();
        let mut add = |name, svg, width| {
            let p = raster(svg, width).expect("bundled SVG");
            let img = egui::ColorImage::from_rgba_premultiplied(
                [width as usize, p.height() as usize],
                p.data(),
            );
            icons.insert(
                name,
                ctx.load_texture(name, img, egui::TextureOptions::LINEAR),
            );
        };
        add("logo", include_str!("../../public/logo.svg"), 520);
        macro_rules! icons { ($($name:literal),*)=>{$(add($name,include_str!(concat!("../../public/icons/",$name,".svg")),72);)*}; }
        icons!(
            "arrow-down-to-line",
            "audio-lines",
            "box",
            "chart-no-axes-column",
            "chevron-right",
            "circle-dot",
            "circle-help",
            "circle-stop",
            "hand",
            "history",
            "maximize",
            "minimize",
            "minus",
            "pause",
            "play",
            "plus",
            "smartphone",
            "timer",
            "trophy",
            "user-round",
            "users",
            "video-off",
            "video",
            "volume-2",
            "volume-x",
            "x"
        );
        Self { forest, icons }
    }
    pub fn icon(&self, p: &Painter, name: &str, c: Pos2, w: f32, color: Color) {
        let t = &self.icons[name];
        p.image(
            t.id(),
            centered(c, w, w / t.aspect_ratio()),
            area(0., 0., 1., 1.),
            color,
        );
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Normal,
    Primary,
    Muted,
    Plain,
    Selected,
    Glass,
    Circle,
}
pub struct Control<'a> {
    label: &'a str,
    icon: &'a str,
    key: &'a str,
    kind: Kind,
    size: f32,
    enabled: bool,
    tip: &'a str,
}
impl<'a> Control<'a> {
    pub fn sound(muted: bool) -> Self {
        if muted {
            Self::new("Muted")
                .icon("volume-x")
                .kind(Kind::Muted)
                .tip("Turn game sound on")
        } else {
            Self::new("Sound on")
                .icon("volume-2")
                .kind(Kind::Primary)
                .tip("Mute game sound")
        }
    }

    pub fn new(label: &'a str) -> Self {
        Self {
            label,
            icon: "",
            key: "",
            kind: Kind::Normal,
            size: 16.,
            enabled: true,
            tip: "",
        }
    }
    pub fn icon(mut self, icon: &'a str) -> Self {
        self.icon = icon;
        self
    }
    pub fn key(mut self, key: &'a str) -> Self {
        self.key = key;
        self
    }
    pub fn kind(mut self, kind: Kind) -> Self {
        self.kind = kind;
        self
    }
    pub fn size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
    pub fn tip(mut self, tip: &'a str) -> Self {
        self.tip = tip;
        self
    }
    pub fn selected(mut self, yes: bool) -> Self {
        if yes {
            self.kind = Kind::Selected;
        }
        self
    }
    // Flow-layout counterpart of draw, with the same typography, focus,
    // pressed state, hit target and keyboard behaviour as the dashboard.
    pub fn button(self, ui: &mut Ui, assets: &Assets, id: &str) -> bool {
        let label = ui
            .painter()
            .layout_no_wrap(self.label.into(), bold(self.size), WHITE);
        let extra = if self.icon.is_empty() {
            0.
        } else {
            self.size * 1.8
        };
        let size = vec2((label.size().x + extra + 25.).ceil().max(36.), 36.);
        let (r, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        self.draw(ui, assets, r, id)
    }
    pub fn draw(self, ui: &Ui, assets: &Assets, r: Rect, id: &str) -> bool {
        let resp = ui.interact(
            r,
            ui.make_persistent_id(id),
            if self.enabled {
                egui::Sense::click()
            } else {
                egui::Sense::hover()
            },
        );
        let label = if self.label.is_empty() {
            self.tip
        } else {
            self.label
        };
        resp.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, self.enabled, label)
        });
        let hot = self.enabled && (resp.hovered() || resp.has_focus());
        let p = ui.painter();
        let pressed = resp.is_pointer_button_down_on();
        let r = if pressed { r.shrink(1.) } else { r };
        let (bg, mut ink, border, radius) = match self.kind {
            Kind::Plain => (Color::TRANSPARENT, LIGHT, Color::TRANSPARENT, 9),
            Kind::Primary | Kind::Selected => (
                ORANGE,
                Color::from_rgb(30, 16, 5),
                white_overlay(44),
                if self.kind == Kind::Primary { 12 } else { 8 },
            ),
            Kind::Muted => (
                Color::from_rgb(75, 30, 36),
                Color::from_rgb(255, 216, 218),
                Color::from_rgb(199, 87, 94),
                12,
            ),
            Kind::Glass => (
                Color::from_rgba_unmultiplied(25, 33, 43, 196),
                WHITE,
                LINE,
                12,
            ),
            Kind::Circle => (white_overlay(20), WHITE, white_overlay(78), 60),
            Kind::Normal => (SURFACE, WHITE, white_overlay(40), 10),
        };
        p.rect_filled(r, radius, bg);
        if hot {
            p.rect_filled(r, radius, white_overlay(26));
        }
        if !self.enabled {
            ink = ink.gamma_multiply(0.5);
        }
        outline(p, r, radius, if resp.has_focus() { WARM } else { border });
        let label = p.layout_no_wrap(self.label.into(), bold(self.size), ink);
        let gap = (self.size * 0.52).round();
        let ico = if self.icon.is_empty() {
            0.
        } else if self.kind == Kind::Circle {
            r.width() * 0.49
        } else {
            self.size * 1.25
        };
        let key_width = if self.key.is_empty() {
            0.
        } else {
            if self.key.len() > 1 { 48. } else { 22. }
        };
        let width =
            ico + if self.label.is_empty() {
                0.
            } else {
                label.size().x + if ico > 0. { gap } else { 0. }
            } + if key_width > 0. { gap + key_width } else { 0. };
        let y = r.center().y;
        let mut x = r.center().x - width * 0.5;
        if ico > 0. {
            assets.icon(p, self.icon, pos2(x + ico * 0.5, y), ico, ink);
            x += ico + gap;
        }
        if !self.label.is_empty() {
            let size = label.size();
            p.galley(pos2(x, y - size.y * 0.5), label, ink);
            x += size.x + gap;
        }
        if key_width > 0. {
            let key = area(x, y - 10., key_width, 20.);
            outline(p, key, 4, ink.gamma_multiply(0.36));
            p.text(key.center(), CENTER, self.key, regular(12.), ink);
        }
        let clicked = self.enabled && resp.clicked();
        let resp = if self.enabled {
            resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        } else {
            resp
        };
        if !self.tip.is_empty() {
            resp.on_hover_text(self.tip);
        }
        clicked
    }
}
