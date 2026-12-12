//! XMP 关键字段：设备型号与全景标记。
//!
//! 大疆把机型写在 `drone-dji:Model`，GoPro / Insta360 也会写 XMP；
//! 这里只做「取属性值」这类轻量解析，不追求完整 RDF 支持。

use std::io::Read;
use std::path::Path;

#[derive(Debug, Clone, Default)]
pub struct XmpInfo {
    pub model: Option<String>,
    pub panorama: bool,
}

/// 只读文件头部的 `budget` 字节：JPEG 的 XMP 在 APP1 里，RAW 的会靠后一些。
pub fn read(path: &Path, budget: u64) -> Option<XmpInfo> {
    if budget == 0 {
        return None;
    }
    let mut file = std::fs::File::open(path).ok()?;
    let mut buf = vec![0u8; budget as usize];
    let n = file.read(&mut buf).ok()?;
    buf.truncate(n);

    if !buf.windows(5).any(|w| w == b"<?xpa") && !buf.windows(9).any(|w| w == b"<x:xmpmet") {
        return None;
    }

    let text = String::from_utf8_lossy(&buf);

    let model = ["drone-dji:Model", "tiff:Model", "CameraModelName", "devicedata:Model"]
        .iter()
        .find_map(|key| attribute(&text, key));

    let panorama = text.contains("equirectangular")
        || text.contains("GPano:UsePanoramaViewer=\"True\"")
        || text.contains("GImage:UsePanoramaViewer=\"True\"");

    if model.is_none() && !panorama {
        return None;
    }

    Some(XmpInfo { model, panorama })
}

fn attribute(text: &str, key: &str) -> Option<String> {
    let mut from = 0usize;
    while let Some(idx) = text[from..].find(key) {
        let abs = from + idx;
        let rest = text[abs + key.len()..].trim_start();
        if let Some(rest) = rest.strip_prefix('=') {
            let rest = rest.trim_start();
            let rest = rest.strip_prefix('"')?;
            if let Some(end) = rest.find('"') {
                let value = rest[..end].trim();
                if !value.is_empty() {
                    return Some(value.to_string());
                }
            }
        }
        from = abs + key.len();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_dji_model() {
        let text = r#"<rdf:Description drone-dji:Model="Mavic 3" tiff:Model="FC3411"/>"#;
        assert_eq!(attribute(text, "drone-dji:Model").as_deref(), Some("Mavic 3"));
    }

    #[test]
    fn missing_attribute_is_none() {
        assert!(attribute("<x/>", "drone-dji:Model").is_none());
    }
}
