pub mod template;

use crate::metadata::{same_path, PhotoEntry};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SortRule {
    pub name: String,
    pub enabled: bool,
    /// 数值越小优先级越高，命中第一条即停止
    pub priority: i32,
    /// extension | filenameContains | filenamePrefix | cameraContains | any
    pub match_mode: String,
    /// 匹配内容，extension 模式为逗号分隔的扩展名列表
    pub pattern: String,
    /// 目标根目录（相对输出根目录，可为空）
    pub target_root: String,
    /// 目录/文件名模板
    pub template: String,
}

impl Default for SortRule {
    fn default() -> Self {
        Self {
            name: "未命名规则".to_string(),
            enabled: true,
            priority: 10,
            match_mode: "any".to_string(),
            pattern: String::new(),
            target_root: String::new(),
            template: "{Y}/{YM}/{filename}".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SortPreview {
    pub photo_id: String,
    pub source: String,
    pub source_name: String,
    pub source_dir: String,
    pub target: String,
    pub target_rel: String,
    pub rule_name: String,
    pub date_source: String,
    pub shot_time: Option<String>,
    pub size: u64,
    /// Move | Copy | Hardlink | Skip | Unmatched
    pub action: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct PreviewStats {
    pub total: usize,
    pub matched: usize,
    pub skipped: usize,
    pub unmatched: usize,
    pub total_size: u64,
    pub by_rule: HashMap<String, usize>,
}

/// 内置默认策略：截图单独归类，其余按年月归档
pub fn default_rules() -> Vec<SortRule> {
    vec![
        SortRule {
            name: "截图归档".to_string(),
            enabled: true,
            priority: 1,
            match_mode: "filenameContains".to_string(),
            pattern: "screenshot,截图,screen shot".to_string(),
            target_root: String::new(),
            template: "{Y}/{YM}/截图/{Y}{M}{D}-{filename}".to_string(),
        },
        SortRule {
            name: "按年月归档".to_string(),
            enabled: true,
            priority: 2,
            match_mode: "any".to_string(),
            pattern: String::new(),
            target_root: String::new(),
            template: "{Y}/{YM}/{filename}".to_string(),
        },
    ]
}

/// 规则匹配（按 priority 升序，第一条命中即返回）
pub fn match_rule<'a>(photo: &PhotoEntry, rules: &'a [SortRule]) -> Option<&'a SortRule> {
    let mut sorted: Vec<&SortRule> = rules.iter().filter(|r| r.enabled).collect();
    sorted.sort_by_key(|r| r.priority);
    for rule in sorted {
        if matches(rule, photo) {
            return Some(rule);
        }
    }
    None
}

fn matches(rule: &SortRule, photo: &PhotoEntry) -> bool {
    let name = photo.file_name.to_lowercase();
    let pattern = rule.pattern.trim().to_lowercase();
    match rule.match_mode.as_str() {
        "extension" => pattern
            .split(',')
            .map(|s| s.trim().trim_start_matches('.'))
            .filter(|s| !s.is_empty())
            .any(|s| s == photo.ext.to_lowercase()),
        "filenameContains" => pattern
            .split(',')
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .any(|s| name.contains(s)),
        "filenamePrefix" => pattern
            .split(',')
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .any(|s| name.starts_with(s)),
        "cameraContains" => match &photo.camera {
            Some(c) => pattern
                .split(',')
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .any(|s| c.to_lowercase().contains(s)),
            None => false,
        },
        // 显式 any 或未知模式都视为通配
        _ => true,
    }
}

/// 干跑：计算每个文件的目标路径并预判冲突
pub fn preview(
    photos: &[PhotoEntry],
    rules: &[SortRule],
    base_dir: &Path,
    mode: &str,
) -> (Vec<SortPreview>, PreviewStats) {
    let mut out = Vec::with_capacity(photos.len());
    let mut stats = PreviewStats::default();
    let mut used: HashMap<PathBuf, usize> = HashMap::new();
    let mut counters: HashMap<String, usize> = HashMap::new();

    for photo in photos {
        stats.total += 1;
        let source = PathBuf::from(&photo.path);
        let source_dir = source
            .parent()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default();

        let Some(rule) = match_rule(photo, rules) else {
            stats.unmatched += 1;
            out.push(SortPreview {
                photo_id: photo.id.clone(),
                source: photo.path.clone(),
                source_name: photo.file_name.clone(),
                source_dir,
                target: String::new(),
                target_rel: String::new(),
                rule_name: String::new(),
                date_source: photo.date_source.clone(),
                shot_time: photo.shot_time.clone(),
                size: photo.size,
                action: "Unmatched".to_string(),
                reason: "未命中任何启用规则".to_string(),
            });
            continue;
        };

        let counter = counters.entry(rule.name.clone()).or_insert(0);
        *counter += 1;
        let rel = template::render(
            &rule.template,
            &template::Ctx {
                photo,
                rule_name: &rule.name,
                index: *counter,
            },
        );

        // 模板渲染后为空（例如只有日期变量但没有拍摄时间）：不产生任何目标，直接跳过。
        // 必须在冲突处理之前短路，否则 target 会退化成 base 目录本身并被加后缀。
        if rel.is_empty() && rule.target_root.trim().is_empty() {
            stats.skipped += 1;
            out.push(SortPreview {
                photo_id: photo.id.clone(),
                source: photo.path.clone(),
                source_name: photo.file_name.clone(),
                source_dir,
                target: String::new(),
                target_rel: String::new(),
                rule_name: rule.name.clone(),
                date_source: photo.date_source.clone(),
                shot_time: photo.shot_time.clone(),
                size: photo.size,
                action: "Skip".to_string(),
                reason: "模板为空".to_string(),
            });
            continue;
        }

        let root_rel = template::render(
            &rule.target_root,
            &template::Ctx {
                photo,
                rule_name: &rule.name,
                index: *counter,
            },
        );
        let mut target_rel = if root_rel.is_empty() {
            rel.clone()
        } else {
            format!("{root_rel}/{rel}")
        };
        let mut target = join_rel(base_dir, &target_rel);

        // 已经在最终位置上：无需任何操作。必须在冲突改名之前判断，
        // 否则"已就位"会被当成目标已存在而误改名为 -1。
        if same_path(&source, &target) {
            stats.skipped += 1;
            out.push(SortPreview {
                photo_id: photo.id.clone(),
                source: photo.path.clone(),
                source_name: photo.file_name.clone(),
                source_dir,
                target: target.to_string_lossy().to_string(),
                target_rel,
                rule_name: rule.name.clone(),
                date_source: photo.date_source.clone(),
                shot_time: photo.shot_time.clone(),
                size: photo.size,
                action: "Skip".to_string(),
                reason: "已在目标位置".to_string(),
            });
            continue;
        }

        // 冲突处理：磁盘已存在或本批次内重名 → 追加 -1 / -2，绝不覆盖
        let original = target.clone();
        let mut n = 0usize;
        while target.exists() || used.contains_key(&target) {
            n += 1;
            let with_suffix = append_suffix(&original, n);
            target_rel = match target_rel.rfind('/') {
                Some(pos) => format!("{}/{with_suffix}", &target_rel[..pos]),
                None => with_suffix.clone(),
            };
            target = join_rel(base_dir, &target_rel);
            if n > 9999 {
                break;
            }
        }
        // 只有真正会写入的目标才占位，避免跳过项把后续同名文件挤成 -1
        used.insert(target.clone(), 1);

        stats.matched += 1;
        stats.total_size += photo.size;
        *stats.by_rule.entry(rule.name.clone()).or_insert(0) += 1;

        out.push(SortPreview {
            photo_id: photo.id.clone(),
            source: photo.path.clone(),
            source_name: photo.file_name.clone(),
            source_dir,
            target: target.to_string_lossy().to_string(),
            target_rel,
            rule_name: rule.name.clone(),
            date_source: photo.date_source.clone(),
            shot_time: photo.shot_time.clone(),
            size: photo.size,
            action: mode.to_string(),
            reason: String::new(),
        });
    }

    (out, stats)
}

/// 为文件名追加 `-n` 后缀（保留扩展名），返回新的文件名
pub fn append_suffix(path: &Path, n: usize) -> String {
    let name = path
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let (stem, ext) = match name.rfind('.') {
        Some(pos) if pos > 0 => (name[..pos].to_string(), name[pos..].to_string()),
        _ => (name.clone(), String::new()),
    };
    format!("{stem}-{n}{ext}")
}

/// 跨平台相对路径拼接（模板内统一使用 `/`）
pub fn join_rel(base: &Path, rel: &str) -> PathBuf {
    let mut p = base.to_path_buf();
    for seg in rel.split('/') {
        if seg.is_empty() || seg == "." || seg == ".." {
            continue;
        }
        p.push(seg);
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metadata::PhotoEntry;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static SEQ: AtomicUsize = AtomicUsize::new(0);

    struct Temp(PathBuf);
    impl Temp {
        fn new() -> Self {
            let p = std::env::temp_dir().join(format!(
                "photosorter-policy-{}-{}",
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

    fn photo(dir: &str, name: &str, shot: Option<&str>) -> PhotoEntry {
        let mut e = PhotoEntry::from_path(&Path::new(dir).join(name), 100, 0);
        e.shot_time = shot.map(|s| s.to_string());
        e
    }

    fn rule(priority: i32, mode: &str, pattern: &str, template: &str) -> SortRule {
        SortRule {
            name: format!("r{priority}"),
            enabled: true,
            priority,
            match_mode: mode.to_string(),
            pattern: pattern.to_string(),
            target_root: String::new(),
            template: template.to_string(),
        }
    }

    #[test]
    fn priority_order_wins() {
        let p = photo("/s", "Screenshot_2024-01-02.png", Some("2024-01-02T00:00:00"));
        let rules = vec![
            rule(5, "any", "", "{Y}/all/{filename}"),
            rule(1, "filenameContains", "screenshot", "{Y}/shot/{filename}"),
        ];
        assert_eq!(match_rule(&p, &rules).unwrap().name, "r1");
    }

    #[test]
    fn disabled_rule_skipped() {
        let p = photo("/s", "a.png", Some("2024-01-02T00:00:00"));
        let mut r = rule(1, "any", "", "{Y}/a/{filename}");
        r.enabled = false;
        assert!(match_rule(&p, &[r]).is_none());
    }

    #[test]
    fn extension_match_is_case_insensitive() {
        let p = photo("/s", "a.PNG", None);
        assert!(match_rule(&p, &[rule(1, "extension", "png,jpg", "{filename}")]).is_some());
        assert!(match_rule(&p, &[rule(1, "extension", "gif", "{filename}")]).is_none());
    }

    #[test]
    fn duplicate_targets_get_suffix() {
        let photos = vec![
            photo("/s/a", "x.jpg", Some("2024-01-02T00:00:00")),
            photo("/s/b", "x.jpg", Some("2024-01-02T00:00:00")),
            photo("/s/c", "x.jpg", Some("2024-01-02T00:00:00")),
        ];
        let rules = vec![rule(1, "any", "", "{Y}/{YM}/{filename}")];
        let (previews, stats) = preview(&photos, &rules, Path::new("/out"), "Move");
        assert_eq!(previews[0].target_rel, "2024/202401/x.jpg");
        assert_eq!(previews[1].target_rel, "2024/202401/x-1.jpg");
        assert_eq!(previews[2].target_rel, "2024/202401/x-2.jpg");
        assert_eq!(stats.matched, 3);
    }

    #[test]
    fn already_in_place_is_skipped_without_suffixing() {
        // 目标路径与源完全相同 → 跳过，且不得被误改名为 x-1.jpg
        let photos = vec![photo("/out/2024/202401", "x.jpg", Some("2024-01-02T00:00:00"))];
        let rules = vec![rule(1, "any", "", "{Y}/{YM}/{filename}")];
        let (previews, stats) = preview(&photos, &rules, Path::new("/out"), "Move");
        assert_eq!(previews[0].action, "Skip");
        assert_eq!(previews[0].reason, "已在目标位置");
        assert_eq!(previews[0].target_rel, "2024/202401/x.jpg", "不得加 -1 后缀");
        assert_eq!(stats.skipped, 1);
        assert_eq!(stats.matched, 0);
    }

    #[test]
    fn same_dir_but_renamed_target_is_processed() {
        // 源与目标同目录但文件名不同（模板会改名）→ 应当执行，而不是跳过
        let photos = vec![photo("/out/2024/202401", "IMG_0001.jpg", Some("2024-01-02T00:00:00"))];
        let rules = vec![rule(1, "any", "", "{Y}/{YM}/{YMD}-{filename}")];
        let (previews, stats) = preview(&photos, &rules, Path::new("/out"), "Move");
        assert_eq!(previews[0].action, "Move");
        assert_eq!(previews[0].target_rel, "2024/202401/20240102-IMG_0001.jpg");
        assert_eq!(stats.matched, 1);
    }

    #[test]
    fn self_copy_is_skipped_in_every_mode() {
        // 复制/硬链接到自身同样是无意义操作
        for mode in ["Copy", "Hardlink"] {
            let photos = vec![photo("/out/2024", "x.jpg", Some("2024-01-02T00:00:00"))];
            let rules = vec![rule(1, "any", "", "{Y}/{filename}")];
            let (previews, _) = preview(&photos, &rules, Path::new("/out"), mode);
            assert_eq!(previews[0].action, "Skip", "mode={mode}");
        }
    }

    #[test]
    fn copy_mode_still_processes_files_that_need_copying() {
        let photos = vec![photo("/in/2024", "x.jpg", Some("2024-01-02T00:00:00"))];
        let rules = vec![rule(1, "any", "", "{Y}/{filename}")];
        let (previews, _) = preview(&photos, &rules, Path::new("/out"), "Copy");
        assert_eq!(previews[0].action, "Copy");
        assert_eq!(previews[0].target_rel, "2024/x.jpg");
    }

    #[test]
    fn unmatched_is_reported() {
        let photos = vec![photo("/s", "x.jpg", None)];
        let (previews, stats) = preview(&photos, &[], Path::new("/out"), "Move");
        assert_eq!(previews[0].action, "Unmatched");
        assert_eq!(stats.unmatched, 1);
    }

    #[test]
    fn target_root_is_prefixed() {
        let photos = vec![photo("/s", "x.jpg", Some("2024-01-02T00:00:00"))];
        let mut r = rule(1, "any", "", "{Y}/{filename}");
        r.target_root = "整理结果".to_string();
        let (previews, _) = preview(&photos, &[r], Path::new("/out"), "Move");
        assert_eq!(previews[0].target_rel, "整理结果/2024/x.jpg");
    }

    #[test]
    fn suffix_keeps_extension() {
        assert_eq!(append_suffix(Path::new("/a/b/c.jpg"), 2), "c-2.jpg");
        assert_eq!(append_suffix(Path::new("/a/b/noext"), 1), "noext-1");
        assert_eq!(append_suffix(Path::new("/a/b/.hidden"), 1), ".hidden-1");
    }

    fn photo_path(p: &Path, shot: Option<&str>) -> PhotoEntry {
        let mut e = PhotoEntry::from_path(p, 100, 0);
        e.shot_time = shot.map(|s| s.to_string());
        e
    }

    /// 跳过项不得“幽灵占位”：已就位的文件不写入 used，
    /// 后续真正叫 x-1.jpg 的文件不应被挤成 x-1-1.jpg
    #[test]
    fn skipped_entry_does_not_phantom_reserve_targets() {
        let t = Temp::new();
        let out = t.join("out");
        // A 已经在最终位置上 → Skip（会真实存在于磁盘）
        t.write("out/2024/202401/x.jpg", b"A");
        // B 真正叫 x-1.jpg，模板会落到 2024/202401/x-1.jpg，且磁盘上并无冲突
        t.write("in/x-1.jpg", b"B");

        let photos = vec![
            photo_path(&out.join("2024/202401/x.jpg"), Some("2024-01-02T00:00:00")),
            photo_path(&t.join("in/x-1.jpg"), Some("2024-01-02T00:00:00")),
        ];
        let rules = vec![rule(1, "any", "", "{Y}/{YM}/{filename}")];
        let (previews, _) = preview(&photos, &rules, &out, "Move");

        assert_eq!(previews[0].action, "Skip");
        assert_eq!(previews[0].target_rel, "2024/202401/x.jpg");
        assert_eq!(
            previews[1].target_rel, "2024/202401/x-1.jpg",
            "Skip 项不应把 x-1.jpg 占走"
        );
    }

    /// 磁盘上已有的同名文件仍然必须触发改名（不覆盖）
    #[test]
    fn on_disk_file_still_blocks_same_name() {
        let t = Temp::new();
        let out = t.join("out");
        t.write("out/2024/202401/x.jpg", b"EXISTING");
        t.write("in/x.jpg", b"NEW");

        let photos = vec![
            photo_path(&out.join("2024/202401/x.jpg"), Some("2024-01-02T00:00:00")),
            photo_path(&t.join("in/x.jpg"), Some("2024-01-02T00:00:00")),
        ];
        let rules = vec![rule(1, "any", "", "{Y}/{YM}/{filename}")];
        let (previews, _) = preview(&photos, &rules, &out, "Move");

        assert_eq!(previews[0].action, "Skip", "第一份已就位");
        assert_eq!(
            previews[1].target_rel, "2024/202401/x-1.jpg",
            "第二份必须改名，不得覆盖已存在的 x.jpg"
        );
    }

    #[cfg(windows)]
    #[test]
    fn already_in_place_with_different_case_is_skipped() {
        let t = Temp::new();
        let out = t.join("out");
        t.write("out/2024/202401/x.jpg", b"A");
        let photos = vec![photo_path(&out.join("2024/202401/x.jpg"), Some("2024-01-02T00:00:00"))];
        let rules = vec![rule(1, "any", "", "{Y}/{YM}/{filename}")];
        // 目标根目录大小写与源路径不同：Windows 上仍是同一位置
        let weird = PathBuf::from(out.to_string_lossy().to_uppercase());
        let (previews, _) = preview(&photos, &rules, &weird, "Move");
        assert_eq!(
            previews[0].action, "Skip",
            "大小写不同的同一路径不应被误判为需要改名搬动"
        );
        assert_eq!(previews[0].target_rel, "2024/202401/x.jpg");
    }

    /// 空模板不得让 target 退化成 base 目录并被加后缀
    #[test]
    fn empty_template_short_circuits_before_conflict_handling() {
        let t = Temp::new();
        let out = t.join("out");
        t.write("in/x.jpg", b"NEW");
        // 模板只有日期变量且文件没有拍摄时间 → 渲染结果为空
        let photos = vec![photo_path(&t.join("in/x.jpg"), None)];
        let rules = vec![rule(1, "any", "", "{Y}/{YM}")];
        let (previews, stats) = preview(&photos, &rules, &out, "Move");
        assert_eq!(previews[0].action, "Skip");
        assert_eq!(previews[0].target_rel, "", "不得产生任何目标路径");
        assert_eq!(previews[0].target, "");
        assert_eq!(stats.skipped, 1);
    }
}
