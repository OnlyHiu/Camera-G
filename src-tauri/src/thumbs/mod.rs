//! 缩略图五级管线
//!
//! T1 原生解码 → T2 内嵌预览 → T3 系统缩略图 → T4 ffmpeg 抽帧 → 失败则给占位。
//! 每级都返回可解释的错误，前端据此显示扩展名占位而不是白块。

pub mod cache;
mod decode;
mod embedded;
mod ffmpeg;
#[cfg(windows)]
mod shell;

pub use cache::ThumbCache;

use crate::catalog::model::Asset;
use crate::metadata::kind;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

/// 同时最多做 3 张缩略图：45 MP 解码峰值约 150 MB，再多会顶到内存
const MAX_CONCURRENCY: usize = 3;

static ACTIVE: AtomicUsize = AtomicUsize::new(0);

struct Slot;

impl Drop for Slot {
    fn drop(&mut self) {
        ACTIVE.fetch_sub(1, Ordering::SeqCst);
    }
}

fn acquire() -> Slot {
    loop {
        let current = ACTIVE.load(Ordering::SeqCst);
        if current < MAX_CONCURRENCY
            && ACTIVE
                .compare_exchange(current, current + 1, Ordering::SeqCst, Ordering::SeqCst)
                .is_ok()
        {
            return Slot;
        }
        std::thread::sleep(std::time::Duration::from_millis(8));
    }
}

pub fn snap_width(width: u32) -> u32 {
    match width {
        0..=320 => 320,
        321..=640 => 640,
        641..=1600 => 1600,
        _ => 2560,
    }
}

pub fn generate(asset: &Asset, width: u32, cache: &ThumbCache) -> Result<Vec<u8>, String> {
    let _slot = acquire();
    generate_inner(asset, width, cache)
}

fn generate_inner(asset: &Asset, width: u32, cache: &ThumbCache) -> Result<Vec<u8>, String> {
    let width = snap_width(width);
    let key = if asset.fingerprint.is_empty() {
        asset.id.as_str()
    } else {
        asset.fingerprint.as_str()
    };

    if let Some(bytes) = cache.get(key, width) {
        return Ok(bytes);
    }

    let path = Path::new(&asset.path);
    let mut errors: Vec<String> = Vec::new();

    if asset.kind == "video" {
        // 系统缩略图通常几十毫秒；ffmpeg 起进程较慢，作为回退
        #[cfg(windows)]
        if let Some(bytes) = shell::system_thumbnail(path, width) {
            cache.put(key, width, &bytes)?;
            return Ok(bytes);
        }
        #[cfg(windows)]
        errors.push("系统缩略图不可用".to_string());

        if let Some(bytes) = ffmpeg::poster(path, width) {
            cache.put(key, width, &bytes)?;
            return Ok(bytes);
        }
        errors.push("ffmpeg 抽帧失败或未安装".to_string());
    } else if kind::is_native(&asset.ext) {
        // 原生格式：T1 最快（JPEG 走缩放解码，几十毫秒），失败再借系统解码器
        match decode::native(path, width) {
            Ok(bytes) => {
                cache.put(key, width, &bytes)?;
                return Ok(bytes);
            }
            Err(e) => errors.push(format!("原生解码: {e}")),
        }

        #[cfg(windows)]
        if let Some(bytes) = shell::system_thumbnail(path, width) {
            cache.put(key, width, &bytes)?;
            return Ok(bytes);
        }
        #[cfg(windows)]
        errors.push("系统缩略图不可用".to_string());
    } else {
        // HEIC / RAW / TIFF：先抽内嵌预览（纯 Rust、不依赖系统），再问系统解码器
        if kind::has_embedded_preview(&asset.ext) {
            match embedded::extract(path, width) {
                Ok(bytes) => {
                    cache.put(key, width, &bytes)?;
                    return Ok(bytes);
                }
                Err(e) => errors.push(format!("内嵌预览: {e}")),
            }
        }

        #[cfg(windows)]
        if let Some(bytes) = shell::system_thumbnail(path, width) {
            cache.put(key, width, &bytes)?;
            return Ok(bytes);
        }
        #[cfg(windows)]
        errors.push("系统缩略图不可用".to_string());

        if let Ok(bytes) = decode::native(path, width) {
            cache.put(key, width, &bytes)?;
            return Ok(bytes);
        }
    }

    Err(match asset.ext.as_str() {
        "heic" | "heif" | "avif" => format!(
            "HEIF 预览不可用：安装系统的 HEIF 图像扩展后可显示（{}）",
            errors.join("；")
        ),
        "dng" | "arw" | "cr2" | "cr3" | "nef" | "orf" | "raf" | "rw2" | "pef" | "gpr" => {
            format!("RAW 预览不可用（{}）", errors.join("；"))
        }
        "insv" | "insp" => "Insta360 原始文件没有通用预览，可双击用外部播放器打开".to_string(),
        _ if asset.kind == "video" => format!("视频封面不可用（{}）", errors.join("；")),
        _ => format!("无法解码（{}）", errors.join("；")),
    })
}

/// 单文件格式诊断：每一级分别试一次，返回可读结果
pub fn diagnose(path: &Path) -> Vec<(String, String)> {
    let mut out = Vec::new();

    match decode::native(path, 320) {
        Ok(bytes) => out.push(("T1 原生解码".to_string(), format!("成功 {} 字节", bytes.len()))),
        Err(e) => out.push(("T1 原生解码".to_string(), format!("失败：{e}"))),
    }

    match embedded::extract(path, 320) {
        Ok(bytes) => out.push(("T2 内嵌预览".to_string(), format!("成功 {} 字节", bytes.len()))),
        Err(e) => out.push(("T2 内嵌预览".to_string(), format!("失败：{e}"))),
    }

    #[cfg(windows)]
    match shell::system_thumbnail(path, 320) {
        Some(bytes) => out.push(("T3 系统缩略图".to_string(), format!("成功 {} 字节", bytes.len()))),
        None => out.push(("T3 系统缩略图".to_string(), "失败：系统未返回缩略图".to_string())),
    }

    match ffmpeg::poster(path, 320) {
        Some(bytes) => out.push(("T4 ffmpeg".to_string(), format!("成功 {} 字节", bytes.len()))),
        None => out.push((
            "T4 ffmpeg".to_string(),
            format!(
                "不可用：{}",
                ffmpeg::which_ffmpeg()
                    .map(|p| p.to_string_lossy().to_string())
                    .unwrap_or_else(|| "未找到 ffmpeg".to_string())
            ),
        )),
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::model::Asset;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static SEQ: AtomicUsize = AtomicUsize::new(0);

    #[test]
    fn snap_width_keeps_2560_preview_tier() {
        assert_eq!(snap_width(320), 320);
        assert_eq!(snap_width(500), 640);
        assert_eq!(snap_width(1600), 1600);
        assert_eq!(snap_width(2560), 2560);
        assert_eq!(snap_width(4096), 2560);
    }

    fn temp_dir() -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!(
            "camerag-thumb-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    fn write_jpeg(path: &std::path::Path, w: u32, h: u32) {
        let img = image::RgbImage::from_fn(w, h, |x, y| {
            image::Rgb([(x % 256) as u8, (y % 256) as u8, 90])
        });
        image::DynamicImage::ImageRgb8(img)
            .save_with_format(path, image::ImageFormat::Jpeg)
            .unwrap();
    }

    #[test]
    fn native_tier_generates_and_caches() {
        let dir = temp_dir();
        let file = dir.join("a.jpg");
        write_jpeg(&file, 800, 600);

        let asset = Asset {
            path: file.to_string_lossy().to_string(),
            kind: "image".into(),
            ext: "jpg".into(),
            fingerprint: "fp-native".into(),
            ..Asset::default()
        };
        let cache = ThumbCache::new(dir.join("thumbs"));

        let bytes = generate(&asset, 320, &cache).unwrap();
        assert_eq!(&bytes[..2], &[0xFF, 0xD8], "应返回 JPEG");
        assert!(cache.get("fp-native", 320).is_some(), "应落盘缓存");
        assert_eq!(bytes, generate(&asset, 320, &cache).unwrap(), "二次命中缓存");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn embedded_preview_tier_extracts_raw() {
        let dir = temp_dir();
        let jpeg_path = dir.join("preview.jpg");
        write_jpeg(&jpeg_path, 640, 480);
        let jpeg = std::fs::read(&jpeg_path).unwrap();

        let raw_path = dir.join("shot.dng");
        let mut fake = vec![0u8; 4096];
        fake.extend_from_slice(&jpeg);
        fake.extend_from_slice(b"tail");
        std::fs::write(&raw_path, &fake).unwrap();

        let asset = Asset {
            path: raw_path.to_string_lossy().to_string(),
            kind: "raw".into(),
            ext: "dng".into(),
            fingerprint: "fp-raw".into(),
            ..Asset::default()
        };
        let cache = ThumbCache::new(dir.join("thumbs"));
        let bytes = generate(&asset, 320, &cache).unwrap();
        assert_eq!(&bytes[..2], &[0xFF, 0xD8]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unsupported_format_returns_hint() {
        let dir = temp_dir();
        let file = dir.join("x.bin");
        std::fs::write(&file, b"nothing").unwrap();

        let asset = Asset {
            path: file.to_string_lossy().to_string(),
            kind: "image".into(),
            ext: "bin".into(),
            fingerprint: "fp-bin".into(),
            ..Asset::default()
        };
        let cache = ThumbCache::new(dir.join("thumbs"));
        let err = generate(&asset, 320, &cache).unwrap_err();
        assert!(err.contains("无法解码"), "unexpected: {err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 24 MP 单反 / 手机原图的解码耗时基线（手动运行：cargo test -- --ignored）
    #[test]
    #[ignore = "生成 24MP 样本较慢"]
    fn large_24mp_thumbnail_is_fast_enough() {
        use std::time::Instant;

        let dir = temp_dir();
        let file = dir.join("big.jpg");
        let img = image::RgbImage::from_fn(6000, 4000, |x, y| {
            image::Rgb([(x % 256) as u8, (y % 256) as u8, 120])
        });
        image::DynamicImage::ImageRgb8(img)
            .save_with_format(&file, image::ImageFormat::Jpeg)
            .unwrap();

        let asset = Asset {
            path: file.to_string_lossy().to_string(),
            kind: "image".into(),
            ext: "jpg".into(),
            fingerprint: "fp-big".into(),
            ..Asset::default()
        };
        let cache = ThumbCache::new(dir.join("thumbs"));

        let started = Instant::now();
        let bytes = generate(&asset, 320, &cache).unwrap();
        let elapsed = started.elapsed();
        eprintln!("24MP thumbnail: {:?}, {} bytes", elapsed, bytes.len());

        assert!(bytes.len() > 1000);
        assert!(elapsed.as_millis() < 3000, "单张 24MP 缩略图过慢: {elapsed:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
