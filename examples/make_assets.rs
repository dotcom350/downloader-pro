//! Prepares the bundled artwork from the supplied originals in `assets/png/`.
//!
//! Run from the `app` folder:
//!
//! ```text
//! cargo run --release --example make_assets
//! ```
//!
//! Writes into `assets/brand/` (used by the app and the installer) and
//! `extension/icons/` (used by the browser extension). The originals are never
//! modified. Output is deterministic, so running it again is safe.

use image::imageops::{self, FilterType};
use image::{ImageBuffer, Rgba, RgbaImage};
use std::path::Path;

const SRC: &str = "assets/png";
const OUT: &str = "assets/brand";

fn main() {
    std::fs::create_dir_all(OUT).unwrap();
    std::fs::create_dir_all("extension/icons").unwrap();
    logo();
    hero();
    ribbon("Translucent Icy Blue Glass Ribbon.png", "ribbon-blue.png", 900, |x, y| (x < 0.28 && y < 0.6) || (y < 0.08 && x < 0.55));
    ribbon("Mint Glass Ribbon Background.png", "ribbon-mint.png", 900, |x, y| x < 0.3 || (y < 0.07 && x < 0.62));
    ribbon("Translucent mint cloud download icon.png", "cloud-mint.png", 900, |x, y| x < 0.4 || y < 0.1 || y > 0.93);
    object_solid("Translucent mint cloud download icon.png", "cloud-mint-solid.png", 900, |x, y| x < 0.4 || y < 0.1 || y > 0.93);
    ribbon_solid("Translucent Icy Blue Glass Ribbon.png", "ribbon-blue-solid.png", 900, |x, y| (x < 0.28 && y < 0.6) || y < 0.09, 0.0, (0.0, 0.0));
    ribbon_solid("Mint Glass Ribbon Background.png", "ribbon-mint-solid.png", 900, |x, y| x < 0.3 || y < 0.07, 0.0, (0.17, 0.05));
    println!("done");
}

fn load(name: &str) -> RgbaImage {
    image::open(Path::new(SRC).join(name)).unwrap_or_else(|e| panic!("{name}: {e}")).to_rgba8()
}

/// Bounding box of pixels whose alpha is at least `min_alpha`.
fn alpha_bbox(img: &RgbaImage, min_alpha: u8) -> (u32, u32, u32, u32) {
    let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
    for (x, y, p) in img.enumerate_pixels() {
        if p[3] >= min_alpha {
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x);
            y1 = y1.max(y);
        }
    }
    (x0, y0, x1, y1)
}

/// A square crop around the opaque body of the icon, with `pad` (fraction of the
/// body size) of room for the glow. Stray glow specks outside it are dropped.
fn square_crop(img: &RgbaImage, pad: f32) -> RgbaImage {
    let (x0, y0, x1, y1) = alpha_bbox(img, 230);
    let body = (x1 - x0).max(y1 - y0) as f32;
    let cx = (x0 + x1) as f32 / 2.0;
    let cy = (y0 + y1) as f32 / 2.0;
    let side = body * (1.0 + 2.0 * pad);
    let mut out = RgbaImage::new(side.round() as u32, side.round() as u32);
    let ox = cx - side / 2.0;
    let oy = cy - side / 2.0;
    for (x, y, p) in out.enumerate_pixels_mut() {
        let sx = ox + x as f32;
        let sy = oy + y as f32;
        if sx >= 0.0 && sy >= 0.0 && (sx as u32) < img.width() && (sy as u32) < img.height() {
            *p = *img.get_pixel(sx as u32, sy as u32);
        }
    }
    // Fade the glow to nothing at the edge of the crop so no hard border shows.
    let side_px = out.width() as f32;
    let fade = side_px * pad * 0.9;
    for (x, y, p) in out.enumerate_pixels_mut() {
        let d = (x as f32).min(y as f32).min(side_px - 1.0 - x as f32).min(side_px - 1.0 - y as f32);
        if d < fade {
            let k = (d / fade).clamp(0.0, 1.0);
            p[3] = (p[3] as f32 * k * k) as u8;
        }
    }
    out
}

fn resize(img: &RgbaImage, w: u32, h: u32) -> RgbaImage {
    // Work in premultiplied alpha so transparent edges don't pick up dark fringes.
    let mut pre = img.clone();
    for p in pre.pixels_mut() {
        let a = p[3] as u32;
        for c in 0..3 {
            p[c] = ((p[c] as u32 * a + 127) / 255) as u8;
        }
    }
    let mut out = imageops::resize(&pre, w, h, FilterType::Lanczos3);
    for p in out.pixels_mut() {
        let a = p[3] as u32;
        if a > 0 {
            for c in 0..3 {
                p[c] = ((p[c] as u32 * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
    out
}

fn png_bytes(img: &RgbaImage) -> Vec<u8> {
    let mut v = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut v), image::ImageFormat::Png).unwrap();
    v
}

fn logo() {
    let src = load("Midnight glass download arrow icon.png");
    // Large sizes keep a little glow; small sizes are cropped to the body so the
    // arrow stays legible in the taskbar and title bar.
    let roomy = square_crop(&src, 0.035);
    let tight = square_crop(&src, 0.0);
    let mut ico_entries = Vec::new();
    for size in [16u32, 20, 24, 32, 40, 48, 64, 96, 128, 256, 512] {
        let base = if size <= 48 { &tight } else { &roomy };
        let img = resize(base, size, size);
        let bytes = png_bytes(&img);
        std::fs::write(Path::new(OUT).join(format!("logo-{size}.png")), &bytes).unwrap();
        if [16, 20, 24, 32, 40, 48, 64, 256].contains(&size) {
            ico_entries.push((size, bytes.clone()));
        }
        if [16, 32, 48, 128].contains(&size) {
            std::fs::write(format!("extension/icons/logo{size}.png"), &bytes).unwrap();
        }
    }
    std::fs::write(Path::new(OUT).join("app.ico"), ico(&ico_entries)).unwrap();
}

/// A Windows .ico whose entries are PNG images (supported since Windows Vista).
fn ico(entries: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&[0, 0, 1, 0]);
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * entries.len() as u32;
    for (size, data) in entries {
        let dim = if *size >= 256 { 0 } else { *size as u8 };
        out.extend_from_slice(&[dim, dim, 0, 0]);
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&32u16.to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
        offset += data.len() as u32;
    }
    for (_, data) in entries {
        out.extend_from_slice(data);
    }
    out
}

fn hero() {
    let src = image::open(Path::new(SRC).join("Glassy download arrow over blue waves.png")).unwrap().to_rgb8();
    let w = 1800;
    let h = (src.height() as f32 * w as f32 / src.width() as f32).round() as u32;
    let img = imageops::resize(&src, w, h, FilterType::Lanczos3);
    let mut f = std::fs::File::create(Path::new(OUT).join("hero.jpg")).unwrap();
    let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut f, 90);
    enc.encode_image(&img).unwrap();
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

const TERMS: usize = 6;

fn terms(x: f32, y: f32) -> [f64; TERMS] {
    let (x, y) = (x as f64, y as f64);
    [1.0, x, y, x * y, x * x, y * y]
}

/// Least-squares quadratic surface for one channel over the sampled pixels.
fn fit_surface(samples: &[(f32, f32, f32)]) -> [f64; TERMS] {
    let mut m = [[0f64; TERMS]; TERMS];
    let mut v = [0f64; TERMS];
    for &(x, y, z) in samples {
        let row = terms(x, y);
        for i in 0..TERMS {
            for j in 0..TERMS {
                m[i][j] += row[i] * row[j];
            }
            v[i] += row[i] * z as f64;
        }
    }
    // Gauss-Jordan elimination with partial pivoting.
    for i in 0..TERMS {
        let p = (i..TERMS).max_by(|a, b| m[*a][i].abs().total_cmp(&m[*b][i].abs())).unwrap();
        m.swap(i, p);
        v.swap(i, p);
        let piv = m[i][i];
        for j in 0..TERMS {
            m[i][j] /= piv;
        }
        v[i] /= piv;
        for k in 0..TERMS {
            if k != i {
                let f = m[k][i];
                for j in 0..TERMS {
                    m[k][j] -= f * m[i][j];
                }
                v[k] -= f * v[i];
            }
        }
    }
    v
}

fn eval_surface(c: &[f64; TERMS], x: f32, y: f32) -> f32 {
    terms(x, y).iter().zip(c).map(|(t, k)| t * k).sum::<f64>() as f32
}

/// Turns a glass ribbon painted on a pale background into a transparent image,
/// so the same artwork sits on white cards in light mode and on charcoal cards
/// in dark mode without a pale rectangle behind it. The background is modelled
/// as a smooth gradient (fitted on the artwork-free top-left area) and removed
/// with a "colour to alpha" un-blend.
fn background_model(src: &RgbaImage, is_background: fn(f32, f32) -> bool) -> [[f64; TERMS]; 3] {
    let (w, h) = (src.width() as f32, src.height() as f32);
    let mut samples: [Vec<(f32, f32, f32)>; 3] = [vec![], vec![], vec![]];
    for (x, y, p) in src.enumerate_pixels() {
        let (fx, fy) = (x as f32 / w, y as f32 / h);
        if is_background(fx, fy) && x % 3 == 0 && y % 3 == 0 {
            for c in 0..3 {
                samples[c].push((fx, fy, p[c] as f32 / 255.0));
            }
        }
    }
    [fit_surface(&samples[0]), fit_surface(&samples[1]), fit_surface(&samples[2])]
}

fn ribbon(src_name: &str, out_name: &str, out_w: u32, is_background: fn(f32, f32) -> bool) {
    // A light blur removes the film grain that would otherwise turn into haze.
    let src = imageops::blur(&load(src_name), 1.6);
    let (w, h) = (src.width() as f32, src.height() as f32);
    let planes = background_model(&src, is_background);
    let mut out: RgbaImage = ImageBuffer::new(src.width(), src.height());
    for (x, y, p) in src.enumerate_pixels() {
        let (fx, fy) = (x as f32 / w, y as f32 / h);
        let c: [f32; 3] = [p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0];
        let b: [f32; 3] = std::array::from_fn(|i| eval_surface(&planes[i], fx, fy).clamp(0.02, 0.995));
        // Colour-to-alpha: the least opacity that explains the pixel over the background.
        let mut a = 0f32;
        for i in 0..3 {
            let ai = if c[i] < b[i] { (b[i] - c[i]) / b[i] } else { (c[i] - b[i]) / (1.0 - b[i]).max(0.02) * 0.35 };
            a = a.max(ai);
        }
        // Bright glass edges: keep them visible on dark cards.
        let lum = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
        let blum = 0.2126 * b[0] + 0.7152 * b[1] + 0.0722 * b[2];
        let edge = smoothstep(0.012, 0.035, lum - blum) * smoothstep(0.93, 0.99, lum);
        // Suppress the faint noise left in the background.
        let mut alpha = smoothstep(0.05, 0.2, a) * a.clamp(0.0, 1.0);
        alpha = alpha.max(edge * 0.9);
        let px = if alpha <= 0.002 {
            Rgba([0, 0, 0, 0])
        } else {
            let f: [u8; 3] = std::array::from_fn(|i| {
                let v = if edge > 0.5 && c[i] >= b[i] { c[i] } else { (c[i] - (1.0 - alpha) * b[i]) / alpha };
                (v.clamp(0.0, 1.0) * 255.0).round() as u8
            });
            Rgba([f[0], f[1], f[2], (alpha * 255.0).round() as u8])
        };
        out.put_pixel(x, y, px);
    }
    save_with_previews(&out, out_name, out_w);
}

/// For dark cards: the ribbon as a solid glass shape in its original colours
/// (the app tints it deeper). Colour-to-alpha would make the pale highlights
/// transparent, which looks muddy on charcoal; here everything between the
/// ribbon's outer edges on each row is kept, with a soft rim.
/// The shape runs off the right edge; `right_fade` (fraction of the width)
/// softens a thin strip of background there, and `crop` (top, right; fractions)
/// trims areas where the outline can't be followed cleanly.
fn ribbon_solid(src_name: &str, out_name: &str, out_w: u32, is_background: fn(f32, f32) -> bool, right_fade: f32, crop: (f32, f32)) {
    let src = imageops::blur(&load(src_name), 2.0);
    let (w, h) = (src.width() as f32, src.height() as f32);
    let planes = background_model(&src, is_background);
    // How far each pixel is from the modelled background.
    let diff = |x: u32, y: u32| -> f32 {
        let p = src.get_pixel(x, y);
        let (fx, fy) = (x as f32 / w, y as f32 / h);
        (0..3).map(|i| (p[i] as f32 / 255.0 - eval_surface(&planes[i], fx, fy)).abs()).fold(0.0, f32::max)
    };
    const RUN: u32 = 8;
    let mut out: RgbaImage = ImageBuffer::new(src.width(), src.height());
    let mut spans: Vec<Option<(f32, f32)>> = Vec::with_capacity(src.height() as usize);
    for y in 0..src.height() {
        let strong: Vec<bool> = (0..src.width()).map(|x| diff(x, y) > 0.06).collect();
        let mut left = None;
        let mut run = 0;
        for x in 0..src.width() {
            run = if strong[x as usize] { run + 1 } else { 0 };
            if run >= RUN {
                left = Some((x + 1 - RUN) as f32);
                break;
            }
        }
        spans.push(left.map(|l| (l, w + 10.0)));
    }
    let feather = 3.0;
    for (x, y, p) in src.enumerate_pixels() {
        let Some((l, r)) = spans[y as usize] else { continue };
        let fx = x as f32;
        let mut a = smoothstep(l - feather, l + feather, fx) * (1.0 - smoothstep(r - feather, r + feather, fx));
        if right_fade > 0.0 {
            a *= 1.0 - smoothstep(1.0 - right_fade, 1.0, fx / w);
        }
        if a > 0.002 {
            out.put_pixel(x, y, Rgba([p[0], p[1], p[2], (a * 255.0).round() as u8]));
        }
    }
    let (ct, cr) = crop;
    let (x0, y0) = (0, (h * ct).round() as u32);
    let cw = (w * (1.0 - cr)).round() as u32;
    let out = imageops::crop_imm(&out, x0, y0, cw, src.height() - y0).to_image();
    save_with_previews(&out, out_name, out_w);
}

/// For dark cards: a glass object (the cloud) cut out whole, in its original
/// colours. Background is whatever weakly differs from the modelled backdrop
/// and touches the picture's edge, so pale parts inside the object stay.
fn object_solid(src_name: &str, out_name: &str, out_w: u32, is_background: fn(f32, f32) -> bool) {
    let src = imageops::blur(&load(src_name), 2.0);
    let (w, h) = (src.width() as f32, src.height() as f32);
    let planes = background_model(&src, is_background);
    let (iw, ih) = (src.width() as usize, src.height() as usize);
    let weak: Vec<bool> = src
        .enumerate_pixels()
        .map(|(x, y, p)| {
            let (fx, fy) = (x as f32 / w, y as f32 / h);
            let d = (0..3).map(|i| (p[i] as f32 / 255.0 - eval_surface(&planes[i], fx, fy)).abs()).fold(0.0, f32::max);
            d < 0.07
        })
        .collect();
    let mut bg = vec![false; iw * ih];
    let mut stack: Vec<usize> = Vec::new();
    for x in 0..iw {
        stack.push(x);
        stack.push((ih - 1) * iw + x);
    }
    for y in 0..ih {
        stack.push(y * iw);
        stack.push(y * iw + iw - 1);
    }
    while let Some(i) = stack.pop() {
        if bg[i] || !weak[i] {
            continue;
        }
        bg[i] = true;
        let (x, y) = (i % iw, i / iw);
        if x > 0 { stack.push(i - 1); }
        if x + 1 < iw { stack.push(i + 1); }
        if y > 0 { stack.push(i - iw); }
        if y + 1 < ih { stack.push(i + iw); }
    }
    // Pull the edge in a little: the rim's shaded pixels would read as a dark
    // outline on charcoal.
    let erode = |src: &Vec<bool>, r: usize, horizontal: bool| -> Vec<bool> {
        let mut out = src.clone();
        for y in 0..ih {
            for x in 0..iw {
                let i = y * iw + x;
                if !src[i] {
                    continue;
                }
                let (lo, hi) = if horizontal { (x.saturating_sub(r), (x + r).min(iw - 1)) } else { (y.saturating_sub(r), (y + r).min(ih - 1)) };
                for j in lo..=hi {
                    let k = if horizontal { y * iw + j } else { j * iw + x };
                    out[k] = true;
                }
            }
        }
        out
    };
    let bg = erode(&erode(&bg, 7, true), 7, false);
    let mask = image::GrayImage::from_fn(src.width(), src.height(), |x, y| image::Luma([if bg[y as usize * iw + x as usize] { 0 } else { 255 }]));
    // Wide blur, then a steep curve: a smooth outline that stays crisp.
    let mask = imageops::blur(&mask, 4.0);
    let mut out: RgbaImage = ImageBuffer::new(src.width(), src.height());
    for (x, y, p) in src.enumerate_pixels() {
        let a = smoothstep(0.4, 0.6, mask.get_pixel(x, y)[0] as f32 / 255.0);
        if a > 0.002 {
            out.put_pixel(x, y, Rgba([p[0], p[1], p[2], (a * 255.0).round() as u8]));
        }
    }
    save_with_previews(&out, out_name, out_w);
}

fn save_with_previews(out: &RgbaImage, out_name: &str, out_w: u32) {
    let out_h = (out.height() as f32 * out_w as f32 / out.width() as f32).round() as u32;
    let small = resize(out, out_w, out_h);
    small.save(Path::new(OUT).join(out_name)).unwrap();
    // Previews for checking the result on both card colours (not bundled).
    for (tag, bg) in [("on-dark", [23u8, 23, 31]), ("on-light", [255u8, 255, 255])] {
        let mut prev = RgbaImage::from_pixel(out_w, out_h, Rgba([bg[0], bg[1], bg[2], 255]));
        imageops::overlay(&mut prev, &small, 0, 0);
        let dir = std::env::var("ASSET_PREVIEW_DIR").unwrap_or_else(|_| "target/asset-previews".into());
        std::fs::create_dir_all(&dir).unwrap();
        prev.save(Path::new(&dir).join(format!("{tag}-{out_name}"))).unwrap();
    }
}
