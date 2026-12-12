//! T2：内嵌预览抽取。
//!
//! DNG / ARW / CR3 / NEF / RAF 等容器里几乎都嵌了一段 JPEG 预览；
//! 直接抽它比完整解码快得多，也不用背 libraw 的依赖与编译成本。

use std::io::Read;
use std::path::Path;

const MAX_SCAN: u64 = 32 * 1024 * 1024;
const MIN_PREVIEW: usize = 6 * 1024;

pub fn extract(path: &Path, width: u32) -> Result<Vec<u8>, String> {
    let data = read_head(path, MAX_SCAN)?;
    let jpeg = largest_jpeg(&data).ok_or_else(|| "未找到内嵌预览".to_string())?;
    let img = image::load_from_memory_with_format(jpeg, image::ImageFormat::Jpeg)
        .map_err(|e| e.to_string())?;
    super::decode::resize_encode(img, width)
}

fn read_head(path: &Path, cap: u64) -> Result<Vec<u8>, String> {
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut buf = Vec::new();
    file.take(cap)
        .read_to_end(&mut buf)
        .map_err(|e| e.to_string())?;
    Ok(buf)
}

/// 找出文件里最大的一段 JPEG（SOI…EOI）
pub fn largest_jpeg(data: &[u8]) -> Option<&[u8]> {
    let mut best: Option<(usize, usize)> = None;
    let mut i = 0usize;
    while i + 3 < data.len() {
        if data[i] == 0xFF && data[i + 1] == 0xD8 && data[i + 2] == 0xFF {
            let mut j = i + 3;
            while j + 1 < data.len() {
                if data[j] == 0xFF && data[j + 1] == 0xD9 {
                    break;
                }
                j += 1;
            }
            if j + 1 < data.len() {
                let end = j + 2;
                let len = end - i;
                if len >= MIN_PREVIEW && best.map(|(s, e)| len > e - s).unwrap_or(true) {
                    best = Some((i, end));
                }
                i = end;
                continue;
            }
        }
        i += 1;
    }
    best.map(|(s, e)| &data[s..e])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_largest_embedded_jpeg() {
        let small = {
            let mut v = vec![0xFF, 0xD8, 0xFF, 0xE0];
            v.extend(vec![0u8; MIN_PREVIEW]);
            v.extend([0xFF, 0xD9]);
            v
        };
        let big = {
            let mut v = vec![0xFF, 0xD8, 0xFF, 0xE1];
            v.extend(vec![7u8; MIN_PREVIEW * 3]);
            v.extend([0xFF, 0xD9]);
            v
        };
        let mut file = Vec::new();
        file.extend(b"RIFF\x00\x00\x00\x00WEBP");
        file.extend(&small);
        file.extend(&big);
        file.extend(b"tail");

        let found = largest_jpeg(&file).unwrap();
        assert_eq!(found.len(), big.len(), "应挑选最大的一段预览");
    }

    #[test]
    fn no_jpeg_returns_none() {
        assert!(largest_jpeg(b"not a jpeg at all").is_none());
    }
}
