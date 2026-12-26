use crate::catalog::model::{Asset, PANORAMA};
use crate::catalog::Db;
use crate::metadata::exif;
use crate::metadata::filename;
use crate::metadata::fingerprint;
use crate::metadata::kind;
use crate::metadata::video as video_meta;
use crate::metadata::xmp;
use crate::metadata::{is_media, PhotoEntry, SRC_MODIFIED, SRC_NONE};
use crate::thumbs::ThumbCache;
use rayon::prelude::*;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::UNIX_EPOCH;
use tauri::{AppHandle, Emitter};

const SKIP_DIRS: &[&str] = &["$RECYCLE.BIN", "System Volume Information", "__MACOSX", ".git"];

/// Tauri 全局状态句柄（内部 Arc 可移入阻塞线程池）
pub struct AppState {
    inner: Arc<Inner>,
}

impl AppState {
    pub fn new(data_dir: PathBuf) -> Result<Self, String> {
        let db = Db::open(&data_dir.join("catalog.db"))?;
        let thumbs = ThumbCache::new(data_dir.join("thumbs"));

        // 旧版本的元数据缓存已被索引取代：删掉它，避免留一份 3 MB 的死数据
        let legacy = data_dir.join("cache.json");
        if legacy.exists() {
            let _ = std::fs::remove_file(legacy);
        }

        Ok(Self {
            inner: Arc::new(Inner {
                data_dir,
                db,
                thumbs,
            }),
        })
    }

    /// 获取可跨线程共享的内部状态
    pub fn shared(&self) -> Arc<Inner> {
        self.inner.clone()
    }
}

/// 应用数据目录 + 索引 + 缩略图缓存
pub struct Inner {
    pub data_dir: PathBuf,
    pub db: Db,
    pub thumbs: ThumbCache,
}

impl Inner {
    pub fn ensure_dir(&self) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.data_dir)
    }

    pub fn rules_path(&self) -> PathBuf {
        self.data_dir.join("rules.toml")
    }
    pub fn settings_path(&self) -> PathBuf {
        self.data_dir.join("settings.json")
    }
    pub fn undo_path(&self) -> PathBuf {
        self.data_dir.join("undo_log.json")
    }
}

#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct ScanProgress {
    current: usize,
    total: usize,
    current_file: String,
}

/// 递归收集图片与视频文件路径
pub fn collect_files(root: &Path, recursive: bool) -> Result<Vec<PathBuf>, String> {
    if !root.exists() {
        return Err(format!("目录不存在: {}", root.display()));
    }
    if !root.is_dir() {
        return Err(format!("不是目录: {}", root.display()));
    }
    let walker = walkdir::WalkDir::new(root)
        .max_depth(if recursive { usize::MAX } else { 1 })
        .follow_links(false)
        .into_iter()
        .filter_entry(|e| {
            let name = e.file_name().to_string_lossy();
            if e.depth() == 0 {
                return true;
            }
            if e.file_type().is_dir() {
                !name.starts_with('.') && !SKIP_DIRS.contains(&name.as_ref())
            } else {
                true
            }
        });
    let mut files = Vec::new();
    let mut skipped = 0usize;
    for entry in walker {
        // 单条遍历失败（权限、损坏的重解析点、超长路径等）只跳过该项，
        // 绝不能让整个扫描作废
        let Ok(entry) = entry else {
            skipped += 1;
            continue;
        };
        if entry.file_type().is_file() && is_media(entry.path()) {
            files.push(entry.path().to_path_buf());
        }
    }
    if skipped > 0 {
        eprintln!("扫描期间跳过 {skipped} 个无法访问的目录项");
    }
    files.sort();
    Ok(files)
}

/// 扫描目录：解析元数据 → 写入索引 → 返回给整理台的条目
pub fn scan(
    app: Option<&AppHandle>,
    state: &Arc<Inner>,
    root: &Path,
    recursive: bool,
) -> Result<Vec<PhotoEntry>, String> {
    let emit = |p: ScanProgress| {
        if let Some(app) = app {
            let _ = app.emit("scan-progress", p);
        }
    };

    let files = collect_files(root, recursive)?;
    let root_id = state.db.ensure_root(&root.to_string_lossy())?;

    // 先把本根已有的资产读进内存：两万条逐条查询要几十秒，一次取完是几十毫秒
    let known: std::collections::HashMap<String, Asset> = state
        .db
        .assets_for_root(Some(root_id))?
        .into_iter()
        .map(|asset| (asset.path.clone(), asset))
        .collect();

    state.db.begin_scan(root_id)?;

    let total = files.len();
    emit(ScanProgress {
        current: 0,
        total,
        current_file: String::new(),
    });

    let done = AtomicUsize::new(0);
    let mut entries: Vec<PhotoEntry> = Vec::with_capacity(total);
    let chunk = 512usize;

    for slice in files.chunks(chunk) {
        let built: Vec<(PhotoEntry, Asset)> = slice
            .par_iter()
            .filter_map(|p| build_entry(root_id, root, p, &known))
            .collect();

        let assets: Vec<Asset> = built.iter().map(|(_, a)| a.clone()).collect();
        state.db.upsert_assets(&assets)?;
        entries.extend(built.into_iter().map(|(entry, _)| entry));

        let current = done.fetch_add(slice.len(), Ordering::Relaxed) + slice.len();
        emit(ScanProgress {
            current,
            total,
            current_file: slice
                .last()
                .map(|p| p.file_name().unwrap_or_default().to_string_lossy().to_string())
                .unwrap_or_default(),
        });
    }

    state.db.finish_scan(root_id)?;

    // 有时间的按时间倒序在前，无时间靠后；同组按文件名
    entries.sort_by(|a, b| match (&a.shot_time, &b.shot_time) {
        (Some(x), Some(y)) => y.cmp(x).then_with(|| a.file_name.cmp(&b.file_name)),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => a.file_name.cmp(&b.file_name),
    });

    Ok(entries)
}

/// 从资源管理器直接打开、但所在目录尚未导入相册的单张图片。
///
/// 只为查看 / 编辑建一条资产记录：`root_id = 0` 不是任何库根，所以不会出现在
/// 时间流、胶片条、整理台或 HUD 计数里；文件以后被正常导入时，scanner 的按路径
/// upsert 会把它接管成真正的库内资产（同一个 id，原来的编辑记录继续有效）。
pub fn external_asset(path: &Path) -> Result<Asset, String> {
    let parent = path
        .parent()
        .ok_or_else(|| format!("无法确定文件所在目录: {}", path.display()))?;
    let known: std::collections::HashMap<String, Asset> = std::collections::HashMap::new();
    build_entry(0, parent, path, &known)
        .map(|(_, asset)| asset)
        .ok_or_else(|| format!("无法读取该文件: {}", path.display()))
}

fn build_entry(
    root_id: i64,
    root: &Path,
    path: &Path,
    known: &std::collections::HashMap<String, Asset>,
) -> Option<(PhotoEntry, Asset)> {
    let meta = std::fs::metadata(path).ok()?;
    let size = meta.len();
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let key = path.to_string_lossy().to_string();

    // 索引命中：mtime + size 都没变，直接复用，不再解析
    if let Some(existing) = known.get(&key) {
        if existing.mtime == mtime && existing.size as u64 == size {
            let entry = to_entry(existing);
            return Some((entry, existing.clone()));
        }
    }

    let mut entry = PhotoEntry::from_path(path, size, mtime);

    // 第一级兜底：EXIF 拍摄时间
    if let Some(info) = exif::read(path) {
        exif::apply(&mut entry, info);
    }
    // 第二级兜底：文件名日期
    if entry.shot_time.is_none() {
        filename::apply(&mut entry);
    }
    // 第三级兜底：文件修改时间
    if entry.shot_time.is_none() {
        entry.shot_time = Some(exif::format_unix_local(mtime));
        entry.date_source = SRC_MODIFIED.to_string();
    }
    if entry.date_source == SRC_NONE {
        entry.date_source = SRC_MODIFIED.to_string();
    }

    let ext = entry.ext.clone();
    let media_kind = kind::kind_of(&ext);

    let mut width = entry.width;
    let mut height = entry.height;
    let mut duration_ms = None;
    let mut codec = None;

    if media_kind == "video" {
        if let Some(info) = video_meta::read(path) {
            duration_ms = info.duration_ms;
            codec = info.codec;
            let (w, h) = (info.width, info.height);
            if info.rotation == 90 || info.rotation == 270 {
                width = h;
                height = w;
            } else {
                width = w;
                height = h;
            }
        }
    }

    // XMP 只在没有 EXIF 机型或特殊容器时读，且按格式限定读取预算，
    // 否则两万张无 EXIF 的截图会白读十几 GB。
    let xmp_budget: u64 = match ext.as_str() {
        "dng" | "arw" | "cr2" | "cr3" | "nef" | "nrw" | "orf" | "raf" | "rw2" | "pef" | "srw"
        | "gpr" | "3fr" | "erf" | "mef" | "mos" | "mrw" | "x3f" => 512 * 1024,
        "heic" | "heif" | "tif" | "tiff" => 256 * 1024,
        "jpg" | "jpeg" => 96 * 1024,
        _ => 0,
    };
    let xmp_info = if media_kind != "video"
        && xmp_budget > 0
        && (entry.camera.is_none() || media_kind == "raw")
    {
        xmp::read(path, xmp_budget)
    } else {
        None
    };

    let camera = entry
        .camera
        .clone()
        .or_else(|| xmp_info.as_ref().and_then(|x| x.model.clone()));
    let device = kind::device_of(&ext, camera.as_deref());

    let mut flags = 0i64;
    if kind::is_panorama(width, height) || xmp_info.as_ref().map(|x| x.panorama).unwrap_or(false) {
        flags |= PANORAMA;
    }

    let fingerprint = fingerprint::of(path, size).unwrap_or_default();
    let taken_at = entry
        .shot_time
        .clone()
        .unwrap_or_else(|| exif::format_unix_local(mtime));

    let rel_dir = path
        .parent()
        .and_then(|dir| dir.strip_prefix(root).ok())
        .map(|dir| dir.to_string_lossy().replace('\\', "/"))
        .unwrap_or_default();

    let asset = Asset {
        id: entry.id.clone(),
        root_id,
        path: key,
        file_name: entry.file_name.clone(),
        stem: entry.stem.clone(),
        rel_dir,
        kind: media_kind.to_string(),
        ext,
        size: size as i64,
        mtime,
        fingerprint,
        taken_at,
        taken_src: entry.date_source.clone(),
        width: width.map(|v| v as i64),
        height: height.map(|v| v as i64),
        duration_ms,
        codec,
        camera,
        device,
        flags,
        thumb_state: "pending".to_string(),
        stack_id: None,
        missing: 0,
        has_exif: entry.has_exif,
        edit_hash: String::new(),
        edited: false,
    };

    entry.camera = asset.camera.clone();
    Some((entry, asset))
}

fn to_entry(asset: &Asset) -> PhotoEntry {
    PhotoEntry {
        id: asset.id.clone(),
        path: asset.path.clone(),
        file_name: asset.file_name.clone(),
        stem: asset.stem.clone(),
        ext: asset.ext.clone(),
        size: asset.size as u64,
        modified: exif::format_unix_local(asset.mtime),
        shot_time: Some(asset.taken_at.clone()).filter(|s| !s.is_empty()),
        date_source: asset.taken_src.clone(),
        camera: asset.camera.clone(),
        width: asset.width.map(|v| v as u32),
        height: asset.height.map(|v| v as u32),
        has_exif: asset.has_exif,
        thumb: crate::metadata::can_thumbnail(Path::new(&asset.path)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metadata::SRC_FILENAME;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static SEQ: AtomicUsize = AtomicUsize::new(0);

    struct Temp(PathBuf);
    impl Temp {
        fn new() -> Self {
            let p = std::env::temp_dir().join(format!(
                "photosorter-scan-{}-{}",
                std::process::id(),
                SEQ.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir_all(&p).unwrap();
            Temp(p)
        }
        fn join(&self, rel: &str) -> PathBuf {
            self.0.join(rel)
        }
        fn write(&self, rel: &str, bytes: &[u8]) {
            let p = self.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, bytes).unwrap();
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn state_at(dir: &Path) -> Arc<Inner> {
        Arc::new(Inner {
            data_dir: dir.to_path_buf(),
            db: Db::open(&dir.join("catalog.db")).unwrap(),
            thumbs: ThumbCache::new(dir.join("thumbs")),
        })
    }

    #[test]
    fn recursive_scan_collects_images_only() {
        let t = Temp::new();
        t.write("IMG_20240309_101500.jpg", b"fake");
        t.write("Screenshot_2024-03-10.png", b"fake");
        t.write("notes.txt", b"fake");
        t.write("sub/deep/DSC_0001.jpeg", b"fake");
        t.write(".hidden/secret.jpg", b"fake");

        let state = state_at(&t.join("appdata"));
        let photos = scan(None, &state, &t.0, true).unwrap();
        let names: Vec<&str> = photos.iter().map(|p| p.file_name.as_str()).collect();

        assert_eq!(photos.len(), 3, "应忽略 txt 与隐藏目录：{names:?}");
        assert!(names.contains(&"IMG_20240309_101500.jpg"));
        assert!(names.contains(&"Screenshot_2024-03-10.png"));
        assert!(names.contains(&"DSC_0001.jpeg"));
        assert!(!names.contains(&"notes.txt"));
        assert!(!names.contains(&"secret.jpg"));
    }

    /// 视频文件必须能被扫描到（策略可按 mp4 等扩展名归档）
    #[test]
    fn scan_includes_video_files() {
        let t = Temp::new();
        t.write("VID_20240309_101500.mp4", b"fake");
        t.write("clip.mov", b"fake");
        t.write("movie.MKV", b"fake");
        t.write("clip.webm", b"fake");
        t.write("notes.txt", b"fake");

        let state = state_at(&t.join("appdata"));
        let photos = scan(None, &state, &t.0, true).unwrap();
        let mut names: Vec<String> = photos.iter().map(|p| p.file_name.clone()).collect();
        names.sort();
        assert_eq!(
            names,
            vec![
                "VID_20240309_101500.mp4".to_string(),
                "clip.mov".to_string(),
                "clip.webm".to_string(),
                "movie.MKV".to_string()
            ],
            "应扫到 4 个视频，且忽略 txt"
        );

        let vid = photos.iter().find(|p| p.ext == "mp4").unwrap();
        assert!(!vid.thumb, "mp4 不应请求缩略图");
        assert_eq!(vid.date_source, SRC_FILENAME);
        assert_eq!(vid.shot_time.as_deref(), Some("2024-03-09T10:15:00"));
    }

    #[test]
    fn thumb_flag_reflects_decoder_support() {
        let t = Temp::new();
        t.write("a.jpg", b"fake");
        t.write("b.mp4", b"fake");
        t.write("c.arw", b"fake");

        let state = state_at(&t.join("appdata"));
        let photos = scan(None, &state, &t.0, true).unwrap();
        for p in &photos {
            match p.ext.as_str() {
                "jpg" => assert!(p.thumb, "jpg 应可生成缩略图"),
                _ => assert!(!p.thumb, "{} 不应可生成缩略图", p.ext),
            }
        }
    }

    #[test]
    fn non_recursive_stays_shallow() {
        let t = Temp::new();
        t.write("a.jpg", b"fake");
        t.write("sub/b.jpg", b"fake");

        let state = state_at(&t.join("appdata"));
        let photos = scan(None, &state, &t.0, false).unwrap();
        assert_eq!(photos.len(), 1);
        assert_eq!(photos[0].file_name, "a.jpg");
    }

    #[test]
    fn date_falls_back_to_filename_then_mtime() {
        let t = Temp::new();
        t.write("IMG_20240309_101500.jpg", b"fake");
        t.write("mystery.jpg", b"fake");

        let state = state_at(&t.join("appdata"));
        let photos = scan(None, &state, &t.0, true).unwrap();

        let named = photos.iter().find(|p| p.file_name == "IMG_20240309_101500.jpg").unwrap();
        assert_eq!(named.date_source, SRC_FILENAME);
        assert_eq!(named.shot_time.as_deref(), Some("2024-03-09T10:15:00"));

        let mystery = photos.iter().find(|p| p.file_name == "mystery.jpg").unwrap();
        assert_eq!(mystery.date_source, SRC_MODIFIED);
        assert!(mystery.shot_time.is_some());
        assert!(!mystery.has_exif);
    }

    /// 三级来源必须输出同一格式（19 字符本地 naive），否则 mtime 兜底会把
    /// 凌晨的照片归到前一天的 {Y}/{YM}
    #[test]
    fn mtime_fallback_is_local_naive_not_utc_rfc3339() {
        let t = Temp::new();
        t.write("mystery.jpg", b"fake");
        let state = state_at(&t.join("appdata"));
        let photos = scan(None, &state, &t.0, true).unwrap();
        let s = photos[0].shot_time.as_deref().unwrap();
        assert_eq!(s.chars().count(), 19, "应为 YYYY-MM-DDTHH:MM:SS，实际: {s}");
        assert!(s.is_ascii(), "应为 ASCII，实际: {s}");
        assert_eq!(&s[10..11], "T", "实际: {s}");
    }

    /// 一条不可访问的目录项只跳过该项，绝不让整次扫描作废
    #[test]
    fn one_bad_entry_does_not_kill_the_scan() {
        let t = Temp::new();
        t.write("good.jpg", b"fake");
        let mut deep = t.0.clone();
        for i in 0..40 {
            deep.push(format!("a_very_long_directory_name_here_{i:02}"));
        }
        let _ = std::fs::create_dir_all(&deep);
        let _ = std::fs::write(deep.join("deep.jpg"), b"fake");

        let state = state_at(&t.join("appdata"));
        let photos = scan(None, &state, &t.0, true).unwrap();
        assert!(
            photos.iter().any(|p| p.file_name == "good.jpg"),
            "顶层好文件必须被扫描到（实际 {} 条）",
            photos.len()
        );
    }

    fn write_real(dir: &Path, name: &str, fmt: image::ImageFormat) {
        let p = dir.join(name);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        let img = image::RgbImage::from_fn(320, 240, |x, y| {
            image::Rgb([(x % 256) as u8, (y % 256) as u8, 90])
        });
        image::DynamicImage::ImageRgb8(img)
            .save_with_format(&p, fmt)
            .unwrap();
    }

    /// 真实图片端到端：扫描 → 三级时间兜底 → 缩略图 → 干跑 → 执行 → 撤销
    #[test]
    fn end_to_end_pipeline_with_real_images() {
        use crate::executor;
        use crate::policy::{self, SortRule};
        use crate::undo;

        let t = Temp::new();
        let src = t.join("src");
        let out = t.join("out");
        let state = state_at(&t.join("appdata"));

        write_real(&src, "IMG_20240309_101500.jpg", image::ImageFormat::Jpeg);
        write_real(&src, "Screenshot_2024-03-10.png", image::ImageFormat::Png);
        write_real(&src, "mystery.jpg", image::ImageFormat::Jpeg);
        write_real(&src, "sub/20231115_backup_20240102.jpg", image::ImageFormat::Jpeg);

        let photos = scan(None, &state, &src, true).unwrap();
        assert_eq!(photos.len(), 4, "应扫到 4 张真实图片");

        let named = photos
            .iter()
            .find(|p| p.file_name == "IMG_20240309_101500.jpg")
            .unwrap();
        assert_eq!(named.date_source, SRC_FILENAME);
        assert_eq!(named.shot_time.as_deref(), Some("2024-03-09T10:15:00"));

        let backup = photos
            .iter()
            .find(|p| p.file_name == "20231115_backup_20240102.jpg")
            .unwrap();
        assert_eq!(
            backup.shot_time.as_deref(),
            Some("2024-01-02T00:00:00"),
            "应取后一个日期而不是备份戳"
        );

        let mystery = photos.iter().find(|p| p.file_name == "mystery.jpg").unwrap();
        assert_eq!(mystery.date_source, SRC_MODIFIED);
        assert_eq!(mystery.shot_time.as_deref().unwrap().chars().count(), 19);

        for p in &photos {
            let data = crate::commands::make_thumbnail(Path::new(&p.path), 64)
                .unwrap_or_else(|e| panic!("{} 缩略图失败: {e}", p.file_name));
            assert!(data.starts_with("data:image/jpeg;base64,"));
        }

        // 索引里的资产也要能走新的缩略图管线（指纹 + 缓存）
        let page = state
            .db
            .page(&crate::catalog::model::Filters::default(), None, 10)
            .unwrap();
        assert_eq!(page.total, 4, "扫描应把 4 张图写入索引");
        for asset in &page.items {
            assert!(!asset.fingerprint.is_empty(), "指纹必须写入索引");
            let thumb = crate::thumbs::generate(asset, 320, &state.thumbs)
                .unwrap_or_else(|e| panic!("{} 索引缩略图失败: {e}", asset.file_name));
            assert_eq!(&thumb[..2], &[0xFF, 0xD8], "缩略图应为 JPEG");
            assert!(state.thumbs.get(&asset.fingerprint, 320).is_some(), "应落盘缓存");
        }

        let rules = vec![
            SortRule {
                name: "截图归档".to_string(),
                enabled: true,
                priority: 1,
                match_mode: "filenameContains".to_string(),
                pattern: "screenshot".to_string(),
                target_root: String::new(),
                template: "{Y}/{YM}/截图/{filename}".to_string(),
            },
            SortRule {
                name: "按年月归档".to_string(),
                enabled: true,
                priority: 9,
                match_mode: "any".to_string(),
                pattern: String::new(),
                target_root: String::new(),
                template: "{Y}/{YM}/{filename}".to_string(),
            },
        ];
        let (previews, stats) = policy::preview(&photos, &rules, &out, "Move");
        assert_eq!(stats.matched, 4, "全部应命中规则");
        let shot = previews
            .iter()
            .find(|p| p.source_name == "Screenshot_2024-03-10.png")
            .unwrap();
        assert_eq!(shot.target_rel, "2024/202403/截图/Screenshot_2024-03-10.png");
        assert_eq!(shot.rule_name, "截图归档");

        let log = t.join("undo.json");
        let res = executor::execute(None, &previews, "Move", &log, &out).unwrap();
        assert_eq!(res.moved, 4, "messages: {:?}", res.messages);
        assert!(out.join("2024/202403/截图/Screenshot_2024-03-10.png").exists());
        assert!(out.join("2024/202403/IMG_20240309_101500.jpg").exists());
        assert!(out.join("2024/202401/20231115_backup_20240102.jpg").exists());

        let mystery_moved = walkdir::WalkDir::new(&out)
            .into_iter()
            .filter_map(|e| e.ok())
            .any(|e| e.file_name() == std::ffi::OsStr::new("mystery.jpg"));
        assert!(mystery_moved, "mystery.jpg 应被移动到目标树中");
        assert!(!src.join("mystery.jpg").exists(), "Move 后源文件应消失");

        let back = undo::undo(&log);
        assert_eq!(back.restored, 4, "messages: {:?}", back.messages);
        assert!(src.join("IMG_20240309_101500.jpg").exists());
        assert!(src.join("sub/20231115_backup_20240102.jpg").exists());
        assert!(src.join("mystery.jpg").exists());
        assert!(src.join("Screenshot_2024-03-10.png").exists());

        let orig = std::fs::read(src.join("mystery.jpg")).unwrap();
        assert!(!orig.is_empty(), "还原后文件内容不得丢失");
    }

    /// 二次扫描命中索引：不重新解析，条目与 id 稳定
    #[test]
    fn second_scan_hits_index() {
        let t = Temp::new();
        t.write("a.jpg", b"fake");
        let state = state_at(&t.join("appdata"));

        let first = scan(None, &state, &t.0, true).unwrap();
        let second = scan(None, &state, &t.0, true).unwrap();

        assert_eq!(first.len(), second.len());
        assert_eq!(first[0].id, second[0].id, "命中索引后 id 必须稳定");
        assert_eq!(first[0].date_source, second[0].date_source);

        let page = state
            .db
            .page(&crate::catalog::model::Filters::default(), None, 10)
            .unwrap();
        assert_eq!(page.total, 1, "索引里应只有一条");
    }

    #[test]
    fn results_sorted_by_time_desc() {
        let t = Temp::new();
        t.write("old_20200101_000000.jpg", b"fake");
        t.write("new_20240309_101500.jpg", b"fake");
        t.write("mid_20220707_070707.jpg", b"fake");

        let state = state_at(&t.join("appdata"));
        let photos = scan(None, &state, &t.0, true).unwrap();
        let order: Vec<&str> = photos.iter().map(|p| p.file_name.as_str()).collect();
        assert_eq!(
            order,
            vec![
                "new_20240309_101500.jpg",
                "mid_20220707_070707.jpg",
                "old_20200101_000000.jpg"
            ]
        );
    }

    #[test]
    fn missing_directory_errors() {
        let t = Temp::new();
        let state = state_at(&t.join("appdata"));
        assert!(scan(None, &state, &t.join("nope"), true).is_err());
        t.write("file.jpg", b"fake");
        assert!(scan(None, &state, &t.join("file.jpg"), true).is_err());
    }
}
