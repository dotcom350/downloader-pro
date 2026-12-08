//! Frosted background behind dialogs: a blurred picture of the window.
//!
//! egui can't blur what it has drawn, so when a dialog opens the window is
//! photographed once without the dialog (for that one frame the dialog is
//! moved out of sight), the picture is blurred on the CPU (made smaller, then
//! three box blurs, which together look like a Gaussian blur) and drawn behind
//! the dialog with a tint of the theme. The picture is kept while any dialog
//! stays open and taken again if the window changes size.

use eframe::egui::{self, emath::TSTransform, Color32, ColorImage, Context, Id, LayerId, Order, Rect, TextureHandle, TextureOptions};
use std::sync::atomic::{AtomicBool, Ordering};

static ENABLED: AtomicBool = AtomicBool::new(true);

/// Settings → General → "Blur what's behind windows".
pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
}

/// Marks our screenshots (the docs screenshot mode takes its own).
struct Marker;

#[derive(Clone, Default)]
struct State {
    picture: Option<TextureHandle>,
    size: egui::Vec2,
    asked: bool,
    /// Last pass in which a dialog was drawn, and in which the picture was.
    used_at: Option<u64>,
    painted_at: Option<u64>,
}

fn state_id() -> Id {
    Id::new("dialog-backdrop")
}

/// Is this screenshot event one of ours?
pub fn is_ours(user_data: &egui::UserData) -> bool {
    user_data.data.as_ref().is_some_and(|d| d.is::<Marker>())
}

/// Paints what goes behind a dialog (`window` is its id). Returns false for
/// the one frame in which the window is photographed: the dialog is moved out
/// of sight then, and nothing is painted.
pub fn paint(ctx: &Context, painter: &egui::Painter, screen: Rect, dark: bool, window: Id) -> bool {
    let pass = ctx.cumulative_pass_nr();
    let mut st: State = ctx.data(|d| d.get_temp(state_id())).unwrap_or_default();
    // A picture from an earlier dialog, or of another window size, is stale.
    if st.used_at.is_none_or(|u| u + 1 < pass) || st.size != screen.size() {
        st = State { size: screen.size(), ..Default::default() };
    }
    st.used_at = Some(pass);
    let shot = ctx.input(|i| {
        i.raw.events.iter().find_map(|e| match e {
            egui::Event::Screenshot { image, user_data, .. } if is_ours(user_data) => Some(image.clone()),
            _ => None,
        })
    });
    if let Some(img) = shot {
        st.picture = Some(ctx.load_texture("dialog-backdrop", blurred(&img), TextureOptions::LINEAR));
    }
    let dim = Color32::from_black_alpha(if dark { 140 } else { 70 });
    let mut shown = true;
    if !ENABLED.load(Ordering::Relaxed) {
        painter.rect_filled(screen, 0, dim);
    } else if let Some(pic) = &st.picture {
        // Only the first dialog of a frame draws the picture; one opened on
        // top of another just dims a little more.
        if st.painted_at != Some(pass) {
            st.painted_at = Some(pass);
            let uv = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
            painter.image(pic.id(), screen, uv, Color32::WHITE);
            painter.rect_filled(screen, 0, if dark { Color32::from_black_alpha(95) } else { Color32::from_rgba_premultiplied(18, 18, 24, 60) });
        } else {
            painter.rect_filled(screen, 0, Color32::from_black_alpha(60));
        }
    } else if !st.asked {
        st.asked = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(Marker)));
        ctx.request_repaint();
        shown = false;
    } else {
        // Waiting for the picture (a frame or two).
        painter.rect_filled(screen, 0, dim);
    }
    let layer = LayerId::new(Order::Foreground, window);
    let away = if shown { TSTransform::IDENTITY } else { TSTransform::from_translation(egui::vec2(0.0, screen.height() * 4.0 + 10_000.0)) };
    ctx.set_transform_layer(layer, away);
    ctx.data_mut(|d| d.insert_temp(state_id(), st));
    shown
}

/// A small, blurred copy of the picture (drawn stretched, with smoothing).
pub fn blurred(img: &ColorImage) -> ColorImage {
    let [w, h] = img.size;
    if w == 0 || h == 0 {
        return ColorImage::new([1, 1], Color32::BLACK);
    }
    // About 400 pixels wide: plenty for something this blurred, and fast.
    let f = (w.max(h) / 400).max(1);
    let (sw, sh) = (w.div_ceil(f), h.div_ceil(f));
    let mut px = vec![[0u32; 4]; sw * sh];
    let mut count = vec![0u32; sw * sh];
    for y in 0..h {
        let row = (y / f) * sw;
        for x in 0..w {
            let c = img.pixels[y * w + x].to_array();
            let i = row + x / f;
            for k in 0..4 {
                px[i][k] += c[k] as u32;
            }
            count[i] += 1;
        }
    }
    let mut cur: Vec<[f32; 4]> = px.iter().zip(&count).map(|(p, &n)| p.map(|v| v as f32 / n.max(1) as f32)).collect();
    let r = 4usize;
    for _ in 0..3 {
        cur = box_pass(&cur, sw, sh, r, true);
        cur = box_pass(&cur, sw, sh, r, false);
    }
    let pixels = cur.iter().map(|p| Color32::from_rgba_premultiplied(p[0] as u8, p[1] as u8, p[2] as u8, 255)).collect();
    ColorImage { size: [sw, sh], pixels }
}

/// One box blur along rows (or columns), edges repeated.
fn box_pass(src: &[[f32; 4]], w: usize, h: usize, r: usize, rows: bool) -> Vec<[f32; 4]> {
    let mut out = vec![[0f32; 4]; src.len()];
    let (len, lines) = if rows { (w, h) } else { (h, w) };
    let at = |line: usize, i: usize| if rows { line * w + i } else { i * w + line };
    let span = (2 * r + 1) as f32;
    for line in 0..lines {
        let mut sum = [0f32; 4];
        for i in 0..=2 * r {
            let j = i.saturating_sub(r).min(len - 1);
            for k in 0..4 {
                sum[k] += src[at(line, j)][k];
            }
        }
        for i in 0..len {
            out[at(line, i)] = sum.map(|v| v / span);
            let add = (i + r + 1).min(len - 1);
            let sub = i.saturating_sub(r);
            for k in 0..4 {
                sum[k] += src[at(line, add)][k] - src[at(line, sub)][k];
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blur_is_small_and_smooth() {
        // Half black, half white, 1600 x 1000.
        let (w, h) = (1600, 1000);
        let pixels = (0..w * h).map(|i| if i % w < w / 2 { Color32::BLACK } else { Color32::WHITE }).collect();
        let out = blurred(&ColorImage { size: [w, h], pixels });
        assert_eq!(out.size, [400, 250]);
        let row = &out.pixels[125 * 400..126 * 400];
        // Far from the edge: unchanged; at the edge: a soft grey ramp.
        assert!(row[10].r() < 5 && row[390].r() > 250);
        let mid = row[200].r();
        assert!((90..=165).contains(&mid), "{mid}");
        assert!(row.windows(2).all(|p| p[0].r() <= p[1].r()));
    }
}
