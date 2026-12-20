//! edit — 非破坏性编辑：参数模型 + CPU 渲染 + 导出
//!
//! 预览在 WebGL（`dist/js/editor/gl.js`），导出在这里用同一套运算顺序重算。
//! 参数 JSON 是前后端唯一契约，见 `EditParams`。

use image::{DynamicImage, RgbImage};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

/* ---------------- 参数模型 ---------------- */

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct EditParams {
    pub version: u32,
    pub geometry: Geometry,
    pub basic: Basic,
    pub color: Color,
    pub curves: Curves,
    pub hsl: Hsl,
    pub effects: Effects,
    pub preset: PresetRef,
}

impl Default for EditParams {
    fn default() -> Self {
        Self {
            version: 1,
            geometry: Geometry::default(),
            basic: Basic::default(),
            color: Color::default(),
            curves: Curves::default(),
            hsl: Hsl::default(),
            effects: Effects::default(),
            preset: PresetRef::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Geometry {
    pub rotate90: i32,
    pub flip_h: bool,
    pub flip_v: bool,
    pub angle: f32,
    /// 归一化 [x, y, w, h]，相对当前图像
    pub crop: Option<[f32; 4]>,
    /// 水平 / 垂直梯形校正，-1..1
    pub perspective_h: f32,
    pub perspective_v: f32,
}

impl Default for Geometry {
    fn default() -> Self {
        Self {
            rotate90: 0,
            flip_h: false,
            flip_v: false,
            angle: 0.0,
            crop: None,
            perspective_h: 0.0,
            perspective_v: 0.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Basic {
    pub exposure: f32,
    pub contrast: f32,
    pub highlights: f32,
    pub shadows: f32,
    pub whites: f32,
    pub blacks: f32,
    pub brightness: f32,
}

impl Default for Basic {
    fn default() -> Self {
        Self {
            exposure: 0.0,
            contrast: 0.0,
            highlights: 0.0,
            shadows: 0.0,
            whites: 0.0,
            blacks: 0.0,
            brightness: 0.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Color {
    pub saturation: f32,
    pub vibrance: f32,
    pub temperature: f32,
    pub tint: f32,
    pub hue: f32,
    pub balance: Balance,
}

impl Default for Color {
    fn default() -> Self {
        Self {
            saturation: 0.0,
            vibrance: 0.0,
            temperature: 0.0,
            tint: 0.0,
            hue: 0.0,
            balance: Balance::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Balance {
    pub shadows: [f32; 3],
    pub midtones: [f32; 3],
    pub highlights: [f32; 3],
}

impl Default for Balance {
    fn default() -> Self {
        Self {
            shadows: [0.0; 3],
            midtones: [0.0; 3],
            highlights: [0.0; 3],
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Curves {
    pub rgb: Vec<[f32; 2]>,
    pub r: Vec<[f32; 2]>,
    pub g: Vec<[f32; 2]>,
    pub b: Vec<[f32; 2]>,
}

impl Default for Curves {
    fn default() -> Self {
        Self {
            rgb: Vec::new(),
            r: Vec::new(),
            g: Vec::new(),
            b: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Hsl {
    /// 8 个色相带，顺序 red/orange/yellow/green/cyan/blue/purple/magenta，每项 [h, s, l] -100..100
    pub bands: [[f32; 3]; 8],
}

impl Default for Hsl {
    fn default() -> Self {
        Self { bands: [[0.0; 3]; 8] }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Effects {
    pub dehaze: f32,
    pub clarity: f32,
    pub sharpen: f32,
    pub noise_reduction: f32,
    pub grain: f32,
    pub vignette: f32,
    pub halation: f32,
}

impl Default for Effects {
    fn default() -> Self {
        Self {
            dehaze: 0.0,
            clarity: 0.0,
            sharpen: 0.0,
            noise_reduction: 0.0,
            grain: 0.0,
            vignette: 0.0,
            halation: 0.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PresetRef {
    pub id: String,
    pub intensity: f32,
}

impl Default for PresetRef {
    fn default() -> Self {
        Self {
            id: String::new(),
            intensity: 0.0,
        }
    }
}

/* ---------------- 曲线（单调三次） ---------------- */

fn curve_lut(points: &[[f32; 2]]) -> [f32; 256] {
    let mut pts: Vec<[f32; 2]> = points
        .iter()
        .map(|p| [p[0].clamp(0.0, 255.0), p[1].clamp(0.0, 255.0)])
        .collect();
    pts.sort_by(|a, b| a[0].partial_cmp(&b[0]).unwrap_or(std::cmp::Ordering::Equal));
    pts.dedup_by(|a, b| (a[0] - b[0]).abs() < 0.5);

    if pts.len() < 2 {
        let mut lut = [0.0f32; 256];
        for (i, v) in lut.iter_mut().enumerate() {
            *v = i as f32;
        }
        return lut;
    }

    let n = pts.len();
    let mut slopes = vec![0.0f32; n - 1];
    for i in 0..n - 1 {
        let dx = (pts[i + 1][0] - pts[i][0]).max(0.001);
        slopes[i] = (pts[i + 1][1] - pts[i][1]) / dx;
    }

    let mut tangents = vec![0.0f32; n];
    tangents[0] = slopes[0];
    tangents[n - 1] = slopes[n - 2];
    for i in 1..n - 1 {
        tangents[i] = (slopes[i - 1] + slopes[i]) * 0.5;
    }

    let mut lut = [0.0f32; 256];
    let mut seg = 0usize;
    for (x, out) in lut.iter_mut().enumerate() {
        let xf = x as f32;
        while seg + 1 < n - 1 && xf > pts[seg + 1][0] {
            seg += 1;
        }
        let p0 = pts[seg];
        let p1 = pts[seg + 1];
        let h = (p1[0] - p0[0]).max(0.001);
        let t = ((xf - p0[0]) / h).clamp(0.0, 1.0);
        let t2 = t * t;
        let t3 = t2 * t;
        let y = (2.0 * t3 - 3.0 * t2 + 1.0) * p0[1]
            + (t3 - 2.0 * t2 + t) * tangents[seg] * h
            + (-2.0 * t3 + 3.0 * t2) * p1[1]
            + (t3 - t2) * tangents[seg + 1] * h;
        *out = y.clamp(0.0, 255.0);
    }
    lut
}

fn sample_lut(lut: &[f32; 256], v: f32) -> f32 {
    let x = (v.clamp(0.0, 1.0) * 255.0).clamp(0.0, 255.0);
    let i = x.floor() as usize;
    let f = x - i as f32;
    let a = lut[i.min(255)];
    let b = lut[(i + 1).min(255)];
    (a + (b - a) * f) / 255.0
}

/* ---------------- 颜色空间 ---------------- */

fn rgb_to_hsl(r: f32, g: f32, b: f32) -> (f32, f32, f32) {
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) * 0.5;
    if (max - min).abs() < 1e-6 {
        return (0.0, 0.0, l);
    }
    let d = max - min;
    let s = if l > 0.5 { d / (2.0 - max - min) } else { d / (max + min).max(1e-6) };
    let mut h = if (max - r).abs() < 1e-6 {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if (max - g).abs() < 1e-6 {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    h /= 6.0;
    (h, s, l)
}

fn hue_to_rgb(p: f32, q: f32, t: f32) -> f32 {
    let mut t = t;
    if t < 0.0 { t += 1.0; }
    if t > 1.0 { t -= 1.0; }
    if t < 1.0 / 6.0 { return p + (q - p) * 6.0 * t; }
    if t < 0.5 { return q; }
    if t < 2.0 / 3.0 { return p + (q - p) * (2.0 / 3.0 - t) * 6.0; }
    p
}

fn hsl_to_rgb(h: f32, s: f32, l: f32) -> (f32, f32, f32) {
    if s <= 0.0 {
        return (l, l, l);
    }
    let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
    let p = 2.0 * l - q;
    let h = h.rem_euclid(1.0);
    (
        hue_to_rgb(p, q, h + 1.0 / 3.0),
        hue_to_rgb(p, q, h),
        hue_to_rgb(p, q, h - 1.0 / 3.0),
    )
}

const HUE_CENTERS: [f32; 8] = [0.0, 30.0, 60.0, 120.0, 180.0, 240.0, 280.0, 320.0];

fn apply_hsl(r: &mut f32, g: &mut f32, b: &mut f32, bands: &[[f32; 3]; 8]) {
    let mut active = false;
    for band in bands {
        if band[0].abs() + band[1].abs() + band[2].abs() > 0.001 {
            active = true;
            break;
        }
    }
    if !active {
        return;
    }

    let (h, s, l) = rgb_to_hsl(*r, *g, *b);
    let hue_deg = h * 360.0;
    let mut d_h = 0.0;
    let mut d_s = 0.0;
    let mut d_l = 0.0;

    for (i, band) in bands.iter().enumerate() {
        let mut diff = (hue_deg - HUE_CENTERS[i]).abs();
        if diff > 180.0 { diff = 360.0 - diff; }
        let weight = (1.0 - diff / 45.0).max(0.0);
        if weight <= 0.0 { continue; }
        d_h += band[0] / 100.0 * 0.12 * weight;
        d_s += band[1] / 100.0 * weight;
        d_l += band[2] / 100.0 * 0.35 * weight;
    }

    let nh = (h + d_h).rem_euclid(1.0);
    let ns = (s * (1.0 + d_s)).clamp(0.0, 1.0);
    let nl = (l + d_l).clamp(0.0, 1.0);
    let (nr, ng, nb) = hsl_to_rgb(nh, ns, nl);
    *r = nr;
    *g = ng;
    *b = nb;
}

/* ---------------- 几何 ---------------- */

fn bilinear(img: &RgbImage, x: f32, y: f32) -> (f32, f32, f32) {
    let w = img.width() as i32;
    let h = img.height() as i32;
    let x = x.clamp(0.0, (w - 1) as f32);
    let y = y.clamp(0.0, (h - 1) as f32);
    let x0 = x.floor() as i32;
    let y0 = y.floor() as i32;
    let x1 = (x0 + 1).min(w - 1);
    let y1 = (y0 + 1).min(h - 1);
    let fx = x - x0 as f32;
    let fy = y - y0 as f32;
    let p00 = img.get_pixel(x0 as u32, y0 as u32);
    let p10 = img.get_pixel(x1 as u32, y0 as u32);
    let p01 = img.get_pixel(x0 as u32, y1 as u32);
    let p11 = img.get_pixel(x1 as u32, y1 as u32);
    let lerp = |a: u8, b: u8, t: f32| a as f32 + (b as f32 - a as f32) * t;
    let top = (
        lerp(p00[0], p10[0], fx),
        lerp(p00[1], p10[1], fx),
        lerp(p00[2], p10[2], fx),
    );
    let bot = (
        lerp(p01[0], p11[0], fx),
        lerp(p01[1], p11[1], fx),
        lerp(p01[2], p11[2], fx),
    );
    (
        top.0 + (bot.0 - top.0) * fy,
        top.1 + (bot.1 - top.1) * fy,
        top.2 + (bot.2 - top.2) * fy,
    )
}

fn rotate_any(img: &RgbImage, deg: f32) -> RgbImage {
    let rad = deg.to_radians();
    let (w, h) = (img.width() as f32, img.height() as f32);
    let cos = rad.cos().abs();
    let sin = rad.sin().abs();
    let nw = (w * cos + h * sin).ceil().max(1.0) as u32;
    let nh = (w * sin + h * cos).ceil().max(1.0) as u32;
    let cx = w * 0.5;
    let cy = h * 0.5;
    let ncx = nw as f32 * 0.5;
    let ncy = nh as f32 * 0.5;
    let cosr = rad.cos();
    let sinr = rad.sin();

    let mut out = RgbImage::new(nw, nh);
    out.par_chunks_mut((nw * 3) as usize)
        .enumerate()
        .for_each(|(y, row)| {
            for x in 0..nw as usize {
                let dx = x as f32 + 0.5 - ncx;
                let dy = y as f32 + 0.5 - ncy;
                let sx = cosr * dx + sinr * dy + cx;
                let sy = -sinr * dx + cosr * dy + cy;
                if sx < 0.0 || sy < 0.0 || sx >= w || sy >= h {
                    continue;
                }
                let (r, g, b) = bilinear(img, sx - 0.5, sy - 0.5);
                row[x * 3] = r.round().clamp(0.0, 255.0) as u8;
                row[x * 3 + 1] = g.round().clamp(0.0, 255.0) as u8;
                row[x * 3 + 2] = b.round().clamp(0.0, 255.0) as u8;
            }
        });
    out
}

fn perspective(img: &RgbImage, ph: f32, pv: f32) -> RgbImage {
    if ph.abs() < 0.001 && pv.abs() < 0.001 {
        return img.clone();
    }
    let (w, h) = (img.width(), img.height());
    let mut out = RgbImage::new(w, h);
    out.par_chunks_mut((w * 3) as usize)
        .enumerate()
        .for_each(|(y, row)| {
            let v = (y as f32 + 0.5) / h as f32;
            let sx_scale = 1.0 + pv * (2.0 * v - 1.0);
            for x in 0..w as usize {
                let u = (x as f32 + 0.5) / w as f32;
                let sy_scale = 1.0 + ph * (2.0 * u - 1.0);
                let su = 0.5 + (u - 0.5) / sx_scale.max(0.2);
                let sv = 0.5 + (v - 0.5) / sy_scale.max(0.2);
                let (r, g, b) = bilinear(img, su * w as f32 - 0.5, sv * h as f32 - 0.5);
                row[x * 3] = r.round().clamp(0.0, 255.0) as u8;
                row[x * 3 + 1] = g.round().clamp(0.0, 255.0) as u8;
                row[x * 3 + 2] = b.round().clamp(0.0, 255.0) as u8;
            }
        });
    out
}

pub fn apply_geometry(img: &DynamicImage, g: &Geometry) -> RgbImage {
    let mut cur = img.to_rgb8();

    let steps = ((g.rotate90 % 4) + 4) % 4;
    for _ in 0..steps {
        cur = image::imageops::rotate90(&cur);
    }
    if g.flip_h {
        cur = image::imageops::flip_horizontal(&cur);
    }
    if g.flip_v {
        cur = image::imageops::flip_vertical(&cur);
    }
    if g.angle.abs() > 0.01 {
        cur = rotate_any(&cur, g.angle);
    }
    cur = perspective(&cur, g.perspective_h.clamp(-1.0, 1.0), g.perspective_v.clamp(-1.0, 1.0));

    if let Some([x, y, w, h]) = g.crop {
        let iw = cur.width() as f32;
        let ih = cur.height() as f32;
        let cx = (x * iw).round().clamp(0.0, iw - 1.0) as u32;
        let cy = (y * ih).round().clamp(0.0, ih - 1.0) as u32;
        let cw = (w * iw).round().clamp(1.0, iw - cx as f32) as u32;
        let ch = (h * ih).round().clamp(1.0, ih - cy as f32) as u32;
        cur = image::imageops::crop_imm(&cur, cx, cy, cw, ch).to_image();
    }
    cur
}

/* ---------------- 效果用的低频层 ---------------- */

struct Small {
    w: usize,
    h: usize,
    luma: Vec<f32>,
    blur: Vec<f32>,
    dark: Vec<f32>,
    highlight: Vec<f32>,
}

const SMALL_SIDE: u32 = 384;

impl Small {
    fn build(img: &RgbImage) -> Self {
        let iw = img.width().max(1);
        let ih = img.height().max(1);
        let scale = (SMALL_SIDE as f32 / iw.max(ih) as f32).clamp(0.02, 1.0);
        let w = ((iw as f32 * scale).round() as u32).max(8) as usize;
        let h = ((ih as f32 * scale).round() as u32).max(8) as usize;

        let mut luma = vec![0.0f32; w * h];
        let mut dark = vec![0.0f32; w * h];
        for y in 0..h {
            let sy = (y as f32 + 0.5) / h as f32 * ih as f32;
            for x in 0..w {
                let sx = (x as f32 + 0.5) / w as f32 * iw as f32;
                let (r, g, b) = bilinear(img, sx - 0.5, sy - 0.5);
                let (r, g, b) = (r / 255.0, g / 255.0, b / 255.0);
                luma[y * w + x] = 0.2126 * r + 0.7152 * g + 0.0722 * b;
                dark[y * w + x] = r.min(g).min(b);
            }
        }

        let blur = box_blur(&luma, w, h, 3, 2);
        let highlight: Vec<f32> = luma
            .iter()
            .map(|l| ((*l - 0.72) / 0.28).clamp(0.0, 1.0))
            .collect();
        let highlight = box_blur(&highlight, w, h, 6, 2);

        Self {
            w,
            h,
            luma,
            blur,
            dark,
            highlight,
        }
    }

    fn at(&self, map: &[f32], u: f32, v: f32) -> f32 {
        let x = (u.clamp(0.0, 1.0) * (self.w - 1) as f32) as usize;
        let y = (v.clamp(0.0, 1.0) * (self.h - 1) as f32) as usize;
        map[y * self.w + x]
    }
}

fn box_blur(src: &[f32], w: usize, h: usize, radius: usize, passes: usize) -> Vec<f32> {
    let mut cur = src.to_vec();
    let mut tmp = vec![0.0f32; w * h];
    for _ in 0..passes {
        for y in 0..h {
            for x in 0..w {
                let mut sum = 0.0;
                let mut n = 0.0;
                for dx in -(radius as i32)..=(radius as i32) {
                    let xx = (x as i32 + dx).clamp(0, w as i32 - 1) as usize;
                    sum += cur[y * w + xx];
                    n += 1.0;
                }
                tmp[y * w + x] = sum / n;
            }
        }
        for x in 0..w {
            for y in 0..h {
                let mut sum = 0.0;
                let mut n = 0.0;
                for dy in -(radius as i32)..=(radius as i32) {
                    let yy = (y as i32 + dy).clamp(0, h as i32 - 1) as usize;
                    sum += tmp[yy * w + x];
                    n += 1.0;
                }
                cur[y * w + x] = sum / n;
            }
        }
    }
    cur
}

/* ---------------- 渲染 ---------------- */

pub fn render(img: &DynamicImage, p: &EditParams) -> RgbImage {
    let base = apply_geometry(img, &p.geometry);

    let (w, h) = (base.width() as usize, base.height() as usize);
    let small = Small::build(&base);

    let lut_rgb = curve_lut(&p.curves.rgb);
    let lut_r = curve_lut(&p.curves.r);
    let lut_g = curve_lut(&p.curves.g);
    let lut_b = curve_lut(&p.curves.b);

    let nr_strength = (p.effects.noise_reduction / 100.0).clamp(0.0, 1.0);
    let nr = if nr_strength > 0.01 {
        Some(box_blur_rgb(&base, 1))
    } else {
        None
    };

    let exposure = 2f32.powf(p.basic.exposure.clamp(-5.0, 5.0));
    let contrast = 1.0 + p.basic.contrast.clamp(-100.0, 100.0) / 100.0;
    let brightness = p.basic.brightness.clamp(-100.0, 100.0) / 100.0 * 0.25;
    let highlights = p.basic.highlights.clamp(-100.0, 100.0) / 100.0;
    let shadows = p.basic.shadows.clamp(-100.0, 100.0) / 100.0;
    let whites = p.basic.whites.clamp(-100.0, 100.0) / 100.0;
    let blacks = p.basic.blacks.clamp(-100.0, 100.0) / 100.0;

    let temp = p.color.temperature.clamp(-100.0, 100.0) / 100.0;
    let tint = p.color.tint.clamp(-100.0, 100.0) / 100.0;
    let saturation = 1.0 + p.color.saturation.clamp(-100.0, 100.0) / 100.0;
    let vibrance = p.color.vibrance.clamp(-100.0, 100.0) / 100.0;
    let hue_shift = p.color.hue.clamp(-180.0, 180.0) / 360.0;

    let clarity = p.effects.clarity.clamp(-100.0, 100.0) / 100.0;
    let dehaze = p.effects.dehaze.clamp(-100.0, 100.0) / 100.0;
    let sharpen = p.effects.sharpen.clamp(0.0, 100.0) / 100.0;
    let grain = p.effects.grain.clamp(0.0, 100.0) / 100.0;
    let vignette = p.effects.vignette.clamp(-100.0, 100.0) / 100.0;
    let halation = p.effects.halation.clamp(0.0, 100.0) / 100.0;

    let mut out = RgbImage::new(w as u32, h as u32);
    out.par_chunks_mut(w * 3)
        .enumerate()
        .for_each(|(y, row)| {
            let v = (y as f32 + 0.5) / h as f32;
            for x in 0..w {
                let u = (x as f32 + 0.5) / w as f32;
                let i = (y * w + x) * 3;

                let mut r = base.as_raw()[i] as f32 / 255.0;
                let mut g = base.as_raw()[i + 1] as f32 / 255.0;
                let mut b = base.as_raw()[i + 2] as f32 / 255.0;

                if let Some(nr_img) = &nr {
                    let p = nr_img.get_pixel(x as u32, y as u32);
                    r += (p[0] as f32 / 255.0 - r) * nr_strength;
                    g += (p[1] as f32 / 255.0 - g) * nr_strength;
                    b += (p[2] as f32 / 255.0 - b) * nr_strength;
                }

                // 基础
                r *= exposure;
                g *= exposure;
                b *= exposure;

                let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
                if highlights.abs() > 0.001 {
                    let wgt = ((luma - 0.5) / 0.5).clamp(0.0, 1.0);
                    let adj = 1.0 + highlights * 0.6 * wgt;
                    r *= adj; g *= adj; b *= adj;
                }
                if shadows.abs() > 0.001 {
                    let wgt = ((0.5 - luma) / 0.5).clamp(0.0, 1.0);
                    let adj = 1.0 + shadows * 0.9 * wgt;
                    r *= adj; g *= adj; b *= adj;
                }
                if whites.abs() > 0.001 {
                    let wgt = ((luma - 0.65) / 0.35).clamp(0.0, 1.0);
                    let adj = 1.0 + whites * 0.8 * wgt;
                    r *= adj; g *= adj; b *= adj;
                }
                if blacks.abs() > 0.001 {
                    let wgt = ((0.35 - luma) / 0.35).clamp(0.0, 1.0);
                    let adj = 1.0 + blacks * 0.8 * wgt;
                    r *= adj; g *= adj; b *= adj;
                }

                r = (r - 0.5) * contrast + 0.5 + brightness;
                g = (g - 0.5) * contrast + 0.5 + brightness;
                b = (b - 0.5) * contrast + 0.5 + brightness;

                // 颜色
                if temp.abs() > 0.001 {
                    r *= 1.0 + temp * 0.18;
                    b *= 1.0 - temp * 0.18;
                }
                if tint.abs() > 0.001 {
                    g *= 1.0 - tint * 0.12;
                    r *= 1.0 + tint * 0.06;
                    b *= 1.0 + tint * 0.06;
                }

                if hue_shift.abs() > 0.001 {
                    let (h, s, l) = rgb_to_hsl(r.clamp(0.0, 1.0), g.clamp(0.0, 1.0), b.clamp(0.0, 1.0));
                    let (nr2, ng2, nb2) = hsl_to_rgb(h + hue_shift, s, l);
                    r = nr2; g = ng2; b = nb2;
                }

                // 分离色调
                let bal = &p.color.balance;
                let lw = ((0.5 - luma) / 0.5).clamp(0.0, 1.0);
                let hw = ((luma - 0.5) / 0.5).clamp(0.0, 1.0);
                let mw = (1.0 - lw - hw).clamp(0.0, 1.0);
                for (i, wgt) in [lw, mw, hw].iter().enumerate() {
                    let (sr, sg, sb) = match i {
                        0 => (bal.shadows[0], bal.shadows[1], bal.shadows[2]),
                        1 => (bal.midtones[0], bal.midtones[1], bal.midtones[2]),
                        _ => (bal.highlights[0], bal.highlights[1], bal.highlights[2]),
                    };
                    r += sr / 100.0 * 0.06 * wgt;
                    g += sg / 100.0 * 0.06 * wgt;
                    b += sb / 100.0 * 0.06 * wgt;
                }

                // 饱和度 / 自然饱和度
                let l2 = 0.2126 * r + 0.7152 * g + 0.0722 * b;
                let sat = (saturation + vibrance * (1.0 - (r.max(g).max(b) - r.min(g).min(b)))).max(0.0);
                r = l2 + (r - l2) * sat;
                g = l2 + (g - l2) * sat;
                b = l2 + (b - l2) * sat;

                // 曲线
                r = sample_lut(&lut_rgb, r.clamp(0.0, 1.0));
                g = sample_lut(&lut_rgb, g.clamp(0.0, 1.0));
                b = sample_lut(&lut_rgb, b.clamp(0.0, 1.0));
                r = sample_lut(&lut_r, r);
                g = sample_lut(&lut_g, g);
                b = sample_lut(&lut_b, b);

                // HSL 8 色相
                let mut hr = r;
                let mut hg = g;
                let mut hb = b;
                apply_hsl(&mut hr, &mut hg, &mut hb, &p.hsl.bands);
                r = hr; g = hg; b = hb;

                // 效果
                let l3 = 0.2126 * r + 0.7152 * g + 0.0722 * b;
                let blur = small.at(&small.blur, u, v);
                if clarity.abs() > 0.001 {
                    let delta = l3 - blur;
                    r += delta * clarity * 0.9;
                    g += delta * clarity * 0.9;
                    b += delta * clarity * 0.9;
                }
                if sharpen > 0.001 {
                    let delta = l3 - small.at(&small.luma, u, v) * 0.85;
                    r += delta * sharpen * 0.6;
                    g += delta * sharpen * 0.6;
                    b += delta * sharpen * 0.6;
                }
                if dehaze.abs() > 0.001 {
                    let haze = small.at(&small.dark, u, v);
                    let k = dehaze * 0.8;
                    r = (r - haze * k) / (1.0 - haze * k).max(0.2);
                    g = (g - haze * k) / (1.0 - haze * k).max(0.2);
                    b = (b - haze * k) / (1.0 - haze * k).max(0.2);
                }
                if halation > 0.001 {
                    let hl = small.at(&small.highlight, u, v) * halation;
                    r += hl * 0.28;
                    g += hl * 0.16;
                    b += hl * 0.09;
                }
                if grain > 0.001 {
                    let n = hash_noise(x as u32, y as u32) * 2.0 - 1.0;
                    let amt = grain * 0.06;
                    r += n * amt;
                    g += n * amt;
                    b += n * amt;
                }
                if vignette.abs() > 0.001 {
                    let dx = u - 0.5;
                    let dy = v - 0.5;
                    let d = (dx * dx + dy * dy).sqrt() / 0.7071;
                    let k = 1.0 + vignette * (d * d) * 0.85;
                    r *= k; g *= k; b *= k;
                }

                // 轻微的高光压缩，避免溢出
                let compress = |v: f32| {
                    if v <= 0.8 { v } else { 0.8 + (v - 0.8) / (1.0 + (v - 0.8) * 4.0) }
                };

                row[x * 3] = (compress(r).clamp(0.0, 1.0) * 255.0).round() as u8;
                row[x * 3 + 1] = (compress(g).clamp(0.0, 1.0) * 255.0).round() as u8;
                row[x * 3 + 2] = (compress(b).clamp(0.0, 1.0) * 255.0).round() as u8;
            }
        });

    let _ = w;
    out
}

fn box_blur_rgb(img: &RgbImage, radius: u32) -> RgbImage {
    let (w, h) = (img.width(), img.height());
    let mut out = RgbImage::new(w, h);
    let r = radius as i32;
    out.par_chunks_mut((w * 3) as usize)
        .enumerate()
        .for_each(|(y, row)| {
            for x in 0..w as i32 {
                let mut sum = [0f32; 3];
                let mut n = 0.0;
                for dy in -r..=r {
                    for dx in -r..=r {
                        let xx = (x + dx).clamp(0, w as i32 - 1) as u32;
                        let yy = (y as i32 + dy).clamp(0, h as i32 - 1) as u32;
                        let p = img.get_pixel(xx, yy);
                        sum[0] += p[0] as f32;
                        sum[1] += p[1] as f32;
                        sum[2] += p[2] as f32;
                        n += 1.0;
                    }
                }
                row[x as usize * 3] = (sum[0] / n) as u8;
                row[x as usize * 3 + 1] = (sum[1] / n) as u8;
                row[x as usize * 3 + 2] = (sum[2] / n) as u8;
            }
        });
    out
}

fn hash_noise(x: u32, y: u32) -> f32 {
    let mut h = x.wrapping_mul(374761393).wrapping_add(y.wrapping_mul(668265263));
    h = (h ^ (h >> 13)).wrapping_mul(1274126177);
    let v = (h ^ (h >> 16)) & 0xffff;
    v as f32 / 65535.0
}

/* ---------------- 载入与导出 ---------------- */

pub fn load_full(path: &std::path::Path) -> Result<DynamicImage, String> {
    let reader = image::ImageReader::open(path)
        .map_err(|e| e.to_string())?
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    let img = reader.decode().map_err(|e| e.to_string())?;
    let orientation = crate::metadata::exif::orientation(path).unwrap_or(1);
    Ok(orient_image(img, orientation))
}

fn orient_image(img: DynamicImage, orientation: u16) -> DynamicImage {
    match orientation {
        2 => img.fliph(),
        3 => img.rotate180(),
        4 => img.flipv(),
        5 => img.rotate90().fliph(),
        6 => img.rotate90(),
        7 => img.rotate270().fliph(),
        8 => img.rotate270(),
        _ => img,
    }
}

pub fn params_hash(json: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(json.as_bytes());
    let out = hasher.finalize();
    let mut s = String::with_capacity(16);
    for b in out.iter().take(8) {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

pub fn preview_jpeg(path: &std::path::Path, params: &EditParams, max_side: u32) -> Result<Vec<u8>, String> {
    let img = load_full(path)?;
    let scaled = if img.width().max(img.height()) > max_side {
        img.resize(max_side, max_side, image::imageops::FilterType::Triangle)
    } else {
        img
    };
    let out = render(&scaled, params);
    let mut buf = Vec::new();
    let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, 90);
    enc.encode_image(&out).map_err(|e| e.to_string())?;
    Ok(buf)
}

pub fn render_at(path: &std::path::Path, params: &EditParams, max_side: u32) -> Result<RgbImage, String> {
    let img = load_full(path)?;
    let scaled = if img.width().max(img.height()) > max_side {
        img.resize(max_side, max_side, image::imageops::FilterType::Triangle)
    } else {
        img
    };
    Ok(render(&scaled, params))
}

pub fn encode_jpeg(img: &RgbImage, quality: u8) -> Result<Vec<u8>, String> {
    let mut buf = Vec::new();
    let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, quality.clamp(50, 100));
    enc.encode_image(img).map_err(|e| e.to_string())?;
    Ok(buf)
}

/// 未编辑的原图预览（对比用的「原图」也走这里）
pub fn raw_preview_jpeg(path: &std::path::Path, max_side: u32) -> Result<Vec<u8>, String> {
    let img = load_full(path)?;
    let scaled = if img.width().max(img.height()) > max_side {
        img.resize(max_side, max_side, image::imageops::FilterType::Triangle)
    } else {
        img
    };
    encode_jpeg(&scaled.to_rgb8(), 90)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_curves_are_linear() {
        let lut = curve_lut(&[]);
        for i in [0usize, 64, 128, 255] {
            assert!((lut[i] - i as f32).abs() < 1.0);
        }
    }

    #[test]
    fn curve_points_bend() {
        let lut = curve_lut(&[[0.0, 0.0], [128.0, 180.0], [255.0, 255.0]]);
        assert!(lut[128] > 160.0);
    }

    #[test]
    fn hsl_band_shifts_hue() {
        let mut bands = [[0.0f32; 3]; 8];
        bands[0] = [100.0, 0.0, 0.0]; // 红色
        let (mut r, mut g, mut b) = (0.9, 0.1, 0.1);
        apply_hsl(&mut r, &mut g, &mut b, &bands);
        assert!(g > 0.1, "红色带应产生色相偏移");
    }

    #[test]
    fn params_default_is_identity_hash_stable() {
        let p = EditParams::default();
        let json = serde_json::to_string(&p).unwrap();
        assert_eq!(params_hash(&json), params_hash(&json));
        assert_eq!(params_hash(&json).len(), 16);
    }

    #[test]
    fn geometry_crop_is_applied() {
        let img = DynamicImage::ImageRgb8(RgbImage::from_pixel(100, 50, image::Rgb([10, 20, 30])));
        let g = Geometry {
            crop: Some([0.5, 0.0, 0.5, 1.0]),
            ..Default::default()
        };
        let out = apply_geometry(&img, &g);
        assert_eq!((out.width(), out.height()), (50, 50));
    }

    #[test]
    fn render_is_pure_for_default_params() {
        let img = DynamicImage::ImageRgb8(RgbImage::from_fn(8, 8, |x, y| {
            image::Rgb([(x * 30) as u8, (y * 30) as u8, 100])
        }));
        let p = EditParams::default();
        let out = render(&img, &p);
        assert_eq!(out.width(), 8);
        assert_eq!(out.get_pixel(0, 0)[2], 100);
    }

    #[test]
    fn raw_preview_scales_and_encodes() {
        let dir = std::env::temp_dir().join("camerag-raw-test");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("raw.jpg");
        RgbImage::from_fn(64, 48, |x, y| image::Rgb([(x * 4) as u8, (y * 5) as u8, 90]))
            .save(&path)
            .unwrap();

        let bytes = raw_preview_jpeg(&path, 32).unwrap();
        let decoded = image::load_from_memory(&bytes).unwrap();
        assert!(decoded.width() <= 32 && decoded.height() <= 32);
        assert!(decoded.width() >= 32 || decoded.height() >= 32);

        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_dir(&dir);
    }

    #[test]
    fn preview_jpeg_encodes_real_file() {
        let dir = std::env::temp_dir().join("camerag-edit-test");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("sample.jpg");
        let img = RgbImage::from_fn(64, 48, |x, y| {
            image::Rgb([(x * 4) as u8, (y * 5) as u8, 128])
        });
        img.save(&path).unwrap();

        let mut params = EditParams::default();
        params.basic.exposure = 0.5;
        params.basic.contrast = 10.0;
        params.effects.vignette = -20.0;
        let bytes = preview_jpeg(&path, &params, 256).unwrap();
        assert!(bytes.len() > 100);
        assert_eq!(&bytes[..2], &[0xff, 0xd8], "应当是 JPEG");
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_dir(&dir);
    }
}
