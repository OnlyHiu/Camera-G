use crate::metadata::{PhotoEntry, SRC_EXIF};
use chrono::{DateTime, Local, NaiveDateTime, Utc};
use std::path::Path;

/// EXIF 主元数据（时间 / 相机 / 尺寸）
#[derive(Debug, Clone, Default)]
pub struct ExifInfo {
    pub shot_time: Option<NaiveDateTime>,
    pub camera: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

/// EXIF 方向（1–8），读取失败按 1 处理
pub fn orientation(path: &Path) -> Option<u16> {
    let file = std::fs::File::open(path).ok()?;
    let mut reader = std::io::BufReader::new(file);
    let exif = exif::Reader::new()
        .read_from_container(&mut reader)
        .ok()?;
    let field = exif.get_field(exif::Tag::Orientation, exif::In::PRIMARY)?;
    field.value.get_uint(0).map(|v| v as u16).filter(|v| (1..=8).contains(v))
}

/// 解析图片的 EXIF；读取失败或无 EXIF 段时返回 None
pub fn read(path: &Path) -> Option<ExifInfo> {
    let file = std::fs::File::open(path).ok()?;
    let mut reader = std::io::BufReader::new(file);
    let file = exif::Reader::new();
    let exif = file.read_from_container(&mut reader).ok()?;

    let mut info = ExifInfo::default();

    // 拍摄时间：DateTimeOriginal -> DateTimeDigitized -> DateTime
    for tag in [exif::Tag::DateTimeOriginal, exif::Tag::DateTimeDigitized] {
        if let Some(v) = field_str(&exif, tag) {
            if let Some(t) = parse_exif_time(&v) {
                info.shot_time = Some(t);
                break;
            }
        }
    }
    if info.shot_time.is_none() {
        if let Some(v) = field_str(&exif, exif::Tag::DateTime) {
            info.shot_time = parse_exif_time(&v);
        }
    }

    // 相机型号
    let make = field_str(&exif, exif::Tag::Make);
    let model = field_str(&exif, exif::Tag::Model);
    info.camera = match (make, model) {
        (Some(m), Some(mo)) => Some(merge_camera(&m, &mo)),
        (None, Some(mo)) => Some(mo),
        (Some(m), None) => Some(m),
        (None, None) => None,
    };

    info.width = field_u32(&exif, exif::Tag::PixelXDimension)
        .or_else(|| field_u32(&exif, exif::Tag::ImageWidth));
    info.height = field_u32(&exif, exif::Tag::PixelYDimension);

    Some(info)
}

fn merge_camera(make: &str, model: &str) -> String {
    let make = make.trim();
    let model = model.trim();
    if model.is_empty() {
        make.to_string()
    } else if make.is_empty() {
        model.to_string()
    } else if model.to_lowercase().starts_with(&make.to_lowercase()) {
        model.to_string()
    } else {
        format!("{make} {model}")
    }
}

fn field_str(reader: &exif::Exif, tag: exif::Tag) -> Option<String> {
    let field = reader.get_field(tag, exif::In::PRIMARY)?;
    match &field.value {
        exif::Value::Ascii(parts) => {
            let raw: Vec<u8> = parts.iter().flatten().copied().collect();
            let s = String::from_utf8_lossy(&raw)
                .trim_end_matches('\0')
                .trim()
                .to_string();
            if s.is_empty() {
                None
            } else {
                Some(s)
            }
        }
        _ => None,
    }
}

fn field_u32(reader: &exif::Exif, tag: exif::Tag) -> Option<u32> {
    let field = reader.get_field(tag, exif::In::PRIMARY)?;
    match &field.value {
        exif::Value::Long(v) => v.first().copied(),
        exif::Value::Short(v) => v.first().map(|x| *x as u32),
        exif::Value::SLong(v) => v.first().copied().filter(|x| *x > 0).map(|x| x as u32),
        exif::Value::SShort(v) => v.first().copied().filter(|x| *x > 0).map(|x| x as u32),
        exif::Value::Rational(v) => v.first().and_then(|r| {
            if r.denom == 0 {
                None
            } else {
                Some(r.num / r.denom)
            }
        }),
        _ => None,
    }
}

/// EXIF 时间字符串解析，兼容 `2024:01:02 03:04:05` 及尾部时区偏移
pub fn parse_exif_time(raw: &str) -> Option<NaiveDateTime> {
    let s = raw.trim().trim_end_matches('\0').trim();
    if s.is_empty() {
        return None;
    }
    // 去掉尾部时区/子秒，例如 "2024:01:02 03:04:05+08:00"、"2024:01:02 03:04:05.123"
    let mut head: String = s.chars().take(19).collect();
    if let Some(pos) = head.find(['T', ' ']) {
        head.replace_range(pos..pos + 1, " ");
    }
    for fmt in ["%Y:%m:%d %H:%M:%S", "%Y:%m:%d %H:%M", "%Y:%m:%d"] {
        if let Ok(t) = NaiveDateTime::parse_from_str(&head, fmt) {
            return Some(t);
        }
        if let Ok(d) = chrono::NaiveDate::parse_from_str(&head, fmt) {
            return d.and_hms_opt(0, 0, 0);
        }
    }
    None
}

/// Unix 秒 → 本地 naive 时间字符串
///
/// 与 EXIF、文件名两个来源保持**同一格式（`YYYY-MM-DDTHH:MM:SS`）与时区（本地）**，
/// 否则 mtime 兜底会把东八区凌晨的照片归到前一天的 `{Y}/{YM}`。
pub fn format_unix_local(secs: i64) -> String {
    DateTime::<Utc>::from_timestamp(secs, 0)
        .map(|t| t.with_timezone(&Local).format("%Y-%m-%dT%H:%M:%S").to_string())
        .unwrap_or_default()
}

/// 把 EXIF 信息合并进 PhotoEntry（第一级兜底：EXIF）
pub fn apply(entry: &mut PhotoEntry, info: ExifInfo) {
    entry.has_exif = true;
    if let Some(t) = info.shot_time {
        entry.shot_time = Some(t.format("%Y-%m-%dT%H:%M:%S").to_string());
        entry.date_source = SRC_EXIF.to_string();
    }
    if info.camera.is_some() {
        entry.camera = info.camera;
    }
    if info.width.is_some() {
        entry.width = info.width;
    }
    if info.height.is_some() {
        entry.height = info.height;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_standard_exif_time() {
        let t = parse_exif_time("2024:03:09 15:04:05").unwrap();
        assert_eq!(t.format("%Y-%m-%d %H:%M:%S").to_string(), "2024-03-09 15:04:05");
    }

    #[test]
    fn parses_with_offset_and_subseconds() {
        let t = parse_exif_time("2024:03:09 15:04:05+08:00").unwrap();
        assert_eq!(t.format("%H:%M:%S").to_string(), "15:04:05");
        let t = parse_exif_time("2024:03:09 15:04:05.123").unwrap();
        assert_eq!(t.format("%H:%M:%S").to_string(), "15:04:05");
    }

    #[test]
    fn rejects_garbage() {
        assert!(parse_exif_time("").is_none());
        assert!(parse_exif_time("0000:00:00 00:00:00").is_none());
    }

    #[test]
    fn camera_merge() {
        assert_eq!(merge_camera("SONY", "ILCE-7M4"), "SONY ILCE-7M4");
        assert_eq!(merge_camera("SONY", "SONY ILCE-7M4"), "SONY ILCE-7M4");
        assert_eq!(merge_camera("", "Canon R5"), "Canon R5");
    }
}
