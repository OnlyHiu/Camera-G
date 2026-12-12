//! T1：原生解码（image crate），按 EXIF 方向旋正。

use crate::metadata::exif;
use image::imageops::FilterType;
use image::{DynamicImage, ImageReader};
use std::path::Path;

pub fn native(path: &Path, width: u32) -> Result<Vec<u8>, String> {
    // JPEG 走缩放解码：24 MP 原图在 1/8 尺度下直接出像素，
    // 比完整解码再缩放快一个数量级，也几乎不占内存。
    if let Some(bytes) = jpeg_scaled(path, width) {
        return Ok(bytes);
    }

    let mut reader = ImageReader::open(path)
        .map_err(|e| e.to_string())?
        .with_guessed_format()
        .map_err(|e| e.to_string())?;

    // 现代相机 / 手机常见 24–45 MP：64 MB 上限会把大图直接判死。
    // 320 MB 足够放下 45 MP 的 RGB 缓冲，配合缩略图并发 3 路，峰值可控。
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(20000);
    limits.max_image_height = Some(20000);
    limits.max_alloc = Some(320 * 1024 * 1024);
    reader.limits(limits);

    let img = reader.decode().map_err(|e| e.to_string())?;
    let img = orient(img, exif::orientation(path).unwrap_or(1));
    resize_encode(img, width)
}

fn jpeg_scaled(path: &Path, width: u32) -> Option<Vec<u8>> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_lowercase())
        .unwrap_or_default();
    if ext != "jpg" && ext != "jpeg" {
        return None;
    }

    let file = std::fs::File::open(path).ok()?;
    let mut decoder = jpeg_decoder::Decoder::new(std::io::BufReader::new(file));
    decoder.read_info().ok()?;

    // 让解码器按最小的 1/8、1/4、1/2 或 1 倍出图，再用普通重采样收尾。
    // 24 MP 原图通常落在 1/8，只需解 750×500，耗时从几百毫秒降到几十毫秒。
    let req_w = width.min(65535) as u16;
    let req_h = (width.saturating_mul(2)).min(65535) as u16;
    let (w, h) = decoder.scale(req_w, req_h).ok()?;
    let (w, h) = (w as u32, h as u32);
    if w == 0 || h == 0 {
        return None;
    }

    let pixels = decoder.decode().ok()?;
    let img = if pixels.len() == (w as usize) * (h as usize) * 3 {
        image::DynamicImage::ImageRgb8(image::RgbImage::from_raw(w, h, pixels)?)
    } else if pixels.len() == (w as usize) * (h as usize) {
        image::DynamicImage::ImageLuma8(image::GrayImage::from_raw(w, h, pixels)?)
    } else {
        return None;
    };

    let img = orient(img, exif::orientation(path).unwrap_or(1));
    resize_encode(img, width).ok()
}

/// EXIF 方向 1–8
pub fn orient(img: DynamicImage, orientation: u16) -> DynamicImage {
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

/// 等比缩到目标宽度并编码 JPEG
pub fn resize_encode(img: DynamicImage, width: u32) -> Result<Vec<u8>, String> {
    let (w, h) = (img.width(), img.height());
    if w == 0 || h == 0 {
        return Err("空图像".to_string());
    }

    let out = if w > width {
        let nh = ((h as f64) * (width as f64) / (w as f64)).round().max(1.0) as u32;
        img.resize_exact(width, nh, FilterType::Triangle)
    } else {
        img
    };

    let rgb = out.to_rgb8();
    let mut buf: Vec<u8> = Vec::new();
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, 82);
    encoder.encode_image(&rgb).map_err(|e| e.to_string())?;
    Ok(buf)
}
