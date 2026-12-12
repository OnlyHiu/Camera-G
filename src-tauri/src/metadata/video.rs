//! ISO-BMFF（mp4 / mov / insv…）盒子解析：时长、编码、尺寸、旋转。
//!
//! 只读盒子头，不读媒体数据：先按顶层盒子跳到 `moov`，再把它读进内存逐层解析。
//! `moov` 在文件头还是尾都能处理——这是手机与相机写入习惯不同的常见坑。

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

#[derive(Debug, Clone, Default)]
pub struct VideoInfo {
    pub duration_ms: Option<i64>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub codec: Option<String>,
    /// 0 / 90 / 180 / 270（顺时针），手机竖拍靠它显示正立
    pub rotation: i32,
}

const VIDEO_CODECS: &[&[u8; 4]] = &[
    b"avc1", b"avc3", b"hvc1", b"hev1", b"av01", b"vp09", b"mp4v", b"apch", b"apcn", b"apcs",
    b"apco", b"ap4h",
];

pub fn read(path: &Path) -> Option<VideoInfo> {
    let file_len = std::fs::metadata(path).ok()?.len();
    if file_len < 32 {
        return None;
    }
    let mut file = File::open(path).ok()?;

    let (body_off, body_len) = find_top_box(&mut file, file_len, b"moov")?;
    if body_len == 0 || body_len > 8 * 1024 * 1024 {
        return None;
    }

    let mut buf = vec![0u8; body_len as usize];
    file.seek(SeekFrom::Start(body_off)).ok()?;
    file.read_exact(&mut buf).ok()?;

    let mut info = VideoInfo::default();
    parse_moov(&buf, &mut info);
    Some(info)
}

/// 顶层盒子扫描：返回目标盒子的 (body_offset, body_len)
fn find_top_box(file: &mut File, file_len: u64, want: &[u8; 4]) -> Option<(u64, u64)> {
    let mut pos = 0u64;
    let mut guard = 0;
    while pos + 8 <= file_len && guard < 100_000 {
        guard += 1;
        file.seek(SeekFrom::Start(pos)).ok()?;
        let mut hdr = [0u8; 8];
        file.read_exact(&mut hdr).ok()?;
        let size32 = u32::from_be_bytes([hdr[0], hdr[1], hdr[2], hdr[3]]) as u64;
        let typ = [hdr[4], hdr[5], hdr[6], hdr[7]];

        let (total, body_off) = if size32 == 1 {
            let mut ext = [0u8; 8];
            file.read_exact(&mut ext).ok()?;
            (u64::from_be_bytes(ext), pos + 16)
        } else if size32 == 0 {
            (file_len - pos, pos + 8)
        } else {
            (size32, pos + 8)
        };

        if total < 8 || body_off > file_len {
            return None;
        }
        if typ == *want {
            let body_len = total.saturating_sub(body_off - pos).min(file_len - body_off);
            return Some((body_off, body_len));
        }
        pos = pos.saturating_add(total);
    }
    None
}

/// 遍历一段缓冲区里的子盒子：返回 (body_start, body_end, type)
fn children(buf: &[u8], start: usize, end: usize) -> Vec<(usize, usize, [u8; 4])> {
    let mut out = Vec::new();
    let mut pos = start;
    let end = end.min(buf.len());
    while pos + 8 <= end {
        let size = u32::from_be_bytes([buf[pos], buf[pos + 1], buf[pos + 2], buf[pos + 3]]) as usize;
        let typ = [buf[pos + 4], buf[pos + 5], buf[pos + 6], buf[pos + 7]];
        let (total, body) = if size == 1 && pos + 16 <= end {
            let big = u64::from_be_bytes([
                buf[pos + 8],
                buf[pos + 9],
                buf[pos + 10],
                buf[pos + 11],
                buf[pos + 12],
                buf[pos + 13],
                buf[pos + 14],
                buf[pos + 15],
            ]) as usize;
            (big, pos + 16)
        } else if size == 0 {
            (end - pos, pos + 8)
        } else {
            (size, pos + 8)
        };
        if total < 8 || pos + total > end {
            break;
        }
        out.push((body, pos + total, typ));
        pos += total;
    }
    out
}

fn parse_moov(buf: &[u8], info: &mut VideoInfo) {
    for (bs, be, typ) in children(buf, 0, buf.len()) {
        match &typ {
            b"mvhd" => {
                if let Some((timescale, duration)) = parse_mvhd(&buf[bs..be]) {
                    if timescale > 0 {
                        info.duration_ms =
                            Some((duration as i128 * 1000 / timescale as i128) as i64);
                    }
                }
            }
            b"trak" => {
                let mut tkhd = None;
                let mut stsd = None;
                for (cs, ce, ct) in children(buf, bs, be) {
                    match &ct {
                        b"tkhd" => tkhd = parse_tkhd(&buf[cs..ce]),
                        b"mdia" => {
                            for (ms, me, mt) in children(buf, cs, ce) {
                                if &mt != b"minf" {
                                    continue;
                                }
                                for (is, ie, it) in children(buf, ms, me) {
                                    if &it != b"stbl" {
                                        continue;
                                    }
                                    for (ss, se, st) in children(buf, is, ie) {
                                        if &st == b"stsd" {
                                            stsd = parse_stsd(&buf[ss..se]);
                                        }
                                    }
                                }
                            }
                        }
                        _ => {}
                    }
                }

                if let Some((w, h, codec)) = stsd {
                    info.codec = Some(codec);
                    info.width = Some(w);
                    info.height = Some(h);
                }
                if let Some((w, h, rotation)) = tkhd {
                    if info.width.is_none() {
                        info.width = Some(w);
                        info.height = Some(h);
                    }
                    info.rotation = rotation;
                }
            }
            _ => {}
        }
    }
}

fn parse_mvhd(b: &[u8]) -> Option<(u32, u64)> {
    if b.is_empty() {
        return None;
    }
    if b[0] == 1 {
        if b.len() < 32 {
            return None;
        }
        let ts = u32::from_be_bytes([b[20], b[21], b[22], b[23]]);
        let dur = u64::from_be_bytes([b[24], b[25], b[26], b[27], b[28], b[29], b[30], b[31]]);
        Some((ts, dur))
    } else {
        if b.len() < 20 {
            return None;
        }
        let ts = u32::from_be_bytes([b[12], b[13], b[14], b[15]]);
        let dur = u32::from_be_bytes([b[16], b[17], b[18], b[19]]) as u64;
        Some((ts, dur))
    }
}

/// tkhd → (width, height, rotation)
fn parse_tkhd(b: &[u8]) -> Option<(u32, u32, i32)> {
    if b.is_empty() {
        return None;
    }
    let (matrix_off, dim_off) = if b[0] == 1 { (52, 88) } else { (40, 76) };
    if b.len() < dim_off + 8 {
        return None;
    }
    let a = i32::from_be_bytes([b[matrix_off], b[matrix_off + 1], b[matrix_off + 2], b[matrix_off + 3]])
        as f64
        / 65536.0;
    let bb = i32::from_be_bytes([
        b[matrix_off + 4],
        b[matrix_off + 5],
        b[matrix_off + 6],
        b[matrix_off + 7],
    ]) as f64
        / 65536.0;
    let width = u32::from_be_bytes([b[dim_off], b[dim_off + 1], b[dim_off + 2], b[dim_off + 3]]) >> 16;
    let height =
        u32::from_be_bytes([b[dim_off + 4], b[dim_off + 5], b[dim_off + 6], b[dim_off + 7]]) >> 16;

    let deg = if a == 0.0 && bb == 0.0 {
        0
    } else {
        (bb.atan2(a) * 180.0 / std::f64::consts::PI).round() as i32
    };
    let rotation = ((deg % 360) + 360) % 360;

    Some((width, height, rotation))
}

/// stsd → (width, height, codec fourcc)
fn parse_stsd(b: &[u8]) -> Option<(u32, u32, String)> {
    if b.len() < 16 {
        return None;
    }
    let mut pos = 8usize; // version/flags + entry_count
    let mut guard = 0;
    while pos + 8 <= b.len() && guard < 32 {
        guard += 1;
        let size = u32::from_be_bytes([b[pos], b[pos + 1], b[pos + 2], b[pos + 3]]) as usize;
        if size < 16 || pos + size > b.len() {
            break;
        }
        let fourcc = [b[pos + 4], b[pos + 5], b[pos + 6], b[pos + 7]];
        let is_video = VIDEO_CODECS.iter().any(|c| **c == fourcc);
        if is_video && pos + 36 <= b.len() {
            let w = u16::from_be_bytes([b[pos + 32], b[pos + 33]]) as u32;
            let h = u16::from_be_bytes([b[pos + 34], b[pos + 35]]) as u32;
            let codec = match &fourcc {
                b"avc1" | b"avc3" => "h264",
                b"hvc1" | b"hev1" => "hevc",
                b"av01" => "av1",
                b"vp09" => "vp9",
                b"mp4v" => "mpeg4",
                b"apch" | b"apcn" | b"apcs" | b"apco" | b"ap4h" => "prores",
                _ => "unknown",
            };
            return Some((w, h, codec.to_string()));
        }
        pos += size;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mvhd_v0_and_v1() {
        let mut b = vec![0u8; 20];
        b[0] = 0;
        b[12..16].copy_from_slice(&600u32.to_be_bytes());
        b[16..20].copy_from_slice(&1200u32.to_be_bytes());
        assert_eq!(parse_mvhd(&b), Some((600, 1200)));

        let mut b = vec![0u8; 32];
        b[0] = 1;
        b[20..24].copy_from_slice(&1000u32.to_be_bytes());
        b[24..32].copy_from_slice(&2500u64.to_be_bytes());
        assert_eq!(parse_mvhd(&b), Some((1000, 2500)));
    }

    #[test]
    fn tkhd_rotation_detection() {
        // 90°：a=0, b=1.0（16.16 定点）
        let mut b = vec![0u8; 96];
        b[40..44].copy_from_slice(&0i32.to_be_bytes());
        b[44..48].copy_from_slice(&65536i32.to_be_bytes());
        b[76..80].copy_from_slice(&(1920u32 << 16).to_be_bytes());
        b[80..84].copy_from_slice(&(1080u32 << 16).to_be_bytes());
        let (w, h, rot) = parse_tkhd(&b).unwrap();
        assert_eq!((w, h, rot), (1920, 1080, 90));
    }

    #[test]
    fn stsd_finds_hevc() {
        let mut b = vec![0u8; 8 + 40];
        b[4..8].copy_from_slice(&1u32.to_be_bytes()); // entry_count
        b[8..12].copy_from_slice(&40u32.to_be_bytes()); // entry size
        b[12..16].copy_from_slice(b"hvc1");
        b[8 + 32..8 + 34].copy_from_slice(&3840u16.to_be_bytes());
        b[8 + 34..8 + 36].copy_from_slice(&2160u16.to_be_bytes());
        let (w, h, codec) = parse_stsd(&b).unwrap();
        assert_eq!((w, h, codec.as_str()), (3840, 2160, "hevc"));
    }
}
