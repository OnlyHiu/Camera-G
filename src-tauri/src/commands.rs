use crate::catalog::model::{
    Album, Asset, AssetWindow, Filters, Neighbors, Page, Root, TimelineIndex, FAVORITE, HIDDEN,
};
use crate::executor::{self, SortResult};
use crate::entry::{self, OpenQueue, OpenTarget};
use crate::metadata::{self, PhotoEntry};
use crate::policy::template::TemplateVar;
use crate::policy::{self, SortPreview, SortRule};
use crate::scanner::{self, AppState};
use crate::undo::{self, UndoBatch, UndoResult};
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::{AppHandle, State};

const DEFAULT_RULES_TOML: &str = include_str!("../../rules.toml");

/// Tauri 的同步命令跑在 UI 线程上：两万条索引上的查询、目录遍历、解码
/// 都会把界面直接卡住。凡是可能耗时的同步工作，一律丢进阻塞线程池。
macro_rules! blocking {
    ($body:expr) => {
        tauri::async_runtime::spawn_blocking($body)
            .await
            .map_err(|e| format!("后台任务异常: {e}"))?
    };
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub last_source: String,
    pub last_target: String,
    pub last_mode: String,
    pub recursive: bool,
    pub thumbnails: bool,
    /// 导入页的文件夹列表（可多个），与整理台的源目录互相独立
    pub import_paths: Vec<String>,
    /// 界面主题：dark / stone / garden / tea
    pub theme: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            last_source: String::new(),
            last_target: String::new(),
            last_mode: "Move".to_string(),
            recursive: true,
            thumbnails: true,
            import_paths: Vec::new(),
            theme: "dark".to_string(),
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewResult {
    pub previews: Vec<SortPreview>,
    pub stats: policy::PreviewStats,
}

fn parse_rules_toml(text: &str) -> Result<Vec<SortRule>, String> {
    #[derive(Deserialize)]
    struct RuleFile {
        #[serde(default)]
        rule: Vec<SortRule>,
    }
    let file: RuleFile = toml::from_str(text).map_err(|e| format!("TOML 解析失败: {e}"))?;
    Ok(file.rule)
}

fn rules_to_toml(rules: &[SortRule]) -> String {
    let mut out = String::from("# PhotoSorter 策略配置（详见 README）\n");
    if rules.is_empty() {
        out.push_str("# 当前没有配置任何规则，可在界面上点“新增规则”\n");
    }
    out.push('\n');
    for r in rules {
        out.push_str("[[rule]]\n");
        out.push_str(&format!("name = {}\n", toml_quote(&r.name)));
        out.push_str(&format!("enabled = {}\n", r.enabled));
        out.push_str(&format!("priority = {}\n", r.priority));
        out.push_str(&format!("matchMode = {}\n", toml_quote(&r.match_mode)));
        out.push_str(&format!("pattern = {}\n", toml_quote(&r.pattern)));
        out.push_str(&format!("targetRoot = {}\n", toml_quote(&r.target_root)));
        out.push_str(&format!("template = {}\n", toml_quote(&r.template)));
        out.push('\n');
    }
    out
}

/// TOML 基本字符串转义：除常规转义外，所有控制字符用 `\uXXXX`，
/// 否则生成的 TOML 非法，下次启动会静默回退默认策略。
fn toml_quote(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            c if (c as u32) < 0x20 || c as u32 == 0x7f => {
                out.push_str(&format!("\\u{:04X}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// 扫描结果：条目只返回前 N 条（前端表格不渲染两万行），总数与统计单独给。
#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ScanStats {
    pub total: usize,
    pub total_size: u64,
    pub exif: usize,
    pub filename: usize,
    pub modified: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanResponse {
    pub entries: Vec<PhotoEntry>,
    pub total: usize,
    pub truncated: bool,
    pub stats: ScanStats,
}

/// 扫描目录，提取图片元数据（同时写入索引）
#[tauri::command]
pub async fn scan_folder(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
    recursive: bool,
    limit: Option<usize>,
) -> Result<ScanResponse, String> {
    let inner = state.shared();
    let all = run_scan(&app, inner, path, recursive).await?;
    Ok(shrink_scan(all, limit.unwrap_or(500)))
}

fn shrink_scan(all: Vec<PhotoEntry>, limit: usize) -> ScanResponse {
    let mut stats = ScanStats {
        total: all.len(),
        ..Default::default()
    };
    for entry in &all {
        stats.total_size += entry.size;
        match entry.date_source.as_str() {
            "exif" => stats.exif += 1,
            "filename" => stats.filename += 1,
            "modified" => stats.modified += 1,
            _ => {}
        }
    }

    let total = all.len();
    let limit = limit.max(1);
    let truncated = total > limit;
    let mut entries = all;
    if truncated {
        entries.truncate(limit);
    }

    ScanResponse {
        entries,
        total,
        truncated,
        stats,
    }
}

async fn run_scan(
    app: &AppHandle,
    inner: Arc<crate::scanner::Inner>,
    path: String,
    recursive: bool,
) -> Result<Vec<PhotoEntry>, String> {
    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let root = PathBuf::from(&path);
        scanner::scan(Some(&handle), &inner, &root, recursive)
    })
    .await
    .map_err(|e| format!("扫描任务异常: {e}"))?
}

/// 内置默认策略
#[tauri::command]
pub fn get_default_rules() -> Result<Vec<SortRule>, String> {
    match parse_rules_toml(DEFAULT_RULES_TOML) {
        Ok(rules) if !rules.is_empty() => Ok(rules),
        _ => Ok(policy::default_rules()),
    }
}

/// 读取用户当前生效的策略（首次运行自动写入内置默认策略）
#[tauri::command]
pub fn get_app_rules(state: State<'_, AppState>) -> Result<Vec<SortRule>, String> {
    let inner = state.shared();
    let path = inner.rules_path();
    if !path.exists() {
        inner.ensure_dir().ok();
        let _ = std::fs::write(&path, DEFAULT_RULES_TOML);
        return get_default_rules();
    }
    let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
    match parse_rules_toml(&text) {
        Ok(rules) => Ok(rules),
        Err(e) => {
            eprintln!("读取用户策略失败，回退默认策略: {e}");
            get_default_rules()
        }
    }
}

/// 从指定 TOML 文件加载策略
#[tauri::command]
pub fn load_rules(path: String) -> Result<Vec<SortRule>, String> {
    let text = std::fs::read_to_string(&path).map_err(|e| format!("无法读取文件: {e}"))?;
    parse_rules_toml(&text)
}

/// 保存策略到用户配置目录
#[tauri::command]
pub fn save_rules(
    state: State<'_, AppState>,
    rules: Vec<SortRule>,
) -> Result<String, String> {
    let inner = state.shared();
    inner.ensure_dir().map_err(|e| e.to_string())?;
    let path = inner.rules_path();
    std::fs::write(&path, rules_to_toml(&rules)).map_err(|e| e.to_string())?;
    Ok(path.to_string_lossy().to_string())
}

/// 保存策略到指定路径
#[tauri::command]
pub fn save_rules_to(path: String, rules: Vec<SortRule>) -> Result<String, String> {
    let p = PathBuf::from(&path);
    if let Some(parent) = p.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::write(&p, rules_to_toml(&rules)).map_err(|e| e.to_string())?;
    Ok(path)
}

/// 干跑预览：返回文件移动计划
#[tauri::command]
pub fn preview_sort(
    photos: Vec<PhotoEntry>,
    rules: Vec<SortRule>,
    base_dir: String,
    mode: String,
) -> Result<PreviewResult, String> {
    if base_dir.trim().is_empty() {
        return Err("请先选择目标根目录".to_string());
    }
    let base = PathBuf::from(&base_dir);
    let mode = match mode.as_str() {
        "Copy" | "Hardlink" | "Move" => mode,
        _ => "Move".to_string(),
    };
    let (previews, stats) = policy::preview(&photos, &rules, &base, &mode);
    Ok(PreviewResult { previews, stats })
}

/// 从索引直接计算整理计划：两万条不必经由前端 IPC 来回搬运
#[tauri::command]
pub async fn preview_library(
    state: State<'_, AppState>,
    root: String,
    rules: Vec<SortRule>,
    base_dir: String,
    mode: String,
) -> Result<PreviewResult, String> {
    if base_dir.trim().is_empty() {
        return Err("请先选择目标根目录".to_string());
    }
    let inner = state.shared();
    blocking!(move || {
        let mode = match mode.as_str() {
            "Copy" | "Hardlink" | "Move" => mode,
            _ => "Move".to_string(),
        };
        let root_id = if root.trim().is_empty() {
            None
        } else {
            inner.db.root_id_by_path(root.trim())?
        };

        let assets = inner.db.assets_for_root(root_id)?;
        if assets.is_empty() {
            return Err("索引里没有可整理的项，请先在「01 导入」扫描".to_string());
        }

        let photos: Vec<PhotoEntry> = assets.iter().map(photo_entry_of).collect();
        let base = PathBuf::from(&base_dir);
        let (previews, stats) = policy::preview(&photos, &rules, &base, &mode);
        Ok(PreviewResult { previews, stats })
    })
}

fn photo_entry_of(asset: &Asset) -> PhotoEntry {
    PhotoEntry {
        id: asset.id.clone(),
        path: asset.path.clone(),
        file_name: asset.file_name.clone(),
        stem: asset.stem.clone(),
        ext: asset.ext.clone(),
        size: asset.size as u64,
        modified: crate::metadata::exif::format_unix_local(asset.mtime),
        shot_time: Some(asset.taken_at.clone()).filter(|s| !s.is_empty()),
        date_source: asset.taken_src.clone(),
        camera: asset.camera.clone(),
        width: asset.width.map(|v| v as u32),
        height: asset.height.map(|v| v as u32),
        has_exif: asset.has_exif,
        thumb: crate::metadata::can_thumbnail(Path::new(&asset.path)),
    }
}

/// 执行整理操作
#[tauri::command]
pub async fn execute_sort(
    app: AppHandle,
    state: State<'_, AppState>,
    previews: Vec<SortPreview>,
    mode: String,
    base_dir: String,
) -> Result<SortResult, String> {
    if previews.is_empty() {
        return Err("没有可执行的操作".to_string());
    }
    let base = PathBuf::from(&base_dir);
    if !base.exists() {
        std::fs::create_dir_all(&base).map_err(|e| e.to_string())?;
    }
    let inner = state.shared();
    let handle = app.clone();
    let undo_log = inner.undo_path();
    tauri::async_runtime::spawn_blocking(move || {
        let result = executor::execute(Some(&handle), &previews, &mode, &undo_log, &base)?;

        // 移动模式：把索引里的路径一起搬走，缩略图靠指纹继续命中
        if mode == "Move" && !result.undo_id.is_empty() {
            if let Some(batch) = undo::load(&undo_log)
                .into_iter()
                .find(|b| b.id == result.undo_id)
            {
                for entry in &batch.entries {
                    let _ = inner.db.rekey_path(&entry.original, &entry.target);
                }
            }
        }

        Ok::<SortResult, String>(result)
    })
    .await
    .map_err(|e| format!("执行任务异常: {e}"))?
}

/// 撤销最后一次整理
#[tauri::command]
pub async fn undo_last(state: State<'_, AppState>) -> Result<UndoResult, String> {
    let inner = state.shared();
    let undo_log = inner.undo_path();
    tauri::async_runtime::spawn_blocking(move || {
        let before = undo::load(&undo_log);
        let result = undo::undo(&undo_log);

        if let Some(batch) = before.iter().find(|b| b.id == result.batch_id) {
            for entry in &batch.entries {
                if entry.action == "move" {
                    let _ = inner.db.rekey_path(&entry.target, &entry.original);
                }
            }
        }

        Ok(result)
    })
    .await
    .map_err(|e| format!("撤销任务异常: {e}"))?
}

/// 撤销记录（只读预览）
#[tauri::command]
pub async fn list_undo_batches(state: State<'_, AppState>) -> Result<Vec<UndoBatch>, String> {
    let inner = state.shared();
    let batches: Vec<UndoBatch> = blocking!(move || undo::load(&inner.undo_path()));
    Ok(batches)
}

/// 生成缩略图（Base64 data URL）
///
/// 解码前设置 `image::Limits`：限制单图尺寸与分配上限，防止解压炸弹/超大图
/// 在 release（panic=abort）下拖垮或带崩整个应用。
#[tauri::command]
pub async fn load_image_thumbnail(path: String, size: u32) -> Result<String, String> {
    let size = size.clamp(32, 1024);
    tauri::async_runtime::spawn_blocking(move || make_thumbnail(Path::new(&path), size))
        .await
        .map_err(|e| format!("缩略图任务异常: {e}"))?
}

/// 缩略图核心实现（与 IPC 解耦，便于单测）
pub fn make_thumbnail(p: &Path, size: u32) -> Result<String, String> {
    if !metadata::can_thumbnail(p) {
        return Err("该格式不支持缩略图".to_string());
    }
    let mut reader = image::ImageReader::open(p)
        .map_err(|e| e.to_string())?
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(16384);
    limits.max_image_height = Some(16384);
    limits.max_alloc = Some(64 * 1024 * 1024);
    reader.limits(limits);
    let img = reader.decode().map_err(|e| e.to_string())?;
    let thumb = img.thumbnail(size, size);
    let mut buf = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(thumb.to_rgb8())
        .write_to(&mut buf, image::ImageFormat::Jpeg)
        .map_err(|e| e.to_string())?;
    Ok(format!(
        "data:image/jpeg;base64,{}",
        B64.encode(buf.into_inner())
    ))
}

/// 应用版本
#[tauri::command]
pub fn get_app_version(app: AppHandle) -> String {
    app.package_info().version.to_string()
}

/// 模板变量说明
#[tauri::command]
pub fn template_variables() -> Vec<TemplateVar> {
    policy::template::variables()
}

/// 读取设置
#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> Settings {
    std::fs::read_to_string(state.shared().settings_path())
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

/// 保存设置
#[tauri::command]
pub fn save_settings(state: State<'_, AppState>, settings: Settings) -> Result<(), String> {
    let inner = state.shared();
    inner.ensure_dir().map_err(|e| e.to_string())?;
    let text = serde_json::to_string_pretty(&settings).map_err(|e| e.to_string())?;
    std::fs::write(inner.settings_path(), text).map_err(|e| e.to_string())
}

/// 清空缓存：缩略图文件 + 索引里的缩略图状态。
/// 索引本身（收藏、相册、时间）不动——那是用户资产，不是缓存。
#[tauri::command]
pub async fn clear_cache(state: State<'_, AppState>) -> Result<u64, String> {
    let inner = state.shared();
    blocking!(move || {
        inner.db.reset_thumb_states()?;
        inner.thumbs.clear()
    })
}

/// 从 TOML 文本解析策略（供前端高级编辑器使用）
#[tauri::command]
pub fn parse_rules_text(text: String) -> Result<Vec<SortRule>, String> {
    parse_rules_toml(&text)
}

/// 应用数据目录与各配置文件的绝对路径
#[tauri::command]
pub fn app_paths(state: State<'_, AppState>) -> serde_json::Value {
    let inner = state.shared();
    serde_json::json!({
        "dataDir": inner.data_dir.to_string_lossy(),
        "rulesPath": inner.rules_path().to_string_lossy(),
        "settingsPath": inner.settings_path().to_string_lossy(),
        "undoPath": inner.undo_path().to_string_lossy(),
        "catalogPath": inner.db.path().to_string_lossy(),
        "thumbDir": inner.thumbs.root().to_string_lossy(),
    })
}

/// 默认策略示例文件内容
#[tauri::command]
pub fn default_rules_toml() -> String {
    DEFAULT_RULES_TOML.to_string()
}

/// 打开包含某文件的系统文件管理器
#[tauri::command]
pub fn reveal_path(path: String) -> Result<(), String> {
    let p = PathBuf::from(&path);
    if !p.exists() {
        return Err("路径不存在".to_string());
    }
    if p.is_dir() {
        open_dir(&p)
    } else {
        open_file(&p)
    }
}

#[cfg(target_os = "windows")]
fn open_dir(p: &Path) -> Result<(), String> {
    std::process::Command::new("explorer")
        .arg(p)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[cfg(target_os = "windows")]
fn open_file(p: &Path) -> Result<(), String> {
    std::process::Command::new("explorer")
        .arg("/select,")
        .arg(p)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[cfg(target_os = "macos")]
fn open_dir(p: &Path) -> Result<(), String> {
    std::process::Command::new("open")
        .arg(p)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[cfg(target_os = "macos")]
fn open_file(p: &Path) -> Result<(), String> {
    std::process::Command::new("open")
        .arg("-R")
        .arg(p)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[cfg(all(unix, not(target_os = "macos")))]
fn open_dir(p: &Path) -> Result<(), String> {
    std::process::Command::new("xdg-open")
        .arg(p)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[cfg(all(unix, not(target_os = "macos")))]
fn open_file(p: &Path) -> Result<(), String> {
    open_dir(p)
}

/* ================= 相册：库根 / 时间流 / 标志 / 相册集 ================= */

/// 库根列表（含每个根下的条目数）
#[tauri::command]
pub async fn library_roots(state: State<'_, AppState>) -> Result<Vec<Root>, String> {
    let inner = state.shared();
    blocking!(move || inner.db.roots())
}

#[tauri::command]
pub async fn library_add_root(state: State<'_, AppState>, path: String) -> Result<i64, String> {
    if !PathBuf::from(&path).is_dir() {
        return Err(format!("不是目录: {path}"));
    }
    let inner = state.shared();
    blocking!(move || inner.db.ensure_root(&path))
}

#[tauri::command]
pub async fn library_remove_root(state: State<'_, AppState>, id: i64) -> Result<(), String> {
    let inner = state.shared();
    blocking!(move || inner.db.remove_root(id))
}

/// 年/月分桶 + 各类计数（很小，可随手刷新）
#[tauri::command]
pub async fn timeline_index(
    state: State<'_, AppState>,
    filters: Filters,
) -> Result<TimelineIndex, String> {
    let inner = state.shared();
    blocking!(move || inner.db.index(&filters))
}

/// 游标分页
#[tauri::command]
pub async fn assets_page(
    state: State<'_, AppState>,
    filters: Filters,
    cursor: Option<String>,
    limit: Option<i64>,
) -> Result<Page, String> {
    let inner = state.shared();
    blocking!(move || inner.db.page(&filters, cursor.as_deref(), limit.unwrap_or(200)))
}

#[tauri::command]
pub async fn asset_detail(state: State<'_, AppState>, id: String) -> Result<Asset, String> {
    let inner = state.shared();
    blocking!(
        move || inner.db.asset(&id)?.ok_or_else(|| "资产不存在".to_string())
    )
}

#[tauri::command]
pub async fn asset_stack(state: State<'_, AppState>, id: String) -> Result<Vec<Asset>, String> {
    let inner = state.shared();
    blocking!(move || inner.db.stack_members(&id))
}

#[tauri::command]
pub async fn asset_neighbors(
    state: State<'_, AppState>,
    id: String,
    filters: Filters,
) -> Result<Neighbors, String> {
    let inner = state.shared();
    blocking!(move || inner.db.neighbors(&id, &filters))
}

/// 查看器胶片条：按当前筛选 / 排序取一段（不受相册前 200 条分页限制，鼠标滚轮可一直往后翻）
#[tauri::command]
pub async fn assets_window(
    state: State<'_, AppState>,
    filters: Filters,
    offset: i64,
    limit: Option<i64>,
) -> Result<AssetWindow, String> {
    let inner = state.shared();
    blocking!(move || inner.db.window(&filters, offset, limit.unwrap_or(80)))
}

#[tauri::command]
pub async fn set_flag(
    state: State<'_, AppState>,
    ids: Vec<String>,
    flag: String,
    on: bool,
) -> Result<usize, String> {
    let bit = match flag.as_str() {
        "favorite" => FAVORITE,
        "hidden" => HIDDEN,
        other => return Err(format!("未知标记: {other}")),
    };
    let inner = state.shared();
    blocking!(move || inner.db.set_flag(&ids, bit, on))
}

#[tauri::command]
pub async fn albums_list(state: State<'_, AppState>) -> Result<Vec<Album>, String> {
    let inner = state.shared();
    blocking!(move || inner.db.albums())
}

#[tauri::command]
pub async fn album_create(state: State<'_, AppState>, name: String) -> Result<Album, String> {
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err("相册名不能为空".to_string());
    }
    let inner = state.shared();
    blocking!(move || inner.db.album_create(&name))
}

#[tauri::command]
pub async fn album_rename(
    state: State<'_, AppState>,
    id: String,
    name: String,
) -> Result<(), String> {
    let name = name.trim().to_string();
    let inner = state.shared();
    blocking!(move || inner.db.album_rename(&id, &name))
}

#[tauri::command]
pub async fn album_delete(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let inner = state.shared();
    blocking!(move || inner.db.album_delete(&id))
}

#[tauri::command]
pub async fn album_add(
    state: State<'_, AppState>,
    album_id: String,
    ids: Vec<String>,
) -> Result<usize, String> {
    let inner = state.shared();
    blocking!(move || inner.db.album_add(&album_id, &ids))
}

#[tauri::command]
pub async fn album_remove(
    state: State<'_, AppState>,
    album_id: String,
    ids: Vec<String>,
) -> Result<usize, String> {
    let inner = state.shared();
    blocking!(move || inner.db.album_remove(&album_id, &ids))
}

/// 缩略图缓存统计 (文件数, 字节数)
#[tauri::command]
pub async fn thumb_stats(state: State<'_, AppState>) -> Result<(u64, u64), String> {
    let inner = state.shared();
    blocking!(move || Ok::<(u64, u64), String>(inner.thumbs.stats()))
}

/// 缩略图 LRU 清理，返回删除文件数
#[tauri::command]
pub async fn thumb_gc(
    state: State<'_, AppState>,
    max_bytes: Option<u64>,
) -> Result<u64, String> {
    let inner = state.shared();
    blocking!(move || {
        Ok::<u64, String>(inner.thumbs.evict(max_bytes.unwrap_or(2 * 1024 * 1024 * 1024)))
    })
}

/// 单文件格式诊断：五级管线逐级试一次（会很慢，必须离开 UI 线程）
#[tauri::command]
pub async fn diagnose_file(path: String) -> Result<serde_json::Value, String> {
    blocking!(move || {
        let rows: Vec<serde_json::Value> = crate::thumbs::diagnose(Path::new(&path))
            .into_iter()
            .map(|(tier, result)| serde_json::json!({ "tier": tier, "result": result }))
            .collect();
        Ok::<serde_json::Value, String>(serde_json::Value::Array(rows))
    })
}

/* ================= 编辑 ================= */

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EditState {
    pub params: crate::edit::EditParams,
    pub hash: String,
    pub edited: bool,
}

#[tauri::command]
pub async fn edit_get(state: State<'_, AppState>, id: String) -> Result<EditState, String> {
    let inner = state.shared();
    blocking!(move || {
        let Some((json, hash)) = inner.db.edit_get(&id)? else {
            return Ok(EditState {
                params: crate::edit::EditParams::default(),
                hash: String::new(),
                edited: false,
            });
        };
        let params: crate::edit::EditParams =
            serde_json::from_str(&json).unwrap_or_else(|_| crate::edit::EditParams::default());
        Ok(EditState {
            params,
            hash,
            edited: true,
        })
    })
}

#[tauri::command]
pub async fn edit_save(
    state: State<'_, AppState>,
    id: String,
    params: crate::edit::EditParams,
) -> Result<String, String> {
    let inner = state.shared();
    blocking!(move || {
        let json = serde_json::to_string(&params).map_err(|e| e.to_string())?;
        let hash = crate::edit::params_hash(&json);
        inner.db.edit_save(&id, &json, &hash)?;
        Ok::<String, String>(hash)
    })
}

#[tauri::command]
pub async fn edit_reset(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let inner = state.shared();
    blocking!(move || inner.db.edit_reset(&id))
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ExportOptions {
    pub format: String,
    pub quality: u8,
    pub dir: String,
    pub suffix: String,
}

impl Default for ExportOptions {
    fn default() -> Self {
        Self {
            format: "jpg".to_string(),
            quality: 92,
            dir: String::new(),
            suffix: "_edit".to_string(),
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportResult {
    pub path: String,
    pub bytes: u64,
    pub asset_id: String,
}

#[tauri::command]
pub async fn edit_export(
    state: State<'_, AppState>,
    id: String,
    params: crate::edit::EditParams,
    options: ExportOptions,
) -> Result<ExportResult, String> {
    let inner = state.shared();
    blocking!(move || {
        let source = inner
            .db
            .asset(&id)?
            .ok_or_else(|| "资产不存在".to_string())?;

        let img = crate::edit::load_full(Path::new(&source.path))?;
        let rendered = crate::edit::render(&img, &params);

        let dir = if options.dir.trim().is_empty() {
            Path::new(&source.path)
                .parent()
                .map(|p| p.to_path_buf())
                .unwrap_or_else(|| PathBuf::from("."))
        } else {
            PathBuf::from(&options.dir)
        };
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;

        let format = options.format.to_lowercase();
        let ext = if format == "png" { "png" } else { "jpg" };
        let stem = Path::new(&source.file_name)
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "export".to_string());

        let mut target = dir.join(format!("{stem}{}.{ext}", options.suffix));
        let mut n = 0;
        while target.exists() {
            n += 1;
            target = dir.join(format!("{stem}{}-{}.{ext}", options.suffix, n));
            if n > 9999 {
                break;
            }
        }

        let mut buf: Vec<u8> = Vec::new();
        if ext == "png" {
            let mut cursor = std::io::Cursor::new(&mut buf);
            rendered
                .write_to(&mut cursor, image::ImageFormat::Png)
                .map_err(|e| e.to_string())?;
        } else {
            let quality = options.quality.clamp(40, 100);
            let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, quality);
            encoder
                .encode_image(&rendered)
                .map_err(|e| e.to_string())?;
        }
        std::fs::write(&target, &buf).map_err(|e| e.to_string())?;

        // 导出结果入库，相册里立刻能看到
        let asset = build_exported_asset(&source, &target, rendered.width(), rendered.height())?;
        inner.db.upsert_assets(std::slice::from_ref(&asset))?;

        Ok(ExportResult {
            path: target.to_string_lossy().to_string(),
            bytes: buf.len() as u64,
            asset_id: asset.id,
        })
    })
}

fn build_exported_asset(
    source: &Asset,
    path: &Path,
    width: u32,
    height: u32,
) -> Result<Asset, String> {
    let meta = std::fs::metadata(path).map_err(|e| e.to_string())?;
    let size = meta.len();
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let full = path.to_string_lossy().to_string();
    let file_name = path
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();

    Ok(Asset {
        id: crate::metadata::photo_id(&full),
        root_id: source.root_id,
        path: full,
        file_name,
        stem,
        rel_dir: source.rel_dir.clone(),
        kind: "image".to_string(),
        ext: path
            .extension()
            .map(|s| s.to_string_lossy().to_lowercase())
            .unwrap_or_else(|| "jpg".to_string()),
        size: size as i64,
        mtime,
        fingerprint: crate::metadata::fingerprint::of(path, size).unwrap_or_default(),
        taken_at: source.taken_at.clone(),
        taken_src: source.taken_src.clone(),
        width: Some(width as i64),
        height: Some(height as i64),
        duration_ms: None,
        codec: None,
        camera: source.camera.clone(),
        device: source.device.clone(),
        flags: 0,
        thumb_state: "pending".to_string(),
        stack_id: None,
        missing: 0,
        has_exif: false,
        edit_hash: String::new(),
        edited: false,
    })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FrameResult {
    pub path: String,
    pub bytes: u64,
    pub asset_id: String,
}

/// 把查看器里截下的当前帧（JPEG data URL）写成图片并入库
#[tauri::command]
pub async fn save_video_frame(
    state: State<'_, AppState>,
    id: String,
    data_url: String,
    time_ms: i64,
    dir: String,
) -> Result<FrameResult, String> {
    let inner = state.shared();
    blocking!(move || {
        let source = inner
            .db
            .asset(&id)?
            .ok_or_else(|| "资产不存在".to_string())?;
        if source.kind != "video" {
            return Err("只能从视频截取画面".to_string());
        }

        let payload = data_url
            .split_once(',')
            .map(|(_, b)| b)
            .unwrap_or(data_url.as_str());
        if payload.len() > 48 * 1024 * 1024 {
            return Err("截取画面过大".to_string());
        }
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(payload)
            .map_err(|e| format!("截取数据无效: {e}"))?;
        let image = image::load_from_memory(&bytes).map_err(|e| format!("截取画面解码失败: {e}"))?;

        let base_dir = if dir.trim().is_empty() {
            Path::new(&source.path)
                .parent()
                .map(|p| p.to_path_buf())
                .unwrap_or_else(|| PathBuf::from("."))
        } else {
            PathBuf::from(&dir)
        };
        std::fs::create_dir_all(&base_dir).map_err(|e| e.to_string())?;

        let stem = Path::new(&source.file_name)
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "frame".to_string());
        let label = frame_label(time_ms);
        let mut target = base_dir.join(format!("{stem}_frame_{label}.jpg"));
        let mut n = 0;
        while target.exists() {
            n += 1;
            target = base_dir.join(format!("{stem}_frame_{label}-{n}.jpg"));
            if n > 9999 {
                break;
            }
        }
        std::fs::write(&target, &bytes).map_err(|e| e.to_string())?;

        let asset = build_exported_asset(
            &source,
            &target,
            image.width(),
            image.height(),
        )?;
        inner.db.upsert_assets(std::slice::from_ref(&asset))?;

        Ok(FrameResult {
            path: target.to_string_lossy().to_string(),
            bytes: bytes.len() as u64,
            asset_id: asset.id,
        })
    })
}

fn frame_label(time_ms: i64) -> String {
    let total = (time_ms.max(0) / 1000) as u64;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    if h > 0 {
        format!("{h:02}h{m:02}m{s:02}s")
    } else if m > 0 {
        format!("{m:02}m{s:02}s")
    } else {
        format!("{s:02}s")
    }
}

/// 用系统默认程序打开（视频、外部编辑器）
#[tauri::command]
pub async fn open_external(path: String) -> Result<(), String> {
    let p = PathBuf::from(&path);
    if !p.exists() {
        return Err("路径不存在".to_string());
    }
    blocking!(move || open_default(&p))
}

/// 命令行 / 资源管理器「打开方式」：解析路径并返回资产 id（未导入的图片只记成单张散图）。
#[tauri::command]
pub async fn open_file_path(state: State<'_, AppState>, path: String) -> Result<OpenTarget, String> {
    let inner = state.shared();
    blocking!(move || entry::resolve_open(&inner, &path))
}

/// 前端取走待处理的外部打开请求（冷启动参数 / 单实例转发）。
#[tauri::command]
pub fn take_open_requests(queue: State<'_, OpenQueue>) -> Vec<String> {
    queue.take()
}

/// 打开 Windows「默认应用」设置页，让用户把 Camera G 选为图片的默认打开程序。
#[tauri::command]
pub fn open_default_apps_settings() -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("cmd")
            .args(["/C", "start", "", "ms-settings:defaultapps"])
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
    #[cfg(not(target_os = "windows"))]
    {
        Err("仅 Windows 需要设置默认应用".to_string())
    }
}

#[cfg(target_os = "windows")]
fn open_default(p: &Path) -> Result<(), String> {
    std::process::Command::new("cmd")
        .args(["/C", "start", ""])
        .arg(p)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[cfg(target_os = "macos")]
fn open_default(p: &Path) -> Result<(), String> {
    std::process::Command::new("open")
        .arg(p)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[cfg(all(unix, not(target_os = "macos")))]
fn open_default(p: &Path) -> Result<(), String> {
    std::process::Command::new("xdg-open")
        .arg(p)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_labels_are_readable() {
        assert_eq!(frame_label(0), "00s");
        assert_eq!(frame_label(2_000), "02s");
        assert_eq!(frame_label(65_000), "01m05s");
        assert_eq!(frame_label(3_725_000), "01h02m05s");
    }

    fn rule(name: &str, template: &str) -> SortRule {
        SortRule {
            name: name.to_string(),
            enabled: true,
            priority: 3,
            match_mode: "filenameContains".to_string(),
            pattern: "a,b".to_string(),
            target_root: "out".to_string(),
            template: template.to_string(),
        }
    }

    #[test]
    fn toml_roundtrip_preserves_plain_rule() {
        let rules = vec![rule("截图", "{Y}/{filename}")];
        let text = rules_to_toml(&rules);
        let back = parse_rules_toml(&text).unwrap();
        assert_eq!(back.len(), 1);
        assert_eq!(back[0].name, "截图");
        assert_eq!(back[0].priority, 3);
        assert_eq!(back[0].match_mode, "filenameContains");
        assert_eq!(back[0].pattern, "a,b");
        assert_eq!(back[0].target_root, "out");
        assert_eq!(back[0].template, "{Y}/{filename}");
    }

    #[test]
    fn toml_roundtrip_preserves_control_chars_and_unicode() {
        let rules = vec![rule("名\n字\t带\x01控制", "含\"引号\"和\\反斜杠")];
        let text = rules_to_toml(&rules);
        let back = parse_rules_toml(&text).expect("控制字符必须转义为合法 TOML");
        assert_eq!(back[0].name, "名\n字\t带\x01控制");
        assert_eq!(back[0].template, "含\"引号\"和\\反斜杠");
    }

    #[test]
    fn toml_roundtrip_empty_rules_is_stable() {
        let text = rules_to_toml(&[]);
        let back = parse_rules_toml(&text).unwrap();
        assert!(back.is_empty());
        // 再次序列化仍可解析（不会因为"没有 [[rule]]"而报错）
        let text2 = rules_to_toml(&back);
        assert!(parse_rules_toml(&text2).unwrap().is_empty());
    }

    #[test]
    fn partial_rule_toml_falls_back_to_field_defaults() {
        let text = "[[rule]]\nname = \"只有名字\"\n";
        let back = parse_rules_toml(text).expect("缺字段不应让整个文件失败");
        assert_eq!(back.len(), 1);
        assert_eq!(back[0].name, "只有名字");
        assert!(back[0].enabled, "缺 enabled 应默认启用");
        assert_eq!(back[0].template, "{Y}/{YM}/{filename}");
    }

    #[test]
    fn settings_tolerates_missing_fields() {
        let s: Settings = serde_json::from_str(r#"{"lastSource":"D:/a"}"#).unwrap();
        assert_eq!(s.last_source, "D:/a");
        assert_eq!(s.last_mode, "Move");
        assert!(s.recursive);
        assert!(s.thumbnails);
        assert!(s.import_paths.is_empty());
        assert_eq!(s.theme, "dark");

        // 显式 false 仍然生效
        let s: Settings =
            serde_json::from_str(r#"{"thumbnails":false,"recursive":false}"#).unwrap();
        assert!(!s.thumbnails);
        assert!(!s.recursive);
    }

    #[test]
    fn built_in_default_rules_parse() {
        let rules = parse_rules_toml(DEFAULT_RULES_TOML).unwrap();
        assert!(!rules.is_empty());
        assert!(rules.iter().any(|r| r.name == "截图归档"));
    }

    struct Temp(PathBuf);
    impl Temp {
        fn new() -> Self {
            use std::sync::atomic::{AtomicUsize, Ordering};
            static SEQ: AtomicUsize = AtomicUsize::new(0);
            let p = std::env::temp_dir().join(format!(
                "photosorter-thumb-{}-{}",
                std::process::id(),
                SEQ.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir_all(&p).unwrap();
            Temp(p)
        }
        fn join(&self, rel: &str) -> PathBuf {
            self.0.join(rel)
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn write_image(path: &Path, w: u32, h: u32, fmt: image::ImageFormat) {
        let img = image::RgbImage::from_fn(w, h, |x, y| {
            image::Rgb([(x % 256) as u8, (y % 256) as u8, 128])
        });
        image::DynamicImage::ImageRgb8(img)
            .save_with_format(path, fmt)
            .unwrap();
    }

    #[test]
    fn thumbnails_decode_every_promised_format() {
        let t = Temp::new();
        for (name, fmt) in [
            ("a.png", image::ImageFormat::Png),
            ("a.jpg", image::ImageFormat::Jpeg),
            ("a.bmp", image::ImageFormat::Bmp),
        ] {
            let p = t.join(name);
            write_image(&p, 200, 120, fmt);
            let data = make_thumbnail(&p, 64).unwrap_or_else(|e| panic!("{name} 应能生成缩略图: {e}"));
            assert!(
                data.starts_with("data:image/jpeg;base64,"),
                "{name} 返回了意外的 data URL"
            );
        }
    }

    #[test]
    fn thumbnail_is_downscaled_to_requested_box() {
        let t = Temp::new();
        let p = t.join("big.png");
        write_image(&p, 1200, 800, image::ImageFormat::Png);
        let data = make_thumbnail(&p, 100).unwrap();
        let raw = data.split(',').nth(1).unwrap();
        let bytes = B64.decode(raw).unwrap();
        let img = image::load_from_memory(&bytes).unwrap();
        assert!(img.width() <= 100 && img.height() <= 100, "缩略图未缩放: {}x{}", img.width(), img.height());
    }

    #[test]
    fn corrupt_or_unsupported_images_error_not_panic() {
        let t = Temp::new();

        // 内容损坏但扩展名合法
        let bad = t.join("bad.png");
        std::fs::write(&bad, b"this is not a png").unwrap();
        assert!(make_thumbnail(&bad, 64).is_err());

        // 扩展名不在白名单内
        let txt = t.join("note.txt");
        std::fs::write(&txt, b"hello").unwrap();
        assert!(make_thumbnail(&txt, 64).is_err());

        // 文件不存在
        assert!(make_thumbnail(&t.join("missing.png"), 64).is_err());
    }

    #[test]
    fn can_thumbnail_matches_decoder_features() {
        assert!(metadata::can_thumbnail(Path::new("a.jpg")));
        assert!(metadata::can_thumbnail(Path::new("a.PNG")));
        assert!(metadata::can_thumbnail(Path::new("a.gif")));
        assert!(metadata::can_thumbnail(Path::new("a.webp")));
        assert!(metadata::can_thumbnail(Path::new("a.bmp")));
        assert!(!metadata::can_thumbnail(Path::new("a.heic")));
        assert!(!metadata::can_thumbnail(Path::new("a.txt")));
    }
}
