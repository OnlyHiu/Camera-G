//! 缩略图磁盘缓存：键 = 内容指纹 + 宽度。
//!
//! 移动 / 改名后指纹不变 → 缓存继续命中，整理台搬完文件不用重算。

use std::path::{Path, PathBuf};

pub struct ThumbCache {
    root: PathBuf,
}

impl ThumbCache {
    pub fn new(root: PathBuf) -> Self {
        std::fs::create_dir_all(&root).ok();
        Self { root }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn file(&self, fingerprint: &str, width: u32) -> PathBuf {
        let safe: String = fingerprint
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .take(16)
            .collect();
        let safe = if safe.is_empty() { "unknown".to_string() } else { safe };
        let prefix: String = safe.chars().take(2).collect();
        self.root.join(prefix).join(format!("{safe}_{width}.jpg"))
    }

    pub fn get(&self, fingerprint: &str, width: u32) -> Option<Vec<u8>> {
        std::fs::read(self.file(fingerprint, width)).ok()
    }

    pub fn put(&self, fingerprint: &str, width: u32, data: &[u8]) -> Result<(), String> {
        let path = self.file(fingerprint, width);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, data).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, &path).map_err(|e| e.to_string())
    }

    /// 清空全部缩略图，返回删除数量
    pub fn clear(&self) -> Result<u64, String> {
        let mut removed = 0u64;
        if let Ok(entries) = std::fs::read_dir(&self.root) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    removed += count_files(&path);
                    let _ = std::fs::remove_dir_all(&path);
                } else {
                    removed += 1;
                    let _ = std::fs::remove_file(&path);
                }
            }
        }
        Ok(removed)
    }

    /// (文件数, 字节数)
    pub fn stats(&self) -> (u64, u64) {
        let mut count = 0u64;
        let mut bytes = 0u64;
        if let Ok(entries) = std::fs::read_dir(&self.root) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    count += count_files(&path);
                    bytes += dir_size(&path);
                }
            }
        }
        (count, bytes)
    }

    /// LRU 清理：超过上限时按访问时间从旧到新删除
    pub fn evict(&self, max_bytes: u64) -> u64 {
        let mut files: Vec<(PathBuf, u64, std::time::SystemTime)> = Vec::new();
        collect(&self.root, &mut files);
        let total: u64 = files.iter().map(|(_, s, _)| *s).sum();
        if total <= max_bytes {
            return 0;
        }

        files.sort_by_key(|(_, _, t)| *t);
        let mut freed = 0u64;
        let mut removed = 0u64;
        for (path, size, _) in files {
            if total - freed <= max_bytes {
                break;
            }
            if std::fs::remove_file(&path).is_ok() {
                freed += size;
                removed += 1;
            }
        }
        removed
    }
}

fn count_files(dir: &Path) -> u64 {
    let mut n = 0;
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                n += count_files(&path);
            } else {
                n += 1;
            }
        }
    }
    n
}

fn dir_size(dir: &Path) -> u64 {
    let mut total = 0;
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                total += dir_size(&path);
            } else if let Ok(meta) = entry.metadata() {
                total += meta.len();
            }
        }
    }
    total
}

fn collect(dir: &Path, out: &mut Vec<(PathBuf, u64, std::time::SystemTime)>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect(&path, out);
        } else if let Ok(meta) = entry.metadata() {
            let atime = meta.modified().unwrap_or(std::time::UNIX_EPOCH);
            out.push((path, meta.len(), atime));
        }
    }
}
