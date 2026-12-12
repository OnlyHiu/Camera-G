//! 内容指纹：size + 头 64 KiB + 尾 64 KiB 的 SHA-256 前 16 位。
//!
//! 用作缩略图缓存键：文件移动 / 改名后指纹不变，缓存继续命中。

use sha2::{Digest, Sha256};
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

const CHUNK: u64 = 32 * 1024;

pub fn of(path: &Path, size: u64) -> Option<String> {
    let mut file = std::fs::File::open(path).ok()?;
    let mut hasher = Sha256::new();
    hasher.update(size.to_be_bytes());

    let mut buf = vec![0u8; CHUNK as usize];
    let n = file.read(&mut buf).ok()?;
    hasher.update(&buf[..n]);

    if size > CHUNK * 2 {
        file.seek(SeekFrom::End(-(CHUNK as i64))).ok()?;
        let n = file.read(&mut buf).ok()?;
        hasher.update(&buf[..n]);
    }

    let digest = hasher.finalize();
    let mut out = String::with_capacity(16);
    for b in digest.iter().take(8) {
        out.push_str(&format!("{b:02x}"));
    }
    Some(out)
}
