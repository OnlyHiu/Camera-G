//! 资源管理器「打开方式」/ 命令行直接打开图片。
//!
//! 两个来源：冷启动时的 `std::env::args()`（argv[0] 是 exe 自己），以及单实例插件在
//! 已有进程里转发的第二次启动参数（同样以 exe 开头，cwd 是第二个进程的 cwd）。
//! 路径先放进 `OpenQueue`，前端启动后 / 收到 `open-file` 事件后取走：
//! - 已在索引里的图片 → 走普通查看器（带胶片条、上一张下一张）；
//! - 未导入目录里的图片 → 作为「散图」收录（`asset.root_id = 0`），不进入相册列表、
//!   时间流、胶片条、整理台，但 `thumb://`、编辑、导出照常可用；查看器进入单张模式。

use crate::catalog::model::Asset;
use crate::metadata::{is_image, photo_id, same_path};
use crate::scanner::Inner;
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

#[derive(Default)]
pub struct OpenQueue(Mutex<Vec<String>>);

impl OpenQueue {
    pub fn push(&self, path: String) {
        let Ok(mut queue) = self.0.lock() else { return };
        if !queue.iter().any(|existing| existing == &path) {
            queue.push(path);
        }
    }

    pub fn take(&self) -> Vec<String> {
        match self.0.lock() {
            Ok(mut queue) => std::mem::take(&mut *queue),
            Err(_) => Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct OpenTarget {
    pub id: String,
    /// true = 不在相册里的散图（单张查看）；false = 已导入库内资产
    pub loose: bool,
}

#[cfg(windows)]
fn strip_verbatim(path: &str) -> String {
    if let Some(rest) = path.strip_prefix("\\\\?\\UNC\\") {
        format!("\\\\{rest}")
    } else if let Some(rest) = path.strip_prefix("\\\\?\\") {
        rest.to_string()
    } else {
        path.to_string()
    }
}

#[cfg(not(windows))]
fn strip_verbatim(path: &str) -> String {
    path.to_string()
}

/// 把命令行里的路径（可能是相对路径 / 带引号 / 8.3 短名）变成规范绝对路径。
pub fn normalize_path(raw: &str, cwd: Option<&Path>) -> Result<PathBuf, String> {
    let raw = raw.trim().trim_matches('"');
    if raw.is_empty() {
        return Err("路径为空".to_string());
    }
    let path = PathBuf::from(raw);
    let absolute = if path.is_absolute() {
        path
    } else {
        cwd.unwrap_or_else(|| Path::new(".")).join(path)
    };
    let canonical = std::fs::canonicalize(&absolute).map_err(|_| format!("找不到文件：{raw}"))?;
    let clean = strip_verbatim(&canonical.to_string_lossy());
    let out = PathBuf::from(clean);
    if !out.is_file() {
        return Err(format!("不是文件：{raw}"));
    }
    Ok(out)
}

/// 从 argv（argv[0] 是 exe 自己）里提取存在的文件参数；相对路径按 cwd 解析。
/// 普通启动、`--flag`、不存在的参数都会被忽略；重复路径只留一个。
pub fn file_args(args: &[String], cwd: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    for raw in args.iter().skip(1) {
        let raw = raw.trim().trim_matches('"');
        if raw.is_empty() || (raw.starts_with('-') && !Path::new(raw).exists()) {
            continue;
        }
        let path = PathBuf::from(raw);
        let absolute = if path.is_absolute() { path } else { cwd.join(path) };
        if !absolute.is_file() {
            continue;
        }
        let normalized = std::fs::canonicalize(&absolute)
            .map(|p| PathBuf::from(strip_verbatim(&p.to_string_lossy())))
            .unwrap_or(absolute);
        if !out.iter().any(|existing| existing == &normalized) {
            out.push(normalized);
        }
    }
    out
}

/// 先按路径（大小写 / 斜杠宽容）查；再按 photo_id、同名候选 + 规范化后同一文件兜底。
/// 有多个等价记录时优先「已导入」（root_id > 0），避免早先的散图记录挡住库内资产。
pub fn find_existing(inner: &Inner, path: &Path) -> Result<Option<Asset>, String> {
    let text = path.to_string_lossy();
    let mut candidates: Vec<Asset> = Vec::new();
    if let Some(asset) = inner.db.asset_by_path(&text)? {
        candidates.push(asset);
    }
    if let Some(asset) = inner.db.asset(&photo_id(&text))? {
        if !candidates.iter().any(|existing| existing.id == asset.id) {
            candidates.push(asset);
        }
    }
    if let Some(name) = path.file_name().and_then(|name| name.to_str()) {
        if !candidates.iter().any(|asset| asset.root_id > 0) {
            for asset in inner.db.assets_by_file_name(name)? {
                if !candidates.iter().any(|existing| existing.id == asset.id)
                    && same_path(Path::new(&asset.path), path)
                {
                    candidates.push(asset);
                }
            }
        }
    }
    Ok(candidates
        .iter()
        .find(|asset| asset.root_id > 0)
        .or_else(|| candidates.first())
        .cloned())
}

/// 解析一条打开请求：已在索引里（含之前留下的散图）→ 直接返回；
/// 否则只把这一个文件记成 root_id=0 的散图，不添加它的目录、不扫描兄弟文件。
pub fn resolve_open(inner: &Arc<Inner>, raw: &str) -> Result<OpenTarget, String> {
    let path = normalize_path(raw, None)?;
    if !is_image(&path) {
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or(raw);
        return Err(format!("暂不支持打开这种文件：{name}"));
    }
    if let Some(asset) = find_existing(inner, &path)? {
        return Ok(OpenTarget {
            loose: asset.root_id == 0,
            id: asset.id,
        });
    }
    let asset = crate::scanner::external_asset(&path)?;
    inner.db.upsert_assets(std::slice::from_ref(&asset))?;
    Ok(OpenTarget {
        id: asset.id,
        loose: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::model::Filters;
    use crate::scanner::AppState;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static SEQ: AtomicUsize = AtomicUsize::new(0);

    struct Temp(PathBuf);
    impl Temp {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "camerag-entry-{}-{}",
                std::process::id(),
                SEQ.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir_all(&path).unwrap();
            Temp(path)
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn file_args_skips_exe_and_flags_and_resolves_relative() {
        let temp = Temp::new();
        std::fs::write(temp.0.join("a.jpg"), b"fake-jpeg").unwrap();
        std::fs::write(temp.0.join("notes.txt"), b"hello").unwrap();
        let args = vec![
            r"C:\Program Files\Camera G\Camera G.exe".to_string(),
            "--ignored".to_string(),
            "a.jpg".to_string(),
            r"notes.txt".to_string(),
            "missing.jpg".to_string(),
            "a.jpg".to_string(),
        ];
        let found = file_args(&args, &temp.0);
        assert_eq!(found.len(), 2, "只返回存在的文件且去重: {found:?}");
        assert!(found[0].ends_with("a.jpg"));
        assert!(found[0].is_absolute());
        assert!(found[1].ends_with("notes.txt"));
        // 普通启动没有文件参数
        assert!(file_args(&args[..1], &temp.0).is_empty());
    }

    #[test]
    fn normalize_path_handles_quotes_and_rejects_missing() {
        let temp = Temp::new();
        let file = temp.0.join("photo.jpg");
        std::fs::write(&file, b"fake-jpeg").unwrap();
        let quoted = format!("\"{}\"", file.display());
        let normalized = normalize_path(&quoted, None).unwrap();
        assert!(normalized.is_absolute());
        assert!(normalized.ends_with("photo.jpg"));
        assert!(normalize_path("missing-file-xyz.jpg", None).is_err());
        assert!(normalize_path(&file.display().to_string(), None).is_ok());
    }

    #[test]
    fn outside_file_is_loose_and_hidden_from_library_until_imported() {
        let temp = Temp::new();
        let app = AppState::new(temp.0.join("data")).unwrap();
        let inner = app.shared();
        let outside = temp.0.join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        let photo = outside.join("photo.jpg");
        std::fs::write(&photo, b"fake-jpeg-data").unwrap();

        let first = resolve_open(&inner, &photo.to_string_lossy()).unwrap();
        assert!(first.loose);
        let stored = inner.db.asset(&first.id).unwrap().unwrap();
        assert_eq!(stored.root_id, 0);
        assert_eq!(stored.path, normalize_path(&photo.to_string_lossy(), None).unwrap().to_string_lossy());

        // 散图不出现在相册时间流 / 资产窗口 / 整理台 / 邻居里，HUD 总数也不计它
        assert_eq!(inner.db.index(&Filters::default()).unwrap().total, 0);
        let page = inner.db.page(&Filters::default(), None, 10).unwrap();
        assert_eq!(page.total, 0);
        assert!(page.items.is_empty());
        assert!(inner.db.assets_for_root(None).unwrap().is_empty());
        assert_eq!(inner.db.window(&Filters::default(), 0, 10).unwrap().total, 0);
        let neighbors = inner.db.neighbors(&first.id, &Filters::default()).unwrap();
        assert_eq!(neighbors.total, 0);
        assert!(neighbors.prev.is_none() && neighbors.next.is_none());

        // 重复打开：路径命中同一个散图，不新增记录
        let again = resolve_open(&inner, &photo.to_string_lossy()).unwrap();
        assert_eq!(again, first);
        // 资源管理器传小写盘符 / 不同大小写也能命中已导入的路径
        let mixed = photo.to_string_lossy().to_lowercase();
        if mixed != photo.to_string_lossy() {
            let lower = resolve_open(&inner, &mixed).unwrap();
            assert_eq!(lower.id, first.id);
        }

        // 之后用户导入该目录：scanner 的按路径 upsert 会把散图接管为库内资产（同一个 id）
        let root = PathBuf::from(strip_verbatim(
            &std::fs::canonicalize(&outside).unwrap().to_string_lossy(),
        ));
        let entries = crate::scanner::scan(None, &inner, &root, false).unwrap();
        assert_eq!(entries.len(), 1);
        let page = inner.db.page(&Filters::default(), None, 10).unwrap();
        assert_eq!(page.total, 1, "导入后不应出现重复条目");
        assert_eq!(page.items[0].id, first.id);
        assert!(page.items[0].root_id > 0);
        let adopted = resolve_open(&inner, &photo.to_string_lossy()).unwrap();
        assert_eq!(adopted.id, first.id);
        assert!(!adopted.loose);
    }

    #[test]
    fn non_image_files_get_a_clear_error() {
        let temp = Temp::new();
        let app = AppState::new(temp.0.join("data")).unwrap();
        let text = temp.0.join("notes.txt");
        std::fs::write(&text, b"hello").unwrap();
        let error = resolve_open(&app.shared(), &text.to_string_lossy()).unwrap_err();
        assert!(error.contains("暂不支持打开这种文件"), "{error}");
    }
}
