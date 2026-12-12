//! T4：用外部 ffmpeg 抽视频首帧（可选，不打包）。

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub fn poster(path: &Path, width: u32) -> Option<Vec<u8>> {
    let ffmpeg = which_ffmpeg()?;
    // 先尝试 0.3s 处（避开黑场），失败再试第一帧
    for seek in ["0.3", "0"] {
        if let Some(bytes) = run(&ffmpeg, path, width, seek) {
            return Some(bytes);
        }
    }
    None
}

fn run(ffmpeg: &Path, path: &Path, width: u32, seek: &str) -> Option<Vec<u8>> {
    let output = Command::new(ffmpeg)
        .args(["-v", "error", "-ss", seek, "-i"])
        .arg(path)
        .args([
            "-frames:v",
            "1",
            "-vf",
            &format!("scale={width}:-2"),
            "-f",
            "image2pipe",
            "-vcodec",
            "mjpeg",
            "-",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .ok()?;

    if !output.status.success() || output.stdout.len() < 1024 {
        return None;
    }
    Some(output.stdout)
}

pub fn which_ffmpeg() -> Option<PathBuf> {
    let exe = if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" };

    if let Some(custom) = std::env::var_os("CAMERAG_FFMPEG") {
        let candidate = PathBuf::from(custom);
        if candidate.is_file() {
            return Some(candidate);
        }
    }

    if let Ok(current) = std::env::current_exe() {
        if let Some(dir) = current.parent() {
            let candidate = dir.join(exe);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    let paths = std::env::var_os("PATH")?;
    std::env::split_paths(&paths)
        .map(|dir| dir.join(exe))
        .find(|candidate| candidate.is_file())
}
