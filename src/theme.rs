//! Design system: semantic colour tokens for light, dark and high-contrast,
//! typography (Inter, with Segoe UI as fallback), spacing and radius scales,
//! the outline icon family (Reicon, MIT) and the bundled glass artwork.

use crate::i18n::t;
use eframe::egui::{
    self, pos2, Align2, Color32, ColorImage, CornerRadius, FontFamily, FontId, Margin, Rect, Response, Sense, Shadow,
    Stroke, TextureHandle, TextureOptions, Vec2, WidgetInfo, WidgetType,
};
use serde::{Deserialize, Serialize};
use std::sync::mpsc::Receiver;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ThemeMode {
    /// Follow Windows' own light/dark choice.
    #[default]
    System,
    Light,
    Dark,
}

impl ThemeMode {
    pub const ALL: [ThemeMode; 3] = [ThemeMode::System, ThemeMode::Light, ThemeMode::Dark];

    pub fn label(self) -> &'static str {
        match self {
            ThemeMode::System => t("theme.system"),
            ThemeMode::Light => t("theme.light"),
            ThemeMode::Dark => t("theme.dark"),
        }
    }

    /// Short name shared with the browser extension.
    pub fn code(self) -> &'static str {
        match self {
            ThemeMode::System => "system",
            ThemeMode::Light => "light",
            ThemeMode::Dark => "dark",
        }
    }
}

// ---------------------------------------------------------------- scales

/// Spacing scale (4 px base).
#[allow(dead_code)] // The full token scale is kept even where a step isn't used yet.
pub mod space {
    pub const XS: f32 = 4.0;
    pub const S: f32 = 8.0;
    pub const M: f32 = 12.0;
    pub const L: f32 = 16.0;
    pub const XL: f32 = 20.0;
    pub const XXL: f32 = 24.0;
    pub const XXXL: f32 = 32.0;
}

/// Corner radii.
#[allow(dead_code)] // The full token scale is kept even where a step isn't used yet.
pub mod radius {
    pub const CARD: u8 = 22;
    pub const PANEL: u8 = 18;
    pub const CONTROL: u8 = 12;
    pub const SMALL: u8 = 8;
    pub const PILL: u8 = 255;
}

/// Transition length for hover and selection changes.
pub const TRANSITION: f32 = 0.15;

// ---------------------------------------------------------------- colours

/// Brand colours, the same in both themes.
#[allow(dead_code)] // The full token scale is kept even where a step isn't used yet.
pub mod brand {
    use eframe::egui::Color32;
    pub const ELECTRIC: Color32 = Color32::from_rgb(0x25, 0x3B, 0xFF);
    pub const DEEP: Color32 = Color32::from_rgb(0x14, 0x20, 0xD8);
    pub const CYAN: Color32 = Color32::from_rgb(0x22, 0xDF, 0xFF);
    pub const VIOLET: Color32 = Color32::from_rgb(0x97, 0x4C, 0xFF);
}

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub dark: bool,
    pub high_contrast: bool,
    /// Window background.
    pub bg: Color32,
    pub sidebar: Color32,
    /// Cards and dialogs.
    pub surface: Color32,
    /// Raised controls (inputs, inactive pills, icon buttons).
    pub surface_hi: Color32,
    pub hover: Color32,
    pub pressed: Color32,
    pub border: Color32,
    pub divider: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub faint: Color32,
    /// Primary action fill.
    pub accent: Color32,
    pub accent_hover: Color32,
    /// Accent used for text and icons on neutral surfaces (contrast-checked).
    pub accent_text: Color32,
    /// Selected navigation background.
    pub accent_soft: Color32,
    pub on_accent: Color32,
    pub focus: Color32,
    pub success: Color32,
    pub success_bg: Color32,
    pub success_fill: Color32,
    pub warning: Color32,
    pub warning_bg: Color32,
    pub danger: Color32,
    pub danger_bg: Color32,
    pub info: Color32,
    pub info_bg: Color32,
    pub neutral: Color32,
    pub neutral_bg: Color32,
    /// Empty part of progress bars and switches.
    pub track: Color32,
    pub shadow: Color32,
}

const fn hex(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

pub fn palette_with(dark: bool, high_contrast: bool) -> Palette {
    let mut p = if dark {
        Palette {
            dark,
            high_contrast,
            bg: hex(0x09090D),
            sidebar: hex(0x0D0D13),
            surface: hex(0x17171F),
            surface_hi: hex(0x20202A),
            hover: hex(0x262631),
            pressed: hex(0x2E2E3B),
            border: hex(0x32323E),
            divider: hex(0x272731),
            text: hex(0xF5F5FA),
            muted: hex(0xACADBD),
            faint: hex(0x7D7E90),
            accent: brand::ELECTRIC,
            accent_hover: hex(0x3B4FFF),
            accent_text: hex(0x9AA6FF),
            accent_soft: hex(0x292655),
            on_accent: Color32::WHITE,
            focus: hex(0x8C9BFF),
            success: hex(0x5BE39A),
            success_bg: hex(0x123C29),
            success_fill: hex(0x34D67A),
            warning: hex(0xFFC766),
            warning_bg: hex(0x3B2A0C),
            danger: hex(0xFF7F7F),
            danger_bg: hex(0x4A171C),
            info: hex(0xAAB4FF),
            info_bg: hex(0x1E2263),
            neutral: hex(0xC9CAD8),
            neutral_bg: hex(0x272733),
            track: hex(0x272732),
            shadow: Color32::from_black_alpha(110),
        }
    } else {
        Palette {
            dark,
            high_contrast,
            bg: hex(0xF3F4FA),
            sidebar: hex(0xF4F5FA),
            surface: Color32::WHITE,
            surface_hi: Color32::WHITE,
            hover: hex(0xEDEFF7),
            pressed: hex(0xE3E6F2),
            border: hex(0xE2E4ED),
            divider: hex(0xECEDF3),
            text: hex(0x111218),
            muted: hex(0x5F6374),
            faint: hex(0x878B9C),
            accent: brand::ELECTRIC,
            accent_hover: hex(0x1F33F0),
            accent_text: hex(0x1B2FE0),
            accent_soft: hex(0xE0E3FF),
            on_accent: Color32::WHITE,
            focus: brand::ELECTRIC,
            success: hex(0x0B6B37),
            success_bg: hex(0xD7F8E3),
            success_fill: hex(0x3ACB6C),
            warning: hex(0x8A4B00),
            warning_bg: hex(0xFFEFCF),
            danger: hex(0xB42323),
            danger_bg: hex(0xFFE2E2),
            info: hex(0x1B2FE0),
            info_bg: hex(0xE3E6FF),
            neutral: hex(0x464B5C),
            neutral_bg: hex(0xEDEFF5),
            track: hex(0xE9EBF3),
            shadow: Color32::from_black_alpha(20),
        }
    };
    if high_contrast {
        // Windows high-contrast: drop subtle tints, keep strong text and edges.
        let (fg, bg) = if dark { (Color32::WHITE, Color32::BLACK) } else { (Color32::BLACK, Color32::WHITE) };
        p.bg = bg;
        p.sidebar = bg;
        p.surface = bg;
        p.surface_hi = bg;
        p.text = fg;
        p.muted = fg;
        p.faint = fg;
        p.border = fg;
        p.divider = fg.gamma_multiply(0.6);
        p.accent_text = if dark { hex(0xFFFF00) } else { hex(0x0000CC) };
        p.focus = p.accent_text;
        p.success = fg;
        p.warning = fg;
        p.danger = fg;
        p.info = fg;
        p.neutral = fg;
        p.shadow = Color32::TRANSPARENT;
    }
    p
}

/// Is the app dark right now, given the person's choice and the system's.
pub fn is_dark(mode: ThemeMode, ctx: &egui::Context) -> bool {
    match mode {
        ThemeMode::Dark => true,
        ThemeMode::Light => false,
        ThemeMode::System => ctx.system_theme().map(|t| t == egui::Theme::Dark).unwrap_or(false),
    }
}

/// Status colours: (text/icon, badge background).
#[derive(Clone, Copy)]
pub enum Tone {
    Success,
    Warning,
    Danger,
    Info,
    Neutral,
}

impl Palette {
    pub fn tone(&self, tone: Tone) -> (Color32, Color32) {
        match tone {
            Tone::Success => (self.success, self.success_bg),
            Tone::Warning => (self.warning, self.warning_bg),
            Tone::Danger => (self.danger, self.danger_bg),
            Tone::Info => (self.info, self.info_bg),
            Tone::Neutral => (self.neutral, self.neutral_bg),
        }
    }
}

pub fn apply(ctx: &egui::Context, p: &Palette, reduced_motion: bool) {
    let dark = p.dark;
    let mut v = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    v.panel_fill = p.bg;
    v.window_fill = p.surface;
    v.extreme_bg_color = if dark { hex(0x101017) } else { hex(0xF7F8FC) };
    v.faint_bg_color = p.surface_hi;
    v.code_bg_color = p.surface_hi;
    v.hyperlink_color = p.accent_text;
    v.selection.bg_fill = p.accent.gamma_multiply(if dark { 0.55 } else { 0.25 });
    v.selection.stroke = Stroke::new(1.5_f32, p.focus);
    v.window_stroke = Stroke::new(1.0_f32, p.border);
    v.window_corner_radius = CornerRadius::same(radius::CARD);
    v.menu_corner_radius = CornerRadius::same(14);
    v.window_shadow = Shadow { offset: [0, 18], blur: 48, spread: 0, color: p.shadow.gamma_multiply(if dark { 1.0 } else { 2.2 }) };
    v.popup_shadow = Shadow { offset: [0, 8], blur: 24, spread: 0, color: p.shadow.gamma_multiply(if dark { 1.0 } else { 2.0 }) };
    v.override_text_color = Some(p.text);
    v.striped = false;
    v.indent_has_left_vline = false;
    v.collapsing_header_frame = false;
    v.handle_shape = egui::style::HandleShape::Circle;
    v.slider_trailing_fill = true;
    v.text_cursor.stroke = Stroke::new(2.0_f32, p.accent_text);
    v.error_fg_color = p.danger;
    v.warn_fg_color = p.warning;

    let r = CornerRadius::same(radius::CONTROL);
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = p.surface;
    w.noninteractive.weak_bg_fill = p.surface;
    // Also the panel divider line and separators.
    w.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.divider);
    w.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.text);
    w.noninteractive.corner_radius = r;
    w.inactive.bg_fill = p.track;
    w.inactive.weak_bg_fill = p.surface_hi;
    w.inactive.bg_stroke = Stroke::new(1.0_f32, p.border);
    w.inactive.fg_stroke = Stroke::new(1.5_f32, p.text);
    w.inactive.corner_radius = r;
    w.inactive.expansion = 0.0;
    w.hovered.bg_fill = p.pressed;
    w.hovered.weak_bg_fill = p.hover;
    w.hovered.bg_stroke = Stroke::new(1.0_f32, p.border);
    w.hovered.fg_stroke = Stroke::new(1.5_f32, p.text);
    w.hovered.corner_radius = r;
    w.hovered.expansion = 0.0;
    // "Active" is also how egui draws keyboard focus: a clear ring.
    w.active.bg_fill = p.accent;
    w.active.weak_bg_fill = p.pressed;
    w.active.bg_stroke = Stroke::new(2.0_f32, p.focus);
    w.active.fg_stroke = Stroke::new(1.5_f32, p.text);
    w.active.corner_radius = r;
    w.active.expansion = 0.0;
    w.open = w.hovered;
    w.open.bg_stroke = Stroke::new(1.0_f32, p.focus);
    ctx.set_visuals(v);

    ctx.style_mut(|s| {
        s.spacing.item_spacing = Vec2::new(space::S, space::S);
        s.spacing.button_padding = Vec2::new(14.0, 8.0);
        s.spacing.interact_size = Vec2::new(40.0, 34.0);
        s.spacing.window_margin = Margin::same(24);
        s.spacing.menu_margin = Margin::same(8);
        s.spacing.combo_width = 120.0;
        s.spacing.icon_width = 18.0;
        s.spacing.icon_width_inner = 10.0;
        s.spacing.icon_spacing = 8.0;
        s.spacing.scroll = egui::style::ScrollStyle::thin();
        s.animation_time = if reduced_motion { 0.0 } else { TRANSITION };
        s.text_styles.insert(egui::TextStyle::Body, FontId::new(15.0, FontFamily::Proportional));
        s.text_styles.insert(egui::TextStyle::Button, FontId::new(15.0, FontFamily::Name("medium".into())));
        s.text_styles.insert(egui::TextStyle::Small, FontId::new(13.0, FontFamily::Proportional));
        s.text_styles.insert(egui::TextStyle::Monospace, FontId::new(13.0, FontFamily::Monospace));
        s.text_styles.insert(egui::TextStyle::Heading, semibold(22.0));
    });
}

// ---------------------------------------------------------------- typography

pub const INTER_REGULAR: &[u8] = include_bytes!("../assets/fonts/Inter-Regular.ttf");
pub const INTER_MEDIUM: &[u8] = include_bytes!("../assets/fonts/Inter-Medium.ttf");
pub const INTER_SEMIBOLD: &[u8] = include_bytes!("../assets/fonts/Inter-SemiBold.ttf");
pub const INTER_BOLD: &[u8] = include_bytes!("../assets/fonts/Inter-Bold.ttf");

/// Inter (bundled, SIL OFL) for all text; Segoe UI and egui's own fonts stay
/// behind it for any symbol Inter lacks.
pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let fallback: Vec<String> = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let mut add = |name: &str, bytes: &'static [u8]| {
        fonts.font_data.insert(name.into(), egui::FontData::from_static(bytes).into());
    };
    add("inter", INTER_REGULAR);
    add("inter-medium", INTER_MEDIUM);
    add("inter-semibold", INTER_SEMIBOLD);
    add("inter-bold", INTER_BOLD);
    let mut system = vec![];
    if let Ok(b) = std::fs::read("C:\\Windows\\Fonts\\segoeui.ttf") {
        fonts.font_data.insert("segoe".into(), egui::FontData::from_owned(b).into());
        system.push("segoe".to_string());
    }
    let chain = |first: &str| {
        let mut v = vec![first.to_string()];
        v.extend(system.iter().cloned());
        v.extend(fallback.iter().cloned());
        v
    };
    fonts.families.insert(FontFamily::Proportional, chain("inter"));
    fonts.families.insert(FontFamily::Name("medium".into()), chain("inter-medium"));
    fonts.families.insert(FontFamily::Name("semibold".into()), chain("inter-semibold"));
    fonts.families.insert(FontFamily::Name("bold".into()), chain("inter-bold"));
    ctx.set_fonts(fonts);
}

pub fn regular(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}
pub fn medium(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("medium".into()))
}
pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}
pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

// ---------------------------------------------------------------- icons

/// An outline icon by name. Reicon (https://reicon.dev, MIT) plus a few
/// drawn in the same 1.5-stroke style for this design.
pub fn icon(name: &str) -> egui::ImageSource<'static> {
    macro_rules! icons {
        ($($n:literal),* $(,)?) => {
            match name {
                $($n => egui::include_image!(concat!("../assets/icons/", $n, ".svg")),)*
                _ => egui::include_image!("../assets/icons/file.svg"),
            }
        };
    }
    icons!(
        "download", "download2", "add-circle", "play", "pause", "stop", "trash", "check-read", "settings",
        "alarm-clock", "play-circle", "stop-circle", "search-normal", "sun", "moon", "globe", "folder",
        "folder-open", "file", "file-zip", "document-text", "music-note", "package", "video",
        "arrow-down-circle", "check-circle", "playlist", "link", "copy", "refresh", "help-circle",
        "info-circle", "alert-triangle", "x", "chrome", "video-play", "x-circle", "clock", "cloud-download",
        "play-filled", "download-square-filled", "plus", "more-horizontal", "menu", "layers", "grid",
        "circle-dashed", "list", "columns", "arrow-down", "tray-download", "video-square", "retry",
        "pause-outline", "play-outline", "sort", "filter-lines", "folder-outline", "link-outline", "undo",
        "language", "heart", "code",
    )
}

/// An icon drawn in a colour at a size.
pub fn icon_image(name: &str, size: f32, color: Color32) -> egui::Image<'static> {
    egui::Image::new(icon(name)).fit_to_exact_size(Vec2::splat(size)).tint(color)
}

pub fn paint_icon(ui: &egui::Ui, name: &str, rect: Rect, color: Color32) {
    icon_image(name, rect.width(), color).paint_at(ui, rect);
}

// ---------------------------------------------------------------- artwork

pub const LOGO_256: &[u8] = include_bytes!("../assets/brand/logo-256.png");
const LOGO_128: &[u8] = include_bytes!("../assets/brand/logo-128.png");
const HERO: &[u8] = include_bytes!("../assets/brand/hero.jpg");
const RIBBON_BLUE: &[u8] = include_bytes!("../assets/brand/ribbon-blue.png");
const RIBBON_MINT: &[u8] = include_bytes!("../assets/brand/ribbon-mint.png");
const CLOUD_MINT: &[u8] = include_bytes!("../assets/brand/cloud-mint.png");
const RIBBON_BLUE_SOLID: &[u8] = include_bytes!("../assets/brand/ribbon-blue-solid.png");
const RIBBON_MINT_SOLID: &[u8] = include_bytes!("../assets/brand/ribbon-mint-solid.png");
const CLOUD_MINT_SOLID: &[u8] = include_bytes!("../assets/brand/cloud-mint-solid.png");

pub fn window_icon() -> Option<egui::IconData> {
    eframe::icon_data::from_png_bytes(LOGO_256).ok()
}

/// The bundled glass artwork as GPU textures. Decoding happens on a helper
/// thread so the window opens at once; until a picture is ready, a plain
/// brand-coloured shape stands in for it.
pub struct Art {
    pub logo: Option<TextureHandle>,
    pub hero: Option<TextureHandle>,
    pub ribbon_blue: Option<TextureHandle>,
    pub ribbon_mint: Option<TextureHandle>,
    pub cloud: Option<TextureHandle>,
    /// Solid versions of the ribbons for dark cards.
    pub ribbon_blue_solid: Option<TextureHandle>,
    pub ribbon_mint_solid: Option<TextureHandle>,
    pub cloud_solid: Option<TextureHandle>,
    rx: Option<Receiver<(usize, ColorImage)>>,
}

impl Art {
    pub fn start(ctx: &egui::Context) -> Art {
        let (tx, rx) = std::sync::mpsc::channel();
        let ctx2 = ctx.clone();
        std::thread::spawn(move || {
            for (i, bytes) in [LOGO_128, HERO, RIBBON_BLUE, RIBBON_MINT, CLOUD_MINT, RIBBON_BLUE_SOLID, RIBBON_MINT_SOLID, CLOUD_MINT_SOLID].into_iter().enumerate() {
                if let Ok(img) = image::load_from_memory(bytes) {
                    let rgba = img.to_rgba8();
                    let size = [rgba.width() as usize, rgba.height() as usize];
                    let ci = ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
                    if tx.send((i, ci)).is_err() {
                        return;
                    }
                    ctx2.request_repaint();
                }
            }
        });
        Art { logo: None, hero: None, ribbon_blue: None, ribbon_mint: None, cloud: None, ribbon_blue_solid: None, ribbon_mint_solid: None, cloud_solid: None, rx: Some(rx) }
    }

    /// Uploads the pictures decoded so far.
    pub fn poll(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.rx else { return };
        let opts = TextureOptions {
            magnification: egui::TextureFilter::Linear,
            minification: egui::TextureFilter::Linear,
            wrap_mode: egui::TextureWrapMode::ClampToEdge,
            mipmap_mode: Some(egui::TextureFilter::Linear),
        };
        while let Ok((i, img)) = rx.try_recv() {
            let names = ["logo", "hero", "ribbon-blue", "ribbon-mint", "cloud", "ribbon-blue-solid", "ribbon-mint-solid", "cloud-solid"];
            let tex = ctx.load_texture(names[i], img, opts);
            match i {
                0 => self.logo = Some(tex),
                1 => self.hero = Some(tex),
                2 => self.ribbon_blue = Some(tex),
                3 => self.ribbon_mint = Some(tex),
                4 => self.cloud = Some(tex),
                5 => self.ribbon_blue_solid = Some(tex),
                6 => self.ribbon_mint_solid = Some(tex),
                _ => self.cloud_solid = Some(tex),
            }
        }
    }

    pub fn ready(&self) -> bool {
        self.logo.is_some() && self.hero.is_some() && self.ribbon_blue.is_some() && self.ribbon_mint.is_some() && self.cloud.is_some()
            && self.ribbon_blue_solid.is_some() && self.ribbon_mint_solid.is_some() && self.cloud_solid.is_some()
    }
}

/// Paints a texture so it covers `rect` without stretching; `anchor` picks the
/// part of the picture that stays visible when the shapes differ.
pub fn paint_cover(painter: &egui::Painter, tex: &TextureHandle, rect: Rect, corner: CornerRadius, anchor: Align2) {
    let [tw, th] = tex.size();
    let (tw, th) = (tw as f32, th as f32);
    let scale = (rect.width() / tw).max(rect.height() / th);
    let (uw, uh) = (rect.width() / (tw * scale), rect.height() / (th * scale));
    let ux = match anchor.x() {
        egui::Align::Min => 0.0,
        egui::Align::Center => (1.0 - uw) / 2.0,
        egui::Align::Max => 1.0 - uw,
    };
    let uy = match anchor.y() {
        egui::Align::Min => 0.0,
        egui::Align::Center => (1.0 - uh) / 2.0,
        egui::Align::Max => 1.0 - uh,
    };
    let uv = Rect::from_min_size(pos2(ux, uy), Vec2::new(uw, uh));
    painter.add(egui::epaint::RectShape::filled(rect, corner, Color32::WHITE).with_texture(tex.id(), uv));
}

/// Paints a texture inside `rect` keeping its proportions, touching the
/// `anchor` side(s). Returns where it went.
pub fn paint_contain(painter: &egui::Painter, tex: &TextureHandle, rect: Rect, corner: CornerRadius, anchor: Align2, tint: Color32) -> Rect {
    let [tw, th] = tex.size();
    let aspect = tw as f32 / th as f32;
    let size = if rect.width() / rect.height() > aspect {
        Vec2::new(rect.height() * aspect, rect.height())
    } else {
        Vec2::new(rect.width(), rect.width() / aspect)
    };
    let r = anchor.align_size_within_rect(size, rect);
    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    painter.add(egui::epaint::RectShape::filled(r, corner, tint).with_texture(tex.id(), uv));
    r
}

/// A horizontal gradient in a rounded rectangle (used behind the hero picture
/// while it loads, and for the brand tile when the logo isn't ready yet).
pub fn paint_brand_gradient(painter: &egui::Painter, rect: Rect, corner: u8) {
    painter.rect_filled(rect, corner, brand::DEEP);
    let inner = rect.shrink(corner as f32 * 0.3);
    let mut mesh = egui::Mesh::default();
    let c0 = brand::DEEP;
    let c1 = brand::ELECTRIC;
    mesh.colored_vertex(inner.left_top(), c0);
    mesh.colored_vertex(inner.right_top(), c1);
    mesh.colored_vertex(inner.right_bottom(), c1);
    mesh.colored_vertex(inner.left_bottom(), c0);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(mesh);
}

// ---------------------------------------------------------------- widgets

/// Smoothly animated 0..1 value for hover/selection highlights.
pub fn anim(ui: &egui::Ui, id: egui::Id, on: bool) -> f32 {
    ui.ctx().animate_bool_with_time(id, on, ui.style().animation_time)
}

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    a.lerp_to_gamma(b, t.clamp(0.0, 1.0))
}

/// Draws the keyboard focus ring around a control.
pub fn focus_ring(ui: &egui::Ui, p: &Palette, resp: &Response, corner: impl Into<CornerRadius>) {
    if resp.has_focus() {
        ui.painter().rect_stroke(resp.rect.expand(2.5), corner, Stroke::new(2.0_f32, p.focus), egui::StrokeKind::Outside);
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum ButtonKind {
    /// Electric-blue fill, white text.
    Primary,
    /// Neutral surface with a subtle border.
    Secondary,
    /// White pill with dark text (on the blue hero).
    OnBrand,
    /// Red fill for destructive confirmation.
    Danger,
    /// Text only, no frame until hovered.
    Ghost,
}

/// The app's button: rounded, with an optional leading icon, a hover
/// transition, a focus ring and an accessible name.
pub fn button(ui: &mut egui::Ui, p: &Palette, kind: ButtonKind, icon_name: Option<&str>, label: &str, enabled: bool) -> Response {
    button_sized(ui, p, kind, icon_name, label, enabled, 40.0, radius::CONTROL)
}

#[allow(clippy::too_many_arguments)]
pub fn button_sized(
    ui: &mut egui::Ui,
    p: &Palette,
    kind: ButtonKind,
    icon_name: Option<&str>,
    label: &str,
    enabled: bool,
    height: f32,
    corner: u8,
) -> Response {
    let font = medium(if height >= 44.0 { 16.0 } else { 15.0 });
    let galley = ui.painter().layout_no_wrap(label.to_string(), font, Color32::PLACEHOLDER);
    let icon_size = if height >= 44.0 { 20.0 } else { 18.0 };
    let pad = if height >= 44.0 { 20.0 } else { 16.0 };
    let icon_w = if icon_name.is_some() { icon_size + 8.0 } else { 0.0 };
    let width = (pad * 2.0 + icon_w + galley.size().x).max(height);
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, height), sense);
    let hov = anim(ui, resp.id.with("hov"), enabled && resp.hovered());
    let down = enabled && resp.is_pointer_button_down_on();
    let (fill, stroke, fg) = match kind {
        ButtonKind::Primary => (mix(p.accent, p.accent_hover, hov), Stroke::NONE, p.on_accent),
        ButtonKind::Danger => (mix(p.danger_bg, p.danger, 0.85 + 0.15 * hov), Stroke::NONE, Color32::WHITE),
        ButtonKind::OnBrand => (mix(Color32::WHITE, Color32::from_rgb(232, 236, 255), hov), Stroke::NONE, hex(0x111218)),
        ButtonKind::Secondary => (mix(p.surface_hi, p.hover, hov), Stroke::new(1.0_f32, p.border), p.text),
        ButtonKind::Ghost => (mix(Color32::TRANSPARENT, p.hover, hov), Stroke::NONE, p.text),
    };
    let fill = if down { mix(fill, p.pressed, 0.4) } else { fill };
    let (fill, fg) = if enabled { (fill, fg) } else { (fill.gamma_multiply(0.5), fg.gamma_multiply(0.45)) };
    let fill = if p.high_contrast && kind != ButtonKind::Primary { p.surface } else { fill };
    let stroke = if p.high_contrast { Stroke::new(1.5_f32, p.text) } else { stroke };
    ui.painter().rect(rect, corner, fill, stroke, egui::StrokeKind::Inside);
    let mut x = rect.center().x - (icon_w + galley.size().x) / 2.0;
    if let Some(n) = icon_name {
        paint_icon(ui, n, Rect::from_center_size(pos2(x + icon_size / 2.0, rect.center().y), Vec2::splat(icon_size)), fg);
        x += icon_w;
    }
    ui.painter().galley(pos2(x, rect.center().y - galley.size().y / 2.0), galley, fg);
    focus_ring(ui, p, &resp, corner);
    let label_owned = label.to_string();
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, &label_owned));
    if enabled {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    }
}

/// A round or rounded-square button with only an icon. `tip` is both the
/// tooltip and the accessible name.
pub fn icon_button(ui: &mut egui::Ui, p: &Palette, icon_name: &str, tip: &str, side: f32, framed: bool, enabled: bool) -> Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(side), sense);
    let hov = anim(ui, resp.id.with("hov"), enabled && resp.hovered());
    let corner = (side / 2.0).min(255.0) as u8;
    let base = if framed { p.surface_hi } else { Color32::TRANSPARENT };
    let fill = mix(base, p.hover, hov);
    let stroke = if framed || p.high_contrast { Stroke::new(1.0_f32, p.border) } else { Stroke::NONE };
    ui.painter().rect(rect, corner, fill, stroke, egui::StrokeKind::Inside);
    let col = if enabled { p.text } else { p.faint.gamma_multiply(0.6) };
    paint_icon(ui, icon_name, Rect::from_center_size(rect.center(), Vec2::splat((side * 0.5).min(22.0))), col);
    focus_ring(ui, p, &resp, corner);
    let tip_owned = tip.to_string();
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, &tip_owned));
    let resp = resp.on_hover_text(tip);
    if enabled {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    }
}

/// An on/off switch. Returns true when it was flipped.
pub fn switch(ui: &mut egui::Ui, p: &Palette, on: &mut bool, label: &str) -> Response {
    let size = Vec2::new(46.0, 26.0);
    let (rect, mut resp) = ui.allocate_exact_size(size, Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let k = anim(ui, resp.id.with("on"), *on);
    let hov = resp.hovered();
    let track = mix(p.track, p.accent, k);
    let track = if hov && !*on { mix(track, p.pressed, 0.5) } else { track };
    ui.painter().rect(rect, 13, track, if p.high_contrast { Stroke::new(1.5_f32, p.text) } else { Stroke::NONE }, egui::StrokeKind::Inside);
    let r = 10.0;
    let cx = egui::lerp((rect.left() + 3.0 + r)..=(rect.right() - 3.0 - r), k);
    ui.painter().circle_filled(pos2(cx, rect.center().y) + Vec2::new(0.0, 1.0), r, Color32::from_black_alpha(30));
    ui.painter().circle_filled(pos2(cx, rect.center().y), r, Color32::WHITE);
    focus_ring(ui, p, &resp, 13);
    let label_owned = label.to_string();
    let state = *on;
    resp.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, true, state, &label_owned));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A filter pill: electric blue when selected, neutral otherwise.
pub fn pill(ui: &mut egui::Ui, p: &Palette, selected: bool, label: &str, height: f32) -> Response {
    let font = medium(15.5);
    let galley = ui.painter().layout_no_wrap(label.to_string(), font, Color32::PLACEHOLDER);
    let size = Vec2::new(galley.size().x + 2.0 * 26.0, height);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let hov = anim(ui, resp.id.with("hov"), resp.hovered());
    let sel = anim(ui, resp.id.with("sel"), selected);
    let base = mix(p.surface_hi, p.hover, hov);
    let fill = mix(base, p.accent, sel);
    let stroke = if p.high_contrast { Stroke::new(1.5_f32, p.text) } else { Stroke::new(1.0_f32, mix(p.border, p.accent, sel)) };
    let fg = mix(p.text, p.on_accent, sel);
    let corner = (height / 2.0) as u8;
    ui.painter().rect(rect, corner, if p.high_contrast && !selected { p.surface } else { fill }, stroke, egui::StrokeKind::Inside);
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, fg);
    if p.high_contrast && selected {
        ui.painter().rect_stroke(rect.shrink(3.0), corner, Stroke::new(2.0_f32, p.on_accent), egui::StrokeKind::Inside);
    }
    focus_ring(ui, p, &resp, corner);
    let label_owned = label.to_string();
    resp.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, selected, &label_owned));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A rounded card frame.
pub fn card(p: &Palette) -> egui::Frame {
    egui::Frame::new()
        .fill(p.surface)
        .stroke(Stroke::new(1.0_f32, p.border))
        .corner_radius(radius::CARD)
        .shadow(Shadow { offset: [0, 2], blur: 10, spread: 0, color: if p.dark { Color32::TRANSPARENT } else { Color32::from_black_alpha(6) } })
}

/// Heading style used in dialogs.
pub fn dialog_title(ui: &mut egui::Ui, p: &Palette, title: &str, subtitle: Option<&str>) {
    ui.label(egui::RichText::new(title).font(semibold(22.0)).color(p.text));
    if let Some(s) = subtitle {
        ui.add_space(2.0);
        ui.label(egui::RichText::new(s).font(regular(14.5)).color(p.muted));
    }
    ui.add_space(space::L);
}

/// A themed modal dialog window: no title bar of its own (the title is drawn
/// inside, larger), with a close button.
pub fn dialog<R>(
    ctx: &egui::Context,
    p: &Palette,
    id: &str,
    width: f32,
    open: &mut bool,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> Option<R> {
    // Dim what's behind so the dialog reads as modal.
    let screen = ctx.screen_rect();
    egui::Area::new(egui::Id::new((id, "scrim")))
        .order(egui::Order::Middle)
        .fixed_pos(screen.min)
        .interactable(true)
        .show(ctx, |ui| {
            let (_, r) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter().rect_filled(screen, 0, Color32::from_black_alpha(if p.dark { 140 } else { 70 }));
            r
        });
    let mut close = false;
    let out = egui::Window::new(id)
        .id(egui::Id::new(id))
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        // Grows with its contents; the inner scroll area caps the height.
        .auto_sized()
        .order(egui::Order::Foreground)
        .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
        .frame(
            egui::Frame::window(&ctx.style())
                .fill(p.surface)
                .stroke(Stroke::new(1.0_f32, p.border))
                .corner_radius(radius::CARD)
                .inner_margin(Margin::same(28)),
        )
        .show(ctx, |ui| {
            let max_w = (screen.width() - 48.0).max(280.0);
            ui.set_width(width.min(max_w));
            // Close button in the corner (outside the normal layout flow).
            let r = ui.max_rect();
            let btn = Rect::from_min_size(pos2(r.right() - 32.0, r.top() - 8.0), Vec2::splat(36.0));
            let resp = ui.interact(btn, egui::Id::new((id, "close")), Sense::click());
            let hov = anim(ui, resp.id.with("hov"), resp.hovered());
            ui.painter().rect_filled(btn, 18, mix(Color32::TRANSPARENT, p.hover, hov));
            paint_icon(ui, "x", Rect::from_center_size(btn.center(), Vec2::splat(18.0)), p.muted);
            focus_ring(ui, p, &resp, 18);
            resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, t("common.close")));
            if resp.on_hover_text(t("common.close")).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                close = true;
            }
            let max_h = (screen.height() - 120.0).max(200.0);
            egui::ScrollArea::vertical().max_height(max_h).auto_shrink([false, true]).show(ui, add_contents).inner
        });
    if close || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        *open = false;
    }
    out.and_then(|o| o.inner)
}

// ---------------------------------------------------------------- Windows settings

/// Windows "high contrast" accessibility mode.
pub fn system_high_contrast() -> bool {
    #[cfg(windows)]
    {
        #[repr(C)]
        struct HighContrastW {
            cb_size: u32,
            flags: u32,
            scheme: *mut u16,
        }
        extern "system" {
            fn SystemParametersInfoW(action: u32, param: u32, pv: *mut core::ffi::c_void, win_ini: u32) -> i32;
        }
        const SPI_GETHIGHCONTRAST: u32 = 0x0042;
        const HCF_HIGHCONTRASTON: u32 = 0x1;
        let mut hc = HighContrastW { cb_size: std::mem::size_of::<HighContrastW>() as u32, flags: 0, scheme: std::ptr::null_mut() };
        // SAFETY: documented call with a correctly sized, initialised struct.
        let ok = unsafe { SystemParametersInfoW(SPI_GETHIGHCONTRAST, hc.cb_size, &mut hc as *mut _ as *mut _, 0) };
        ok != 0 && hc.flags & HCF_HIGHCONTRASTON != 0
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Windows "Show animations" turned off (reduced motion).
pub fn system_reduced_motion() -> bool {
    #[cfg(windows)]
    {
        extern "system" {
            fn SystemParametersInfoW(action: u32, param: u32, pv: *mut core::ffi::c_void, win_ini: u32) -> i32;
        }
        const SPI_GETCLIENTAREAANIMATION: u32 = 0x1042;
        let mut on: i32 = 1;
        // SAFETY: SPI_GETCLIENTAREAANIMATION writes one BOOL.
        let ok = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, &mut on as *mut _ as *mut _, 0) };
        ok != 0 && on == 0
    }
    #[cfg(not(windows))]
    {
        false
    }
}
