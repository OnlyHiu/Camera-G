pub mod exif;
pub mod filename;
pub mod fingerprint;
pub mod kind;
pub mod video;
pub mod xmp;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::Path;

/// 支持整理的图片扩展名（小写，不含点号）
pub const IMAGE_EXTS: &[&str] = &[
    "jpg", "jpeg", "png", "gif", "webp", "bmp", "tif", "tiff", "heic", "heif", "avif", "dng",
    "arw", "cr2", "cr3", "nef", "orf", "raf", "rw2", "pef",
];

/// 支持整理的视频扩展名（同样按拍摄/文件名日期归档）
pub const VIDEO_EXTS: &[&str] = &[
    "mp4", "mov", "m4v", "avi", "mkv", "webm", "3gp", "wmv", "flv", "mpg", "mpeg", "mts", "m2ts",
];

/// 支持生成缩略图的扩展名（image crate 解码器支持范围）
pub const THUMB_EXTS: &[&str] = &["jpg", "jpeg", "png", "gif", "webp", "bmp"];

/// 日期来源标识
pub const SRC_EXIF: &str = "exif";
pub const SRC_FILENAME: &str = "filename";
pub const SRC_MODIFIED: &str = "modified";
pub const SRC_NONE: &str = "none";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PhotoEntry {
    pub id: String,
    pub path: String,
    pub file_name: String,
    pub stem: String,
    pub ext: String,
    pub size: u64,
    pub modified: String,
    pub shot_time: Option<String>,
    pub date_source: String,
    pub camera: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub has_exif: bool,
    /// 是否支持生成缩略图（视频/RAW 为 false，前端直接显示占位块）
    pub thumb: bool,
}

impl PhotoEntry {
    pub fn from_path(path: &Path, size: u64, modified_secs: i64) -> Self {
        let file_name = path
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        let ext = path
            .extension()
            .map(|s| s.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let full = path.to_string_lossy().to_string();

        Self {
            id: photo_id(&full),
            path: full,
            file_name,
            stem,
            ext,
            size,
            modified: crate::metadata::exif::format_unix_local(modified_secs),
            shot_time: None,
            date_source: SRC_NONE.to_string(),
            camera: None,
            width: None,
            height: None,
            has_exif: false,
            thumb: can_thumbnail(path),
        }
    }
}

/// 稳定的路径标识：用于前端列表 key、缓存与撤销日志关联
pub fn photo_id(path: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(path.as_bytes());
    let out = hasher.finalize();
    let mut s = String::with_capacity(16);
    for b in out.iter().take(8) {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

pub fn is_image(path: &Path) -> bool {
    ext_of(path)
        .map(|e| IMAGE_EXTS.contains(&e.as_str()))
        .unwrap_or(false)
}

pub fn is_video(path: &Path) -> bool {
    ext_of(path)
        .map(|e| VIDEO_EXTS.contains(&e.as_str()))
        .unwrap_or(false)
}

/// 扫描范围：图片 + 视频（策略引擎不区分媒体类型，都按时间归档）
pub fn is_media(path: &Path) -> bool {
    is_image(path) || is_video(path)
}

pub fn can_thumbnail(path: &Path) -> bool {
    ext_of(path)
        .map(|e| THUMB_EXTS.contains(&e.as_str()))
        .unwrap_or(false)
}

fn ext_of(path: &Path) -> Option<String> {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_lowercase())
}

/// 路径是否指向同一位置（Windows 大小写不敏感；两边都存在时再比对规范化路径）
///
/// Windows 上 `D:\Out\x.jpg` 与 `d:\out\X.JPG` 是同一个文件，若用 `Path` 的
/// 大小写敏感相等比较，会把"已就位"的文件误判为需要改名搬动。
pub fn same_path(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    #[cfg(windows)]
    {
        if a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase() {
            return true;
        }
    }
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(x), Ok(y)) => {
            #[cfg(windows)]
            {
                return x.to_string_lossy().to_lowercase() == y.to_string_lossy().to_lowercase();
            }
            #[cfg(not(windows))]
            {
                return x == y;
            }
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn video_extensions_are_media_but_not_thumbnailable() {
        for ext in ["mp4", "mov", "mkv", "avi", "webm"] {
            let name = format!("v.{ext}");
            let p = Path::new(&name);
            assert!(is_video(p), "{ext} 应被识别为视频");
            assert!(is_media(p), "{ext} 应进入扫描范围");
            assert!(!is_image(p), "{ext} 不是图片");
            assert!(!can_thumbnail(p), "{ext} 不应请求缩略图");
        }
    }

    #[test]
    fn image_extensions_are_media_and_thumbnailable() {
        let p = Path::new("a.JPG");
        assert!(is_image(p));
        assert!(is_media(p));
        assert!(can_thumbnail(p));
        assert!(!is_video(p));
    }

    #[test]
    fn unknown_and_empty_extension_are_excluded() {
        for name in ["notes.txt", "archive.zip", "noext", "a.docx"] {
            assert!(!is_media(Path::new(name)), "{name} 不应进入扫描范围");
        }
    }

    #[test]
    fn raw_images_are_media_without_thumbnail() {
        let p = Path::new("raw.nef");
        assert!(is_image(p));
        assert!(is_media(p));
        assert!(!can_thumbnail(p), "RAW 不在 image crate 解码范围内");
    }
}
