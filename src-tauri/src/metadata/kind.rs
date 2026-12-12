//! 格式与设备识别：把扩展名 + 相机型号归到「类别 / 设备」两个维度。
//! 其中一些列表项是给后续阶段（侧车文件、原生解码判断）预留的。
#![allow(dead_code)]

use crate::metadata::{IMAGE_EXTS, VIDEO_EXTS};

/// 相机 RAW（参与索引，缩略图靠内嵌预览或系统解码器）
pub const RAW_EXTS: &[&str] = &[
    "dng", "arw", "cr2", "cr3", "nef", "nrw", "orf", "raf", "rw2", "pef", "srw", "gpr", "3fr",
    "erf", "mef", "mos", "mrw", "x3f",
];

/// 不作为独立条目显示、但属于同一素材的附属文件
pub const SIDECAR_EXTS: &[&str] = &["srt", "lrf", "thm", "aae", "xmp", "dop", "lrv"];

/// 图片解码器（image crate）直接支持的格式
pub const NATIVE_EXTS: &[&str] = &["jpg", "jpeg", "png", "gif", "webp", "bmp"];

/// 可能自带 JPEG 预览的容器
pub const EMBEDDED_EXTS: &[&str] = &[
    "dng", "arw", "cr2", "cr3", "nef", "nrw", "orf", "raf", "rw2", "pef", "srw", "gpr", "3fr",
    "erf", "mef", "mos", "mrw", "x3f", "heic", "heif", "avif", "tif", "tiff",
];

pub fn kind_of(ext: &str) -> &'static str {
    if VIDEO_EXTS.contains(&ext) {
        "video"
    } else if RAW_EXTS.contains(&ext) {
        "raw"
    } else {
        "image"
    }
}

pub fn is_media_ext(ext: &str) -> bool {
    IMAGE_EXTS.contains(&ext) || VIDEO_EXTS.contains(&ext)
}

pub fn is_sidecar_ext(ext: &str) -> bool {
    SIDECAR_EXTS.contains(&ext)
}

pub fn is_native(ext: &str) -> bool {
    NATIVE_EXTS.contains(&ext)
}

pub fn has_embedded_preview(ext: &str) -> bool {
    EMBEDDED_EXTS.contains(&ext)
}

/// 设备归类：优先看相机型号，其次看扩展名特征。
pub fn device_of(ext: &str, camera: Option<&str>) -> String {
    let cam = camera.unwrap_or("").to_lowercase();
    let hit = |keys: &[&str]| keys.iter().any(|k| cam.contains(k));

    let by_camera = if hit(&["dji", "mavic", "phantom", "inspire", "osmo", "mini 3", "mini 4", "air 2", "air 3", "avata"]) {
        Some("dji")
    } else if hit(&["apple", "iphone", "ipad"]) {
        Some("apple")
    } else if hit(&["gopro", "hero1", "hero9", "hero10", "hero11", "hero12", "max"]) {
        Some("gopro")
    } else if hit(&["insta360", "one x", "one r", "x3", "x4"]) {
        Some("insta360")
    } else if hit(&[
        "sony", "canon", "nikon", "fujifilm", "panasonic", "olympus", "om digital", "leica",
        "hasselblad", "pentax", "ricoh", "sigma", "dji",
    ]) {
        Some("camera")
    } else {
        None
    };

    if let Some(d) = by_camera {
        return d.to_string();
    }

    match ext {
        "insv" | "insp" => "insta360".to_string(),
        "gpr" | "360" => "gopro".to_string(),
        "heic" | "heif" | "mov" if camera.is_none() => String::new(),
        _ => String::new(),
    }
}

/// 全景判定：宽高比 > 2.2（球面/接片），与 XMP 的 equirectangular 互为补充。
pub fn is_panorama(width: Option<u32>, height: Option<u32>) -> bool {
    match (width, height) {
        (Some(w), Some(h)) if h > 0 => w as f64 / h as f64 > 2.2,
        _ => false,
    }
}

/// 相机在 UI 上的短名（DJI Mavic 3 → DJI Mavic 3；Apple 型号去掉冗余前缀）
pub fn short_camera(camera: &str) -> String {
    camera.trim().trim_start_matches("SONY ").to_string()
}
