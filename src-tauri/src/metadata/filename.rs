use chrono::{Datelike, NaiveDate, NaiveDateTime, Timelike};


/// 第二级兜底：从文件名中解析拍摄时间
///
/// 支持形如：
/// - `IMG_20240102_153045.jpg` / `20240102-153045`
/// - `2024-01-02 15-30-45.png` / `2024_01_02_15_30_45`
/// - `Screenshot_2024-01-02-15-30-45.webp`
/// - `VID_20240103.mp4`（仅日期，时间取 00:00:00）
///
/// 同名中出现多个日期时（如 `20231115_backup_20240102.jpg`），优先取**带显式时间**的
/// 候选，同级则取**最后一个**——备份/导出戳通常在前，真正的拍摄时间在后。
pub fn parse(file_name: &str) -> Option<NaiveDateTime> {
    let mut best: Option<(NaiveDateTime, bool)> = None;
    for cand in candidates(file_name) {
        // 优先带显式时间的候选；同级取靠后的
        let better = match &best {
            None => true,
            Some((_, best_has_time)) => cand.1 >= *best_has_time,
        };
        if better {
            best = Some(cand);
        }
    }
    best.map(|(t, _)| t)
}

/// 收集文件名中所有可能的日期候选：`(时间, 是否带显式时间)`
fn candidates(name: &str) -> Vec<(NaiveDateTime, bool)> {
    let mut out = separated_candidates(name);
    out.extend(compact_candidates(name));
    out
}

/// 严格校验：合理年份区间，避免误把随机数字当成日期
fn make_date(y: i32, m: u32, d: u32) -> Option<NaiveDate> {
    if !(1970..=2100).contains(&y) || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let date = NaiveDate::from_ymd_opt(y, m, d)?;
    // 允许少量未来时间（时区误差），但排除明显不合理的
    let today = chrono::Local::now().date_naive();
    if date > today + chrono::Duration::days(2) {
        return None;
    }
    Some(date)
}

fn digits(bytes: &[u8], start: usize, len: usize) -> Option<String> {
    if start + len > bytes.len() {
        return None;
    }
    let s = std::str::from_utf8(&bytes[start..start + len]).ok()?;
    if s.bytes().all(|b| b.is_ascii_digit()) {
        Some(s.to_string())
    } else {
        None
    }
}

/// 紧跟日期之后的时间：允许 1~2 个分隔符，支持 `153045` 与 `15-30-45`
fn time_after(bytes: &[u8], start: usize) -> Option<(u32, u32, u32)> {
    let tail = &bytes[start.min(bytes.len())..];
    // 跳过开头的分隔符（_ - . 空格 T）
    let mut offset = 0usize;
    while offset < tail.len().min(3) && !tail[offset].is_ascii_digit() {
        offset += 1;
    }
    let tail = &tail[offset..];

    if let Some(s) = digits(tail, 0, 6) {
        if let Some(t) = make_time(&s) {
            return Some(t);
        }
    }
    if tail.len() >= 8 {
        for sep in [b'-', b'_', b'.', b' '] {
            if tail[0].is_ascii_digit() && tail[2] == sep && tail[5] == sep {
                let a = digits(tail, 0, 2);
                let b = digits(tail, 3, 2);
                let c = digits(tail, 6, 2);
                if let (Some(a), Some(b), Some(c)) = (a, b, c) {
                    if let Some(t) = make_time(&format!("{a}{b}{c}")) {
                        return Some(t);
                    }
                }
            }
        }
    }
    None
}

fn make_time(s: &str) -> Option<(u32, u32, u32)> {
    let hh: u32 = s[0..2].parse().ok()?;
    let mm: u32 = s[2..4].parse().ok()?;
    let ss: u32 = s[4..6].parse().ok()?;
    if hh > 23 || mm > 59 || ss > 60 {
        return None;
    }
    Some((hh, mm, ss))
}

fn compact_candidates(name: &str) -> Vec<(NaiveDateTime, bool)> {
    let bytes = name.as_bytes();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i + 8 <= bytes.len() {
        let date = digits(bytes, i, 8).and_then(|ds| {
            make_date(
                ds[0..4].parse().ok()?,
                ds[4..6].parse().ok()?,
                ds[6..8].parse().ok()?,
            )
        });
        if let Some(date) = date {
            let (hh, mm, ss, has_time) = match time_after(bytes, i + 8) {
                Some((h, m, s)) => (h, m, s.min(59), true),
                None => (0, 0, 0, false),
            };
            if let Some(dt) = date.and_hms_opt(hh, mm, ss) {
                out.push((dt, has_time));
            }
        }
        i += 1;
    }
    out
}

fn separated_candidates(name: &str) -> Vec<(NaiveDateTime, bool)> {
    let bytes = name.as_bytes();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i + 10 <= bytes.len() {
        let a = digits(bytes, i, 4);
        let sep1 = bytes.get(i + 4).copied();
        let b = if matches!(sep1, Some(b'-') | Some(b'_') | Some(b'.')) {
            digits(bytes, i + 5, 2)
        } else {
            None
        };
        let sep2 = if b.is_some() { bytes.get(i + 7).copied() } else { None };
        let c = if matches!(sep2, Some(b'-') | Some(b'_') | Some(b'.')) {
            digits(bytes, i + 8, 2)
        } else {
            None
        };
        if let (Some(a), Some(b), Some(c)) = (a, b, c) {
            let date = a.parse::<i32>().ok().and_then(|y| {
                let m: u32 = b.parse().ok()?;
                let d: u32 = c.parse().ok()?;
                make_date(y, m, d)
            });
            if let Some(date) = date {
                let (hh, mm, ss, has_time) = match time_after(bytes, i + 10) {
                    Some((h, m, s)) => (h, m, s.min(59), true),
                    None => (0, 0, 0, false),
                };
                if let Some(dt) = date.and_hms_opt(hh, mm, ss) {
                    out.push((dt, has_time));
                }
            }
        }
        i += 1;
    }
    out
}

/// 便捷方法：把文件名时间写回 entry（第二级兜底）
pub fn apply(entry: &mut crate::metadata::PhotoEntry) -> bool {
    // 只看主名，避免扩展名中的数字干扰判断
    let name = if entry.stem.is_empty() {
        entry.file_name.as_str()
    } else {
        entry.stem.as_str()
    };
    if let Some(t) = parse(name) {
        entry.shot_time = Some(format_time(t));
        entry.date_source = crate::metadata::SRC_FILENAME.to_string();
        true
    } else {
        false
    }
}

pub fn format_time(t: NaiveDateTime) -> String {
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
        t.year(),
        t.month(),
        t.day(),
        t.hour(),
        t.minute(),
        t.second()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(name: &str) -> Option<String> {
        parse(name).map(|t| t.format("%Y-%m-%d %H:%M:%S").to_string())
    }

    #[test]
    fn compact_datetime() {
        assert_eq!(p("IMG_20240102_153045.jpg").as_deref(), Some("2024-01-02 15:30:45"));
        assert_eq!(p("20240102-153045.png").as_deref(), Some("2024-01-02 15:30:45"));
    }

    #[test]
    fn separated_date_only() {
        assert_eq!(p("Screenshot_2024-01-02-15-30-45.webp").as_deref(), Some("2024-01-02 15:30:45"));
        assert_eq!(p("2024_01_02.png").as_deref(), Some("2024-01-02 00:00:00"));
    }

    #[test]
    fn rejects_non_date() {
        assert!(p("DSC_00123.jpg").is_none());
        assert!(p("holiday.jpg").is_none());
    }

    #[test]
    fn prefers_last_date_when_backup_stamp_comes_first() {
        // 备份戳在前、真正拍摄时间在后 → 取后者
        assert_eq!(
            p("20231115_backup_20240102.jpg").as_deref(),
            Some("2024-01-02 00:00:00")
        );
    }

    #[test]
    fn prefers_candidate_with_explicit_time() {
        // 两个候选，只有后者带时间 → 取带时间的那个
        assert_eq!(
            p("20231115_backup_20240102_153045.jpg").as_deref(),
            Some("2024-01-02 15:30:45")
        );
    }

    #[test]
    fn multiple_dates_takes_last_when_neither_has_time() {
        assert_eq!(
            p("19991231_export_20240102.png").as_deref(),
            Some("2024-01-02 00:00:00")
        );
    }

    #[test]
    fn rejects_impossible_date() {
        assert!(p("99991345_x.jpg").is_none());
    }

    #[test]
    fn keeps_extension_noise() {
        // 合法时间但文件名中无日期
        assert_eq!(p("photo").as_deref(), None);
    }
}
