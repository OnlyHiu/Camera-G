use crate::policy::{self, SortPreview};
use crate::undo::{self, UndoBatch, UndoEntry};
use serde::Serialize;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Instant;
use tauri::{AppHandle, Emitter};

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SortResult {
    pub total: usize,
    pub processed: usize,
    pub moved: usize,
    pub copied: usize,
    pub linked: usize,
    pub skipped: usize,
    pub failed: usize,
    pub total_size: u64,
    pub elapsed_ms: u64,
    pub undo_id: String,
    pub dry_run: bool,
    pub messages: Vec<String>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ExecProgress {
    current: usize,
    total: usize,
    file_name: String,
    target: String,
}

/// 执行整理操作，mode: Move | Copy | Hardlink | DryRun
///
/// 安全约束：
/// - 执行前预写撤销日志确认可写，否则中止（避免"文件已动却无法撤销"）；
/// - 执行期二次校验目标（预览到执行之间磁盘可能已变化），绝不覆盖已有文件；
/// - 同批次内目标去重；源与目标相同一律跳过。
pub fn execute(
    app: Option<&AppHandle>,
    previews: &[SortPreview],
    mode: &str,
    undo_log: &Path,
    base_dir: &Path,
) -> Result<SortResult, String> {
    let started = Instant::now();
    let dry_run = mode == "DryRun";
    let mut result = SortResult {
        total: previews.len(),
        dry_run,
        ..Default::default()
    };

    // 任何破坏性操作之前：确认撤销日志可写
    if !dry_run {
        undo::preflight(undo_log)
            .map_err(|e| format!("撤销日志不可写，已中止整理（未修改任何文件）: {e}"))?;
    }

    let mut batch = UndoBatch {
        count: 0,
        ..undo::new_batch(mode)
    };
    let mut result_messages: Vec<String> = Vec::new();
    let mut claimed: HashSet<String> = HashSet::new();
    let mut done = 0usize;

    let effective_total = previews
        .iter()
        .filter(|p| matches!(p.action.as_str(), "Move" | "Copy" | "Hardlink"))
        .count();

    for item in previews.iter() {
        let action = item.action.as_str();
        if !matches!(action, "Move" | "Copy" | "Hardlink") {
            result.skipped += 1;
            continue;
        }
        if dry_run {
            result.skipped += 1;
            continue;
        }

        let from = PathBuf::from(&item.source);
        let mut to = PathBuf::from(&item.target);
        let effective = match mode {
            "Copy" => "copy",
            "Hardlink" => "hardlink",
            _ => "move",
        };

        // 源 == 目标：无需操作，避免自己覆盖自己
        if undo::same_path(&from, &to) {
            result.skipped += 1;
            continue;
        }
        if !from.exists() {
            result.failed += 1;
            if result_messages.len() < 50 {
                result_messages.push(format!("{}: 源文件已不存在", item.source_name));
            }
            done += 1;
            continue;
        }

        // 执行期二次校验：目标已被占用（预览之后磁盘可能变化）→ 自动改名，绝不覆盖
        to = claim_target(&to, &mut claimed);

        done += 1;
        let _ = app.map(|a| {
            a.emit(
                "execute-progress",
                ExecProgress {
                    current: done,
                    total: effective_total,
                    file_name: item.source_name.clone(),
                    target: to.to_string_lossy().to_string(),
                },
            )
        });

        let outcome = undo::ensure_parent(&to).and_then(|_| match effective {
            "copy" => undo::copy_file_exclusive(&from, &to),
            "hardlink" => match std::fs::hard_link(&from, &to) {
                Ok(()) => Ok(()),
                // 跨设备/不支持硬链接时回退为复制；目标已存在则失败，不覆盖
                Err(link_err) => undo::copy_file_exclusive(&from, &to).map_err(|copy_err| {
                    std::io::Error::other(format!(
                        "硬链接失败({link_err})，复制回退也失败: {copy_err}"
                    ))
                }),
            },
            _ => undo::move_file(&from, &to),
        });

        match outcome {
            Ok(()) => {
                result.processed += 1;
                result.total_size += item.size;
                match effective {
                    "copy" => result.copied += 1,
                    "hardlink" => result.linked += 1,
                    _ => result.moved += 1,
                }
                batch.entries.push(UndoEntry {
                    original: item.source.clone(),
                    target: to.to_string_lossy().to_string(),
                    timestamp: chrono::Local::now().to_rfc3339(),
                    action: effective.to_string(),
                    size: item.size,
                });
                batch.count += 1;
            }
            Err(e) => {
                // 移动途中"已生成目标但删源失败"：登记为 copy，保证副本可被撤销清理
                if to.exists() {
                    let left_source = from.exists();
                    batch.entries.push(UndoEntry {
                        original: item.source.clone(),
                        target: to.to_string_lossy().to_string(),
                        timestamp: chrono::Local::now().to_rfc3339(),
                        action: if left_source { "copy".to_string() } else { "move".to_string() },
                        size: item.size,
                    });
                    batch.count += 1;
                    result.processed += 1;
                    result.total_size += item.size;
                    if left_source {
                        result.copied += 1;
                    } else {
                        result.moved += 1;
                    }
                    if result_messages.len() < 50 {
                        result_messages.push(format!(
                            "{}: {}（已登记为可撤销副本）",
                            item.source_name, e
                        ));
                    }
                } else {
                    result.failed += 1;
                    if result_messages.len() < 50 {
                        result_messages.push(format!("{}: {}", item.source_name, e));
                    }
                }
            }
        }
    }

    if !batch.entries.is_empty() {
        match undo::push(undo_log, batch.clone()) {
            Ok(()) => result.undo_id = batch.id,
            Err(e) => {
                result_messages.push(format!(
                    "警告：撤销日志写入失败，本次操作将无法一键撤销: {e}"
                ));
            }
        }
    }

    // 清理移动后残留的空目录链（保守：最多向上 3 层，不触碰目标根目录及其祖先）
    if mode == "Move" {
        cleanup_empty_dirs(base_dir, &previews);
    }

    let _ = app.map(|a| {
        a.emit(
            "execute-progress",
            ExecProgress {
                current: effective_total,
                total: effective_total,
                file_name: String::new(),
                target: String::new(),
            },
        )
    });

    result.elapsed_ms = started.elapsed().as_millis() as u64;
    result.messages = result_messages;
    if result.messages.is_empty() {
        result
            .messages
            .push(format!("处理完成：{} 项", result.processed));
    }
    Ok(result)
}

/// 目标占位：若已有文件或本批次已占用，自动追加 `-n` 后缀，返回最终可用路径
fn claim_target(to: &Path, claimed: &mut HashSet<String>) -> PathBuf {
    let key = |p: &Path| p.to_string_lossy().to_lowercase();
    let mut cur = to.to_path_buf();
    let mut n = 0usize;
    while cur.exists() || claimed.contains(&key(&cur)) {
        n += 1;
        cur = cur.with_file_name(policy::append_suffix(to, n));
        if n > 9999 {
            break;
        }
    }
    claimed.insert(key(&cur));
    cur
}

/// 移动完成后自底向上删除空目录
///
/// `protected` 为目标根目录：它自身及其所有祖先都不会被删除，向上最多回溯 3 层，
/// 避免误删用户目录树中与本次整理无关的层级。
fn cleanup_empty_dirs(protected: &Path, previews: &[SortPreview]) {
    fn is_protected(dir: &Path, protected: &Path) -> bool {
        dir == protected || dir.starts_with(protected) || protected.starts_with(dir)
    }
    fn depth(p: &Path) -> usize {
        p.components().count()
    }

    let mut dirs: Vec<PathBuf> = previews
        .iter()
        .filter(|p| p.action == "Move")
        .filter_map(|p| Path::new(&p.source).parent().map(Path::to_path_buf))
        .collect();
    dirs.sort_by_key(|d| std::cmp::Reverse(depth(d)));
    dirs.dedup();

    for dir in dirs {
        if is_protected(&dir, protected) {
            continue;
        }
        let mut cur = dir;
        for _ in 0..3 {
            if cur.as_os_str().is_empty() || is_protected(&cur, protected) {
                break;
            }
            let empty = std::fs::read_dir(&cur)
                .map(|mut it| it.next().is_none())
                .unwrap_or(false);
            if !empty || std::fs::remove_dir(&cur).is_err() {
                break;
            }
            match cur.parent() {
                Some(p) if depth(p) > 1 => cur = p.to_path_buf(),
                _ => break,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metadata::PhotoEntry;
    use crate::policy::{preview, SortRule};
    use std::sync::atomic::{AtomicUsize, Ordering};

    static SEQ: AtomicUsize = AtomicUsize::new(0);

    struct Temp(PathBuf);
    impl Temp {
        fn new() -> Self {
            let p = std::env::temp_dir().join(format!(
                "photosorter-exec-{}-{}",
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

    fn rule(template: &str) -> Vec<SortRule> {
        vec![SortRule {
            name: "按年月归档".to_string(),
            enabled: true,
            priority: 1,
            match_mode: "any".to_string(),
            pattern: String::new(),
            target_root: String::new(),
            template: template.to_string(),
        }]
    }

    fn photo(dir: &Path, name: &str, shot: &str) -> PhotoEntry {
        let mut e = PhotoEntry::from_path(&dir.join(name), 7, 0);
        e.shot_time = Some(shot.to_string());
        e.date_source = "filename".to_string();
        e
    }

    #[test]
    fn move_then_undo_roundtrip() {
        let t = Temp::new();
        let src = t.join("in");
        let out = t.join("out");
        std::fs::create_dir_all(src.join("nested")).unwrap();
        std::fs::write(src.join("nested/IMG_20240309_101500.jpg"), b"jpegdata").unwrap();
        std::fs::write(src.join("Screenshot_2024-03-10.png"), b"pngdata").unwrap();

        let photos = vec![
            photo(&src, "nested/IMG_20240309_101500.jpg", "2024-03-09T10:15:00"),
            photo(&src, "Screenshot_2024-03-10.png", "2024-03-10T00:00:00"),
        ];
        let (previews, stats) = preview(&photos, &rule("{Y}/{YM}/{filename}"), &out, "Move");
        assert_eq!(stats.matched, 2);

        let undo_log = t.join("undo_log.json");
        let res = execute(None, &previews, "Move", &undo_log, &out).unwrap();
        assert_eq!(res.moved, 2, "messages: {:?}", res.messages);
        assert_eq!(res.failed, 0);
        assert!(out.join("2024/202403/IMG_20240309_101500.jpg").exists());
        assert!(out.join("2024/202403/Screenshot_2024-03-10.png").exists());
        assert!(!src.join("nested/IMG_20240309_101500.jpg").exists());
        assert!(!res.undo_id.is_empty());

        let back = undo::undo(&undo_log);
        assert_eq!(back.restored, 2, "messages: {:?}", back.messages);
        assert!(src.join("nested/IMG_20240309_101500.jpg").exists());
        assert!(src.join("Screenshot_2024-03-10.png").exists());
    }

    #[test]
    fn copy_keeps_source_and_undo_removes_copy() {
        let t = Temp::new();
        let src = t.join("in");
        let out = t.join("out");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("a.jpg"), b"1234").unwrap();

        let photos = vec![photo(&src, "a.jpg", "2024-03-09T10:15:00")];
        let (previews, _) = preview(&photos, &rule("{Y}/{filename}"), &out, "Copy");
        let undo_log = t.join("undo_log.json");
        let res = execute(None, &previews, "Copy", &undo_log, &out).unwrap();
        assert_eq!(res.copied, 1);
        assert!(src.join("a.jpg").exists());
        assert!(out.join("2024/a.jpg").exists());

        let back = undo::undo(&undo_log);
        assert_eq!(back.removed, 1);
        assert!(src.join("a.jpg").exists());
        assert!(!out.join("2024/a.jpg").exists());
    }

    #[test]
    fn dry_run_touches_nothing() {
        let t = Temp::new();
        let src = t.join("in");
        let out = t.join("out");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("a.jpg"), b"1234").unwrap();

        let photos = vec![photo(&src, "a.jpg", "2024-03-09T10:15:00")];
        let (previews, _) = preview(&photos, &rule("{Y}/{filename}"), &out, "Move");
        let undo_log = t.join("undo_log.json");
        let res = execute(None, &previews, "DryRun", &undo_log, &out).unwrap();
        assert!(res.dry_run);
        assert_eq!(res.processed, 0);
        assert!(src.join("a.jpg").exists());
        assert!(!out.join("2024/a.jpg").exists());
        assert!(!undo_log.exists(), "干跑不应写入撤销日志");
    }

    #[test]
    fn hardlink_shares_inode_and_undo_removes_link() {
        let t = Temp::new();
        let src = t.join("in");
        let out = t.join("out");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("a.jpg"), b"1234").unwrap();

        let photos = vec![photo(&src, "a.jpg", "2024-03-09T10:15:00")];
        let (previews, _) = preview(&photos, &rule("{Y}/{filename}"), &out, "Hardlink");
        let undo_log = t.join("undo_log.json");
        let res = execute(None, &previews, "Hardlink", &undo_log, &out).unwrap();
        assert_eq!(res.linked, 1, "messages: {:?}", res.messages);
        assert!(out.join("2024/a.jpg").exists());

        let back = undo::undo(&undo_log);
        assert_eq!(back.removed, 1);
        assert!(src.join("a.jpg").exists());
        assert!(!out.join("2024/a.jpg").exists());
    }

    #[test]
    fn conflicting_files_are_not_overwritten() {
        let t = Temp::new();
        let src = t.join("in");
        let out = t.join("out");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::create_dir_all(out.join("2024")).unwrap();
        std::fs::write(src.join("a.jpg"), b"new").unwrap();
        std::fs::write(out.join("2024/a.jpg"), b"existing").unwrap();

        let photos = vec![photo(&src, "a.jpg", "2024-03-09T10:15:00")];
        let (previews, _) = preview(&photos, &rule("{Y}/{filename}"), &out, "Move");
        assert_eq!(previews[0].target_rel, "2024/a-1.jpg");

        let undo_log = t.join("undo_log.json");
        let res = execute(None, &previews, "Move", &undo_log, &out).unwrap();
        assert_eq!(res.moved, 1);
        assert_eq!(
            std::fs::read_to_string(out.join("2024/a.jpg")).unwrap(),
            "existing"
        );
        assert_eq!(std::fs::read_to_string(out.join("2024/a-1.jpg")).unwrap(), "new");
    }

    #[test]
    fn skip_and_unmatched_are_not_touched() {
        let t = Temp::new();
        let out = t.join("out");
        let (previews, stats) = preview(&[], &[], &out, "Move");
        assert!(previews.is_empty());
        let res = execute(None, &previews, "Move", &t.join("undo.json"), &out).unwrap();
        assert_eq!(res.skipped, 0);
        assert_eq!(stats.total, 0);
    }

    #[test]
    fn empty_source_dirs_are_cleaned_up() {
        let t = Temp::new();
        let src = t.join("in/a/b");
        let out = t.join("out");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("a.jpg"), b"x").unwrap();

        let photos = vec![photo(&src, "a.jpg", "2024-03-09T10:15:00")];
        let (previews, _) = preview(&photos, &rule("{Y}/{filename}"), &out, "Move");
        let log = t.join("undo.json");
        execute(None, &previews, "Move", &log, &out).unwrap();
        assert!(!src.exists(), "移动后应清理空目录链");
        assert!(out.join("2024/a.jpg").exists(), "目标文件必须存在");
    }

    /// 预览之后、执行之前目标被别的程序占用 → 绝不能覆盖
    #[test]
    fn target_appearing_after_preview_is_never_overwritten() {
        let t = Temp::new();
        let src = t.join("in");
        let out = t.join("out");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("a.jpg"), b"photo-bytes").unwrap();

        let photos = vec![photo(&src, "a.jpg", "2024-03-09T10:15:00")];
        let (previews, _) = preview(&photos, &rule("{Y}/{filename}"), &out, "Move");
        assert_eq!(previews[0].target_rel, "2024/a.jpg");

        // 预览后磁盘发生变化：目标位置出现了一个外来文件
        std::fs::create_dir_all(out.join("2024")).unwrap();
        std::fs::write(out.join("2024/a.jpg"), b"someone-elses-file").unwrap();

        let log = t.join("undo.json");
        let res = execute(None, &previews, "Move", &log, &out).unwrap();
        assert_eq!(res.failed, 0, "messages: {:?}", res.messages);
        assert_eq!(
            std::fs::read_to_string(out.join("2024/a.jpg")).unwrap(),
            "someone-elses-file",
            "外来文件必须原样保留"
        );
        assert_eq!(
            std::fs::read_to_string(out.join("2024/a-1.jpg")).unwrap(),
            "photo-bytes",
            "照片应改名为 a-1.jpg"
        );
    }

    /// 同批次内两条计划指向同一目标 → 后者自动改名（执行期去重，绕开预览去重）
    #[test]
    fn duplicate_targets_in_batch_get_unique_names() {
        let t = Temp::new();
        let src = t.join("in");
        let out = t.join("out");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("a.jpg"), b"AAA").unwrap();
        std::fs::write(src.join("b.jpg"), b"BBB").unwrap();

        let mk = |name: &str, target: &str| SortPreview {
            photo_id: name.to_string(),
            source: src.join(name).to_string_lossy().to_string(),
            source_name: name.to_string(),
            source_dir: src.to_string_lossy().to_string(),
            target: target.to_string(),
            target_rel: "2024/a.jpg".to_string(),
            rule_name: "r".to_string(),
            date_source: "exif".to_string(),
            shot_time: None,
            size: 3,
            action: "Move".to_string(),
            reason: String::new(),
        };
        let target = out.join("2024/a.jpg").to_string_lossy().to_string();
        let previews = vec![mk("a.jpg", &target), mk("b.jpg", &target)];

        let log = t.join("undo.json");
        let res = execute(None, &previews, "Move", &log, &out).unwrap();
        assert_eq!(res.moved, 2, "messages: {:?}", res.messages);
        assert_eq!(std::fs::read_to_string(out.join("2024/a.jpg")).unwrap(), "AAA");
        assert_eq!(
            std::fs::read_to_string(out.join("2024/a-1.jpg")).unwrap(),
            "BBB",
            "第二份应自动改名，不覆盖第一份"
        );
    }

    /// 源 == 目标 → 跳过，不自我覆盖
    #[test]
    fn source_equal_to_target_is_skipped() {
        let t = Temp::new();
        let p = t.join("out/2024/a.jpg");
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, b"original").unwrap();

        let item = SortPreview {
            photo_id: "x".into(),
            source: p.to_string_lossy().to_string(),
            source_name: "a.jpg".into(),
            source_dir: String::new(),
            target: p.to_string_lossy().to_string(),
            target_rel: "2024/a.jpg".into(),
            rule_name: "r".into(),
            date_source: "exif".into(),
            shot_time: None,
            size: 8,
            action: "Move".into(),
            reason: String::new(),
        };
        let log = t.join("undo.json");
        let res = execute(None, &[item], "Move", &log, &t.join("out")).unwrap();
        assert_eq!(res.skipped, 1);
        assert_eq!(res.moved, 0);
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "original");
        assert!(!log.exists() || load_is_empty(&log));
    }

    /// 源文件在预览后被删除 → 报失败但不产生副作用
    #[test]
    fn vanished_source_is_reported_not_panicking() {
        let t = Temp::new();
        let src = t.join("in");
        let out = t.join("out");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("a.jpg"), b"x").unwrap();

        let photos = vec![photo(&src, "a.jpg", "2024-03-09T10:15:00")];
        let (previews, _) = preview(&photos, &rule("{Y}/{filename}"), &out, "Move");
        std::fs::remove_file(src.join("a.jpg")).unwrap();

        let log = t.join("undo.json");
        let res = execute(None, &previews, "Move", &log, &out).unwrap();
        assert_eq!(res.failed, 1);
        assert_eq!(res.moved, 0);
        assert!(res.messages.iter().any(|m| m.contains("源文件已不存在")));
    }

    /// 撤销日志不可写 → 中止整理，绝不先动文件
    #[test]
    fn unwritable_undo_log_aborts_before_touching_files() {
        let t = Temp::new();
        let src = t.join("in");
        let out = t.join("out");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("a.jpg"), b"x").unwrap();

        let photos = vec![photo(&src, "a.jpg", "2024-03-09T10:15:00")];
        let (previews, _) = preview(&photos, &rule("{Y}/{filename}"), &out, "Move");

        // 把 undo_log 的父目录做成一个普通文件，使 create_dir_all 失败
        let blocker = t.join("blocker");
        std::fs::write(&blocker, b"not a dir").unwrap();
        let log = blocker.join("undo.json");

        let err = execute(None, &previews, "Move", &log, &out).unwrap_err();
        assert!(err.contains("撤销日志不可写"), "unexpected: {err}");
        assert!(src.join("a.jpg").exists(), "中止时不得改动任何文件");
        assert!(!out.join("2024/a.jpg").exists());
    }

    /// 执行后撤销：Move 往返后文件内容与位置都正确
    #[test]
    fn execute_then_undo_roundtrip_with_content_check() {
        let t = Temp::new();
        let src = t.join("in");
        let out = t.join("out");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("a.jpg"), b"CONTENT-123").unwrap();

        let photos = vec![photo(&src, "a.jpg", "2024-03-09T10:15:00")];
        let (previews, _) = preview(&photos, &rule("{Y}/{filename}"), &out, "Move");
        let log = t.join("undo.json");
        execute(None, &previews, "Move", &log, &out).unwrap();
        assert!(out.join("2024/a.jpg").exists());

        let back = undo::undo(&log);
        assert_eq!(back.restored, 1, "messages: {:?}", back.messages);
        assert_eq!(std::fs::read_to_string(src.join("a.jpg")).unwrap(), "CONTENT-123");
        assert!(!out.join("2024/a.jpg").exists());
    }

    fn load_is_empty(p: &Path) -> bool {
        undo::load(p).is_empty()
    }

    /// 前端契约：命令返回值必须能干净序列化成 JSON，且字段名是 camelCase
    #[test]
    fn results_serialize_to_json_for_frontend() {
        let t = Temp::new();
        let src = t.join("in");
        let out = t.join("out");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("a.jpg"), b"x").unwrap();

        let photos = vec![photo(&src, "a.jpg", "2024-03-09T10:15:00")];
        let (previews, stats) = preview(&photos, &rule("{Y}/{filename}"), &out, "Move");
        let log = t.join("undo.json");
        let res = execute(None, &previews, "Move", &log, &out).unwrap();

        let p = serde_json::to_value(&previews[0]).expect("SortPreview 应可序列化");
        for key in ["photoId", "sourceName", "targetRel", "ruleName", "dateSource", "shotTime"] {
            assert!(p.get(key).is_some(), "缺少字段 {key}: {p}");
        }

        let s = serde_json::to_value(&stats).expect("PreviewStats 应可序列化");
        for key in ["totalSize", "byRule", "matched", "skipped"] {
            assert!(s.get(key).is_some(), "缺少字段 {key}: {s}");
        }

        let r = serde_json::to_value(&res).expect("SortResult 应可序列化");
        for key in ["elapsedMs", "undoId", "totalSize", "processed", "failed", "messages"] {
            assert!(r.get(key).is_some(), "缺少字段 {key}: {r}");
        }

        let batches = undo::load(&log);
        let b = serde_json::to_value(&batches[0]).expect("UndoBatch 应可序列化");
        for key in ["id", "time", "mode", "count", "entries"] {
            assert!(b.get(key).is_some(), "缺少字段 {key}: {b}");
        }

        let back = undo::undo(&log);
        let u = serde_json::to_value(&back).expect("UndoResult 应可序列化");
        for key in ["undone", "batchId", "restored", "removed", "dropped", "failed", "messages"] {
            assert!(u.get(key).is_some(), "缺少字段 {key}: {u}");
        }
    }
}
