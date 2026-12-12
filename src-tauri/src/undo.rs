use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

/// 单条文件操作记录
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UndoEntry {
    pub original: String,
    pub target: String,
    pub timestamp: String,
    /// move | copy | hardlink
    pub action: String,
    pub size: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UndoBatch {
    pub id: String,
    pub time: String,
    pub mode: String,
    pub count: usize,
    pub entries: Vec<UndoEntry>,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct UndoResult {
    pub undone: bool,
    pub batch_id: String,
    pub restored: usize,
    pub removed: usize,
    /// 无法自动回滚、已从日志中清除的条目数（需用户手动处理）
    pub dropped: usize,
    pub failed: usize,
    pub messages: Vec<String>,
}

const MAX_BATCHES: usize = 20;

/// 撤销日志读改写的全局互斥：防止并发 execute/undo 互相覆盖记录
static LOG_LOCK: Mutex<()> = Mutex::new(());
/// 批次序号：保证同毫秒内 id 唯一
static BATCH_SEQ: AtomicU64 = AtomicU64::new(0);

pub fn load(path: &Path) -> Vec<UndoBatch> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str::<Vec<UndoBatch>>(&t).ok())
        .unwrap_or_default()
}

/// 原子落盘：先写临时文件再改名，避免崩溃留下半个 JSON
pub fn save(path: &Path, mut batches: Vec<UndoBatch>) -> std::io::Result<()> {
    if batches.len() > MAX_BATCHES {
        batches = batches.split_off(batches.len() - MAX_BATCHES);
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let text = serde_json::to_string_pretty(&batches)
        .map_err(|e| std::io::Error::other(format!("撤销日志序列化失败: {e}")))?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)
}

/// 可写性探测：在做任何破坏性操作前确认撤销日志能落盘，
/// 失败则让调用方中止整理，避免"文件已动但无法撤销"。
pub fn preflight(path: &Path) -> std::io::Result<()> {
    let _guard = LOG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    save(path, load(path))
}

pub fn push(path: &Path, batch: UndoBatch) -> std::io::Result<()> {
    let _guard = LOG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut batches = load(path);
    batches.push(batch);
    save(path, batches)
}

pub fn last_batch(path: &Path) -> Option<UndoBatch> {
    let _guard = LOG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    load(path).pop()
}

/// 只删除第一个匹配 id 的批次（id 保证唯一，这里再兜一层防止误删同名批次）
pub fn remove_batch(path: &Path, id: &str) {
    let _guard = LOG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut batches = load(path);
    if let Some(pos) = batches.iter().position(|b| b.id == id) {
        batches.remove(pos);
        let _ = save(path, batches);
    }
}

/// 用新内容整体替换某批次（撤销过程中缩减 entries）
fn update_batch(path: &Path, id: &str, entries: Vec<UndoEntry>) {
    let _guard = LOG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut batches = load(path);
    for b in batches.iter_mut() {
        if b.id == id {
            b.count = entries.len();
            b.entries = entries;
            break;
        }
    }
    let _ = save(path, batches);
}

pub fn new_batch(mode: &str) -> UndoBatch {
    let now = chrono::Local::now();
    UndoBatch {
        id: format!(
            "{}-{}-{:03}",
            now.format("%Y%m%d-%H%M%S-%3f"),
            std::process::id(),
            BATCH_SEQ.fetch_add(1, Ordering::Relaxed)
        ),
        time: now.to_rfc3339(),
        mode: mode.to_string(),
        count: 0,
        entries: Vec::new(),
    }
}

pub fn ensure_parent(path: &Path) -> std::io::Result<()> {
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p)?;
    }
    Ok(())
}

/// 路径是否指向同一位置（Windows 大小写不敏感）——实现见 `metadata::same_path`
pub use crate::metadata::same_path;

/// 撤销一次整理：按记录的逆序回滚
///
/// 语义：本批次执行完一次后整体退役（成功项与无法回滚项都从日志移除），
/// 保证撤销栈不会被个别失败条目永久堵塞，无法回滚的项会在消息里列明供手动处理。
pub fn undo(path: &Path) -> UndoResult {
    let Some(batch) = last_batch(path) else {
        return UndoResult {
            messages: vec!["没有可撤销的记录".to_string()],
            ..Default::default()
        };
    };

    let mut result = UndoResult {
        undone: true,
        batch_id: batch.id.clone(),
        ..Default::default()
    };
    let mut kept: Vec<UndoEntry> = Vec::new();

    for entry in batch.entries.iter().rev() {
        let target = PathBuf::from(&entry.target);
        let original = PathBuf::from(&entry.original);
        let r = match entry.action.as_str() {
            "move" => {
                if !target.exists() {
                    Err(UndoIssue::Gone(format!("目标文件已不存在: {}", entry.target)))
                } else if let Err(e) = ensure_parent(&original) {
                    Err(UndoIssue::Conflict(e.to_string()))
                } else if original.exists() {
                    Err(UndoIssue::Conflict(format!(
                        "原位置已被占用: {}（文件仍在 {}）",
                        entry.original, entry.target
                    )))
                } else {
                    move_file(&target, &original)
                        .map_err(|e| UndoIssue::Conflict(e.to_string()))
                }
            }
            "hardlink" | "copy" => {
                if target.exists() {
                    std::fs::remove_file(&target).map_err(|e| UndoIssue::Conflict(e.to_string()))
                } else {
                    Err(UndoIssue::Gone(format!("副本已不存在: {}", entry.target)))
                }
            }
            other => Err(UndoIssue::Gone(format!("未知操作类型 {other}，跳过"))),
        };
        match r {
            Ok(()) => {
                if entry.action == "move" {
                    result.restored += 1;
                } else {
                    result.removed += 1;
                }
            }
            Err(UndoIssue::Gone(msg)) => {
                // 已经回滚过 / 文件消失：从日志移除，不再阻塞后续批次
                result.dropped += 1;
                if result.messages.len() < 50 {
                    result.messages.push(msg);
                }
            }
            Err(UndoIssue::Conflict(msg)) => {
                // 保留该条目以便重试，但即便失败也把批次内其他条目清干净
                result.failed += 1;
                kept.push(entry.clone());
                if result.messages.len() < 50 {
                    result.messages.push(msg);
                }
            }
        }
    }

    // 成功项与 Gone 项已剔除，只剩可重试的冲突项；为空则整批退役
    if kept.is_empty() {
        remove_batch(path, &batch.id);
    } else {
        kept.reverse();
        update_batch(path, &batch.id, kept);
    }

    if result.messages.is_empty() {
        result
            .messages
            .push(format!("已撤销 {} 项操作", result.restored + result.removed));
    }
    result
}

enum UndoIssue {
    /// 客观上已不可回滚（目标消失等），应从日志移除
    Gone(String),
    /// 可能可重试的冲突（占用、权限），保留在日志中
    Conflict(String),
}

/// 独占移动文件：绝不覆盖已有目标
///
/// 1. 同卷下用 `hard_link` 建立新名字（目标存在时天然失败），再删旧名字；
/// 2. 跨设备/不支持硬链接时用 `create_new` 独占创建目标后复制，最后删源。
pub fn move_file(from: &Path, to: &Path) -> std::io::Result<()> {
    if same_path(from, to) {
        return Ok(());
    }
    if let Err(e) = ensure_parent(to) {
        return Err(e);
    }
    if std::fs::hard_link(from, to).is_ok() {
        return std::fs::remove_file(from);
    }
    // 跨设备 / 不支持硬链接：独占创建目标后复制（失败会清理半截文件），最后删源
    copy_file_exclusive(from, to)?;
    std::fs::remove_file(from)
}

/// 独占复制：目标已存在时报错，不覆盖
pub fn copy_file_exclusive(from: &Path, to: &Path) -> std::io::Result<()> {
    if same_path(from, to) {
        return Ok(());
    }
    ensure_parent(to)?;
    let mut out = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(to)?;
    let mut inp = std::fs::File::open(from)?;
    match std::io::copy(&mut inp, &mut out) {
        Ok(_) => {
            out.flush()?;
            Ok(())
        }
        Err(e) => {
            drop(out);
            let _ = std::fs::remove_file(to); // 清理半截文件
            Err(e)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static SEQ: AtomicUsize = AtomicUsize::new(0);

    struct Temp(PathBuf);
    impl Temp {
        fn new() -> Self {
            let p = std::env::temp_dir().join(format!(
                "photosorter-test-{}-{}",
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

    fn entry(orig: &str, target: &str, action: &str) -> UndoEntry {
        UndoEntry {
            original: orig.to_string(),
            target: target.to_string(),
            timestamp: "now".to_string(),
            action: action.to_string(),
            size: 1,
        }
    }

    fn push_batch(log: &Path, action: &str, orig: &Path, target: &Path) -> UndoBatch {
        let mut batch = new_batch("Move");
        batch.count = 1;
        batch
            .entries
            .push(entry(&orig.to_string_lossy(), &target.to_string_lossy(), action));
        push(log, batch.clone()).unwrap();
        batch
    }

    #[test]
    fn undo_restores_moved_file() {
        let t = Temp::new();
        let src = t.join("a/x.txt");
        let dst = t.join("b/y/x.txt");
        std::fs::create_dir_all(src.parent().unwrap()).unwrap();
        std::fs::create_dir_all(dst.parent().unwrap()).unwrap();
        std::fs::write(&src, b"hello").unwrap();
        move_file(&src, &dst).unwrap();
        assert!(!src.exists() && dst.exists());

        let log = t.join("undo.json");
        push_batch(&log, "move", &src, &dst);

        let res = undo(&log);
        assert!(res.undone && res.restored == 1 && res.failed == 0 && res.dropped == 0);
        assert!(src.exists() && !dst.exists());
        assert_eq!(std::fs::read(&src).unwrap(), b"hello");
        assert!(last_batch(&log).is_none(), "成功的批次应从日志中移除");
    }

    #[test]
    fn undo_removes_copy_and_hardlink() {
        let t = Temp::new();
        let src = t.join("a/x.txt");
        let dst = t.join("b/x.txt");
        std::fs::create_dir_all(src.parent().unwrap()).unwrap();
        std::fs::create_dir_all(dst.parent().unwrap()).unwrap();
        std::fs::write(&src, b"data").unwrap();
        copy_file_exclusive(&src, &dst).unwrap();

        let log = t.join("undo.json");
        push_batch(&log, "copy", &src, &dst);

        let res = undo(&log);
        assert_eq!(res.removed, 1);
        assert!(src.exists(), "源文件必须保留");
        assert!(!dst.exists(), "副本应被删除");
    }

    #[test]
    fn missing_target_drops_entry_and_retires_batch() {
        let t = Temp::new();
        let log = t.join("undo.json");
        let orig = t.join("a");
        let target = t.join("b");
        push_batch(&log, "move", &orig, &target);

        let res = undo(&log);
        assert!(res.undone && res.dropped == 1 && res.restored == 0 && res.failed == 0);
        assert!(!res.messages.is_empty());
        assert!(
            last_batch(&log).is_none(),
            "目标消失的条目不应永久堵塞撤销栈"
        );
    }

    #[test]
    fn conflict_entry_is_kept_for_retry_but_batch_shrinks() {
        let t = Temp::new();
        let log = t.join("undo.json");
        let src = t.join("in/x.txt");
        let dst = t.join("out/x.txt");
        std::fs::create_dir_all(src.parent().unwrap()).unwrap();
        std::fs::create_dir_all(dst.parent().unwrap()).unwrap();
        std::fs::write(&dst, b"moved-aside").unwrap();
        std::fs::write(&src, b"blocking").unwrap();

        let mut batch = new_batch("Move");
        batch.count = 2;
        batch
            .entries
            .push(entry(&src.to_string_lossy(), &dst.to_string_lossy(), "move"));
        let gone_src = t.join("in/gone.txt");
        let gone_dst = t.join("out/gone.txt");
        batch.entries.push(entry(
            &gone_src.to_string_lossy(),
            &gone_dst.to_string_lossy(),
            "move",
        ));
        push(&log, batch).unwrap();

        let res = undo(&log);
        assert_eq!(res.dropped, 1, "目标消失的条目应被清除");
        assert_eq!(res.failed, 1, "原位置被占用的条目应保留重试");

        // 冲突项仍在日志里
        let left = last_batch(&log).expect("冲突项应保留");
        assert_eq!(left.entries.len(), 1);
        assert_eq!(left.entries[0].original, src.to_string_lossy());

        // 用户腾出原位置后重试即可恢复
        std::fs::remove_file(&src).unwrap();
        let res2 = undo(&log);
        assert_eq!(res2.restored, 1, "messages: {:?}", res2.messages);
        assert_eq!(std::fs::read_to_string(&src).unwrap(), "moved-aside");
        assert!(last_batch(&log).is_none());
    }

    #[test]
    fn move_file_refuses_to_overwrite_existing_target() {
        let t = Temp::new();
        let src = t.join("src.txt");
        let dst = t.join("dst.txt");
        std::fs::write(&src, b"new").unwrap();
        std::fs::write(&dst, b"precious").unwrap();

        assert!(move_file(&src, &dst).is_err());
        assert_eq!(std::fs::read_to_string(&dst).unwrap(), "precious");
        assert_eq!(std::fs::read_to_string(&src).unwrap(), "new");
    }

    #[test]
    fn copy_exclusive_refuses_to_overwrite() {
        let t = Temp::new();
        let src = t.join("src.txt");
        let dst = t.join("dst.txt");
        std::fs::write(&src, b"new").unwrap();
        std::fs::write(&dst, b"precious").unwrap();

        assert!(copy_file_exclusive(&src, &dst).is_err());
        assert_eq!(std::fs::read_to_string(&dst).unwrap(), "precious");
    }

    #[test]
    fn move_file_same_path_is_noop() {
        let t = Temp::new();
        let p = t.join("x.txt");
        std::fs::write(&p, b"keep").unwrap();
        move_file(&p, &p).unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "keep");
    }

    #[test]
    fn preflight_creates_writable_log() {
        let t = Temp::new();
        let log = t.join("sub/undo.json");
        preflight(&log).unwrap();
        assert!(log.exists());
        assert!(load(&log).is_empty());
    }

    #[test]
    fn save_leaves_no_temp_file_behind() {
        let t = Temp::new();
        let log = t.join("undo.json");
        push(&log, new_batch("Move")).unwrap();
        assert!(log.exists());
        assert!(
            !log.with_extension("json.tmp").exists(),
            "临时文件应被 rename 掉"
        );
    }

    #[test]
    fn batch_ids_are_unique() {
        let a = new_batch("Move").id;
        let b = new_batch("Move").id;
        assert_ne!(a, b);
    }

    #[test]
    fn keeps_only_recent_batches() {
        let t = Temp::new();
        let log = t.join("undo.json");
        for i in 0..(MAX_BATCHES + 5) {
            let mut b = new_batch("Move");
            b.id = format!("batch-{i}");
            push(&log, b).unwrap();
        }
        let batches = load(&log);
        assert_eq!(batches.len(), MAX_BATCHES);
        assert_eq!(batches.first().unwrap().id, "batch-5");
    }

    #[test]
    fn remove_batch_deletes_only_first_match() {
        let t = Temp::new();
        let log = t.join("undo.json");
        for _ in 0..2 {
            let mut b = new_batch("Move");
            b.id = "dup".to_string();
            push(&log, b).unwrap();
        }
        remove_batch(&log, "dup");
        assert_eq!(load(&log).len(), 1);
    }

    #[test]
    fn no_log_returns_safe_result() {
        let t = Temp::new();
        let res = undo(&t.join("missing.json"));
        assert!(!res.undone);
        assert_eq!(res.restored, 0);
    }

    #[test]
    fn ensure_parent_creates_dirs() {
        let t = Temp::new();
        let deep = t.join("x/y/z/file.txt");
        ensure_parent(&deep).unwrap();
        assert!(deep.parent().unwrap().is_dir());
    }

    #[cfg(windows)]
    #[test]
    fn same_path_is_case_insensitive_on_windows() {
        let t = Temp::new();
        let p = t.join("x.txt");
        std::fs::write(&p, b"1").unwrap();
        let upper = PathBuf::from(p.to_string_lossy().to_uppercase());
        assert!(same_path(&p, &upper));
    }
}
