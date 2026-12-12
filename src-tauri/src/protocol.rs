//! 自定义协议：thumb://（缩略图）与 media://（原文件，支持 Range）。
//!
//! 两者都只接受索引里的 id，反查路径后再校验，前端无法传任意路径读盘。
//! 注意：这两个函数会被放到阻塞线程池里执行，绝不能在 WebView 的 UI 线程上解码图片。

use crate::scanner::Inner;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::Arc;
use tauri::http::{Request, Response, StatusCode};

const CHUNK: u64 = 16 * 1024 * 1024;

pub fn thumb(inner: &Arc<Inner>, request: &Request<Vec<u8>>) -> Response<Vec<u8>> {
    let id = clean_id(request.uri().path());
    let width = query(request.uri().query(), "w")
        .and_then(|v| v.parse::<u32>().ok())
        .unwrap_or(320);

    let asset = match inner.db.asset(&id) {
        Ok(Some(a)) => a,
        _ => return text(StatusCode::NOT_FOUND, "未找到该资产"),
    };

    // 编辑页 / 对比用的全尺寸预览：thumb://<id>?w=2560&raw=1
    // 走已经长期验证的 thumb 协议，不再依赖额外的 edit scheme。
    if query(request.uri().query(), "raw").as_deref() == Some("1") {
        return match raw_preview(inner, &asset, width.clamp(320, 2560)) {
            Ok(bytes) => jpeg(bytes),
            Err(message) => text(
                StatusCode::INTERNAL_SERVER_ERROR,
                &format!("预览生成失败: {message}"),
            ),
        };
    }

    // 已编辑素材：带 ?e=<editHash> 时出编辑后的缩略图
    let edit_hash = query(request.uri().query(), "e").unwrap_or_default();
    if !edit_hash.is_empty() && edit_hash == asset.edit_hash {
        if let Some(bytes) = edited_thumb(inner, &asset, crate::thumbs::snap_width(width)) {
            return jpeg(bytes);
        }
    }

    match crate::thumbs::generate(&asset, width, &inner.thumbs) {
        Ok(bytes) => {
            if asset.thumb_state != "ok" {
                inner.db.set_thumb_state(&asset.id, "ok", None).ok();
            }
            Response::builder()
                .status(StatusCode::OK)
                .header("Content-Type", "image/jpeg")
                .header("Cache-Control", "public, max-age=31536000, immutable")
                .header("Access-Control-Allow-Origin", "*")
                .body(bytes)
                .unwrap_or_else(|_| text(StatusCode::INTERNAL_SERVER_ERROR, "响应构造失败"))
        }
        Err(message) => {
            inner.db.set_thumb_state(&asset.id, "fail", Some(&message)).ok();
            text(StatusCode::NOT_FOUND, &message)
        }
    }
}

fn raw_preview(
    inner: &Arc<Inner>,
    asset: &crate::catalog::model::Asset,
    width: u32,
) -> Result<Vec<u8>, String> {
    let dir = inner.data_dir.join("edits").join("raw");
    let key = format!("{}_{}_{}.jpg", asset.id, asset.mtime, width);
    let file = dir.join(&key);
    if let Ok(bytes) = std::fs::read(&file) {
        return Ok(bytes);
    }

    let bytes = crate::edit::raw_preview_jpeg(std::path::Path::new(&asset.path), width)?;
    std::fs::create_dir_all(&dir).ok();
    let tmp = file.with_extension("tmp");
    if std::fs::write(&tmp, &bytes).is_ok() {
        let _ = std::fs::rename(&tmp, &file);
    }
    Ok(bytes)
}

fn edited_thumb(
    inner: &Arc<Inner>,
    asset: &crate::catalog::model::Asset,
    width: u32,
) -> Option<Vec<u8>> {
    let dir = inner.data_dir.join("edits").join("thumb");
    let key = format!(
        "{}_{}_{}.jpg",
        asset.id,
        asset.edit_hash,
        width
    );
    let file = dir.join(&key);
    if let Ok(bytes) = std::fs::read(&file) {
        return Some(bytes);
    }

    let (json, _) = inner.db.edit_get(&asset.id).ok()??;
    let params: crate::edit::EditParams = serde_json::from_str(&json).ok()?;
    let rendered =
        crate::edit::render_at(std::path::Path::new(&asset.path), &params, width).ok()?;
    let bytes = crate::edit::encode_jpeg(&rendered, 84).ok()?;

    std::fs::create_dir_all(&dir).ok();
    let tmp = file.with_extension("tmp");
    if std::fs::write(&tmp, &bytes).is_ok() {
        let _ = std::fs::rename(&tmp, &file);
    }
    Some(bytes)
}

/// 编辑预览：`edit://<id>`（默认 2560），`?raw=1` 返回未编辑原图
pub fn edit_preview(inner: &Arc<Inner>, request: &Request<Vec<u8>>) -> Response<Vec<u8>> {
    let id = clean_id(request.uri().path());
    let raw = query(request.uri().query(), "raw").as_deref() == Some("1");
    let max = query(request.uri().query(), "w")
        .and_then(|v| v.parse::<u32>().ok())
        .unwrap_or(2560)
        .clamp(640, 4096);

    let asset = match inner.db.asset(&id) {
        Ok(Some(a)) => a,
        _ => return text(StatusCode::NOT_FOUND, "未找到该资产"),
    };
    let path = std::path::Path::new(&asset.path);

    let record = inner.db.edit_get(&id).ok().flatten();
    let hash = record
        .as_ref()
        .map(|(_, h)| h.clone())
        .unwrap_or_else(|| "raw".to_string());
    let use_raw = raw || record.is_none();

    let dir = inner.data_dir.join("edits");
    let file = dir.join(format!(
        "{}_{}_{}_{}.jpg",
        asset.id,
        asset.mtime,
        if use_raw { "raw" } else { hash.as_str() },
        max
    ));
    if let Ok(bytes) = std::fs::read(&file) {
        return jpeg(bytes);
    }

    let bytes = if use_raw {
        crate::edit::raw_preview_jpeg(path, max)
    } else {
        let params: crate::edit::EditParams =
            serde_json::from_str(&record.unwrap().0).unwrap_or_default();
        crate::edit::preview_jpeg(path, &params, max)
    };

    match bytes {
        Ok(bytes) => {
            std::fs::create_dir_all(&dir).ok();
            let tmp = file.with_extension("tmp");
            if std::fs::write(&tmp, &bytes).is_ok() {
                let _ = std::fs::rename(&tmp, &file);
            }
            jpeg(bytes)
        }
        Err(message) => text(
            StatusCode::INTERNAL_SERVER_ERROR,
            &format!("预览生成失败: {message}"),
        ),
    }
}

fn jpeg(bytes: Vec<u8>) -> Response<Vec<u8>> {
    Response::builder()
        .status(StatusCode::OK)
        .header("Content-Type", "image/jpeg")
        .header("Cache-Control", "public, max-age=31536000, immutable")
        .header("Access-Control-Allow-Origin", "*")
        .body(bytes)
        .unwrap_or_else(|_| text(StatusCode::INTERNAL_SERVER_ERROR, "响应构造失败"))
}

pub fn media(inner: &Arc<Inner>, request: &Request<Vec<u8>>) -> Response<Vec<u8>> {
    let id = clean_id(request.uri().path());
    let asset = match inner.db.asset(&id) {
        Ok(Some(a)) => a,
        _ => return text(StatusCode::NOT_FOUND, "未找到该资产"),
    };

    let path = Path::new(&asset.path);
    let len = match std::fs::metadata(path) {
        Ok(meta) if meta.is_file() => meta.len(),
        _ => return text(StatusCode::NOT_FOUND, "文件不存在"),
    };

    let mime = mime_of(&asset.ext);
    let range = request
        .headers()
        .get("range")
        .and_then(|value| value.to_str().ok());

    serve(path, len, mime, range)
}

fn serve(path: &Path, len: u64, mime: &str, range: Option<&str>) -> Response<Vec<u8>> {
    let (start, end, partial) = match range.and_then(|r| parse_range(r, len)) {
        Some((start, end)) => (start, end.min(start + CHUNK - 1), true),
        None if len <= CHUNK => (0, len.saturating_sub(1), false),
        None => (0, CHUNK - 1, true),
    };

    let count = (end.saturating_sub(start) + 1) as usize;
    let mut buf = vec![0u8; count];
    let read = std::fs::File::open(path).and_then(|mut file| {
        file.seek(SeekFrom::Start(start))?;
        file.read_exact(&mut buf)
    });

    if read.is_err() {
        return text(StatusCode::INTERNAL_SERVER_ERROR, "读取失败");
    }

    let mut builder = Response::builder()
        .header("Content-Type", mime)
        .header("Accept-Ranges", "bytes")
        .header("Access-Control-Allow-Origin", "*")
        .header("Cache-Control", "no-cache");

    builder = if partial {
        builder
            .status(StatusCode::PARTIAL_CONTENT)
            .header("Content-Range", format!("bytes {start}-{end}/{len}"))
    } else {
        builder.status(StatusCode::OK)
    };

    builder
        .body(buf)
        .unwrap_or_else(|_| text(StatusCode::INTERNAL_SERVER_ERROR, "响应构造失败"))
}

fn parse_range(header: &str, len: u64) -> Option<(u64, u64)> {
    let spec = header.trim().strip_prefix("bytes=")?;
    let spec = spec.split(',').next()?.trim();
    let (start, end) = spec.split_once('-')?;

    if start.is_empty() {
        let suffix: u64 = end.parse().ok()?;
        let start = len.saturating_sub(suffix);
        return Some((start, len.saturating_sub(1)));
    }

    let start: u64 = start.parse().ok()?;
    if start >= len {
        return None;
    }
    let end = if end.is_empty() {
        len.saturating_sub(1)
    } else {
        end.parse::<u64>().ok()?.min(len.saturating_sub(1))
    };
    if end < start {
        return None;
    }
    Some((start, end))
}

fn clean_id(path: &str) -> String {
    path.trim_matches('/')
        .split('?')
        .next()
        .unwrap_or("")
        .to_string()
}

fn query(query: Option<&str>, key: &str) -> Option<String> {
    query?
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .find(|(k, _)| *k == key)
        .map(|(_, v)| v.to_string())
}

fn mime_of(ext: &str) -> &'static str {
    match ext {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "tif" | "tiff" => "image/tiff",
        "heic" | "heif" => "image/heic",
        "avif" => "image/avif",
        "mp4" | "m4v" => "video/mp4",
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        "mkv" => "video/x-matroska",
        "avi" => "video/x-msvideo",
        "mts" | "m2ts" => "video/mp2t",
        "3gp" => "video/3gpp",
        _ => "application/octet-stream",
    }
}

fn text(status: StatusCode, message: &str) -> Response<Vec<u8>> {
    Response::builder()
        .status(status)
        .header("Content-Type", "text/plain; charset=utf-8")
        .body(message.as_bytes().to_vec())
        .unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn range_parsing() {
        assert_eq!(parse_range("bytes=0-99", 1000), Some((0, 99)));
        assert_eq!(parse_range("bytes=100-", 1000), Some((100, 999)));
        assert_eq!(parse_range("bytes=-100", 1000), Some((900, 999)));
        assert_eq!(parse_range("bytes=2000-", 1000), None);
        assert_eq!(parse_range("items=0-1", 1000), None);
    }

    #[test]
    fn id_is_stripped_from_path() {
        assert_eq!(clean_id("/abc123?w=320"), "abc123");
        assert_eq!(clean_id("/abc123"), "abc123");
    }

    #[test]
    fn mime_covers_video() {
        assert_eq!(mime_of("mp4"), "video/mp4");
        assert_eq!(mime_of("heic"), "image/heic");
    }
}
