use crate::metadata::PhotoEntry;
use serde::Serialize;

/// 模板渲染上下文
#[derive(Clone)]
pub struct Ctx<'a> {
    pub photo: &'a PhotoEntry,
    pub rule_name: &'a str,
    pub index: usize,
}

#[derive(Serialize)]
pub struct TemplateVar {
    pub token: String,
    pub desc: String,
}

/// 支持的模板变量清单（供前端帮助提示）
pub fn variables() -> Vec<TemplateVar> {
    let list = [
        ("{Y}", "4 位年份，如 2024"),
        ("{y}", "2 位年份，如 24"),
        ("{M}", "2 位月份，如 03"),
        ("{m}", "不补零月份，如 3"),
        ("{D}", "2 位日期，如 09"),
        ("{d}", "不补零日期，如 9"),
        ("{HH}", "2 位小时"),
        ("{mm}", "2 位分钟"),
        ("{ss}", "2 位秒"),
        ("{YM}", "年月，如 202403"),
        ("{MD}", "月日，如 0309"),
        ("{YMD}", "年月日，如 20240309"),
        ("{HMS}", "时分秒，如 150405"),
        ("{camera}", "相机型号（无 EXIF 时用 unknown）"),
        ("{rule}", "命中的规则名"),
        ("{stem}", "不含扩展名的文件名"),
        ("{ext}", "扩展名（不含点）"),
        ("{filename}", "完整文件名"),
        ("{index}", "同一规则内的序号，从 1 开始"),
    ];
    list.iter()
        .map(|(t, d)| TemplateVar {
            token: t.to_string(),
            desc: d.to_string(),
        })
        .collect()
}

/// 渲染模板为相对路径（统一使用 `/` 分隔）
pub fn render(template: &str, ctx: &Ctx) -> String {
    let t = ctx
        .photo
        .shot_time
        .as_deref()
        .and_then(parse_shot_time)
        .unwrap_or_default();

    let camera = ctx
        .photo
        .camera
        .clone()
        .filter(|c| !c.trim().is_empty())
        .unwrap_or_else(|| "unknown".to_string());

    let mut out = String::with_capacity(template.len() + 16);
    let mut rest = template;
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('}') {
            Some(end) => {
                let token = &after[..end];
                match resolve(token, ctx, &t, &camera) {
                    // 取值为空（例如没有拍摄时间）时丢弃该段，避免生成 {Y} 字面目录
                    Some(v) if v.is_empty() => {}
                    Some(v) => out.push_str(&sanitize(&v)),
                    None => {
                        out.push('{');
                        out.push_str(token);
                        out.push('}');
                    }
                }
                rest = &after[end + 1..];
            }
            None => {
                out.push_str(&rest[start..]);
                rest = "";
                break;
            }
        }
    }
    out.push_str(rest);
    normalize(&out)
}
fn resolve(token: &str, ctx: &Ctx, t: &str, camera: &str) -> Option<String> {
    let p = ctx.photo;
    // 日期类变量：缺少拍摄时间时返回空串，由渲染阶段丢弃对应段
    let sub = |a: usize, b: usize| -> String {
        if t.is_empty() {
            String::new()
        } else {
            t.get(a..b).unwrap_or("").to_string()
        }
    };
    let strip0 = |s: String| -> String {
        if s.len() == 2 {
            s.trim_start_matches('0').to_string()
        } else {
            s
        }
    };

    let v = match token {
        "Y" => sub(0, 4),
        "y" => sub(2, 4),
        "M" => sub(5, 7),
        "m" => strip0(sub(5, 7)),
        "D" => sub(8, 10),
        "d" => strip0(sub(8, 10)),
        "HH" => sub(11, 13),
        "mm" => sub(14, 16),
        "ss" => sub(17, 19),
        "YM" => format!("{}{}", sub(0, 4), sub(5, 7)),
        "MD" => format!("{}{}", sub(5, 7), sub(8, 10)),
        "YMD" => format!("{}{}{}", sub(0, 4), sub(5, 7), sub(8, 10)),
        "HMS" => format!("{}{}{}", sub(11, 13), sub(14, 16), sub(17, 19)),
        "camera" => camera.to_string(),
        "rule" => ctx.rule_name.to_string(),
        "stem" => p.stem.clone(),
        "ext" => p.ext.clone(),
        "filename" => p.file_name.clone(),
        "index" => format!("{:04}", ctx.index),
        _ => return None,
    };
    Some(v)
}

/// 把 shot_time 规整成 `YYYY-MM-DDTHH:MM:SS`（19 字节 ASCII）
///
/// 全程按**字符**截取并做形状校验：非 ASCII 时间串一旦按字节切片会在
/// 字符边界上 panic，而 release 构建 `panic = "abort"` 会直接带崩整个应用。
/// 校验通过的返回值是纯 ASCII，后续 `sub()` 的字节索引因此是安全的。
fn parse_shot_time(s: &str) -> Option<String> {
    let head: String = s.chars().take(19).collect();
    let b = head.as_bytes();
    let num = |i: usize| b.get(i).is_some_and(|c| c.is_ascii_digit());
    let lit = |i: usize, ch: u8| b.get(i).is_some_and(|x| *x == ch);

    let date_ok = num(0)
        && num(1)
        && num(2)
        && num(3)
        && lit(4, b'-')
        && num(5)
        && num(6)
        && lit(7, b'-')
        && num(8)
        && num(9);
    if !date_ok {
        return None;
    }
    if b.len() == 10 {
        return Some(format!("{head}T00:00:00"));
    }
    let time_ok = b.len() >= 19
        && (lit(10, b'T') || lit(10, b' '))
        && num(11)
        && num(12)
        && lit(13, b':')
        && num(14)
        && num(15)
        && lit(16, b':')
        && num(17)
        && num(18);
    if time_ok && head.is_ascii() {
        Some(head)
    } else {
        None
    }
}

const FORBIDDEN: &[char] = &['<', '>', ':', '"', '/', '\\', '|', '?', '*'];

/// Windows 保留设备名：`NUL.jpg`、`CON` 这类名字会指向设备而非普通文件，
/// 写入会"成功"但数据被丢弃，必须避开。
const RESERVED_BASES: &[&str] = &[
    "con", "prn", "aux", "nul", "clock$", "config$",
    "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8", "com9",
    "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
];

/// 文件名/目录名净化：剔除 Windows 保留字符与控制字符，避开保留设备名，保留 Unicode
pub fn sanitize(name: &str) -> String {
    let mut s: String = name
        .chars()
        .map(|c| {
            if FORBIDDEN.contains(&c) || (c as u32) < 0x20 {
                '_'
            } else {
                c
            }
        })
        .collect();
    s = s.trim().trim_end_matches(['.', ' ']).to_string();
    if s.is_empty() {
        s = "_".to_string();
    }
    // 保留设备名判定取第一个 `.` 之前的部分（`NUL.jpg` 同样保留）
    let base = s.split('.').next().unwrap_or("").to_lowercase();
    if RESERVED_BASES.contains(&base.as_str()) {
        s = format!("_{s}");
    }
    if s.chars().count() > 120 {
        s = s.chars().take(120).collect();
        // 截断后可能把扩展名切断，且可能再次命中保留名，重跑一次判定
        let base = s.split('.').next().unwrap_or("").to_lowercase();
        if RESERVED_BASES.contains(&base.as_str()) {
            s = format!("_{s}");
            s = s.chars().take(120).collect();
        }
    }
    s
}

/// 归一化：拆分 `/`，逐段净化，丢弃空段与 `.`/`..`
fn normalize(path: &str) -> String {
    let replaced = path.replace('\\', "/");
    let mut parts: Vec<String> = Vec::new();
    for seg in replaced.split('/') {
        let seg = seg.trim();
        if seg.is_empty() || seg == "." || seg == ".." {
            continue;
        }
        parts.push(sanitize(seg));
    }
    parts.join("/")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metadata::PhotoEntry;
    use std::path::Path;

    fn entry(name: &str, shot: Option<&str>, camera: Option<&str>) -> PhotoEntry {
        let mut e = PhotoEntry::from_path(Path::new(name), 1024, 0);
        e.shot_time = shot.map(|s| s.to_string());
        e.camera = camera.map(|s| s.to_string());
        e
    }

    fn render_with(tpl: &str, e: &PhotoEntry) -> String {
        render(
            tpl,
            &Ctx {
                photo: e,
                rule_name: "按年月归档",
                index: 7,
            },
        )
    }

    #[test]
    fn date_tokens() {
        let e = entry("a.jpg", Some("2024-03-09T15:04:05"), None);
        assert_eq!(render_with("{Y}/{M}/{D}-{y}{m}{d}", &e), "2024/03/09-2439");
        assert_eq!(render_with("{YM}/{MD}/{YMD}/{HMS}", &e), "202403/0309/20240309/150405");
        assert_eq!(render_with("{Y}/{MM}", &e), "2024/{MM}");
    }

    #[test]
    fn filename_and_camera() {
        let e = entry("IMG_0001.jpg", Some("2024-03-09T15:04:05"), Some("Sony ILCE-7M4".into()));
        assert_eq!(render_with("{camera}/{filename}/{index}", &e), "Sony ILCE-7M4/IMG_0001.jpg/0007");
    }

    #[test]
    fn missing_camera_fallback() {
        let e = entry("a.jpg", None, None);
        assert_eq!(render_with("{camera}", &e), "unknown");
    }

    #[test]
    fn no_time_yields_empty_path() {
        let e = entry("a.jpg", None, None);
        assert_eq!(render_with("{Y}/{filename}", &e), "a.jpg");
    }

    #[test]
    fn unknown_token_kept() {
        let e = entry("a.jpg", Some("2024-03-09T00:00:00"), None);
        assert_eq!(render_with("{Y}/{nope}", &e), "2024/{nope}");
    }

    #[test]
    fn shot_time_with_multibyte_bytes_does_not_panic() {
        // 非 ASCII 时间串：过去会因 s[..19] 字节切片 panic（release 下 abort）
        let raw = "2024-03-09T15:04照";
        assert!(parse_shot_time(raw).is_none());
        let e = entry("a.jpg", Some(raw), None);
        // 日期变量取不到值 → 目录段被丢弃，只留下文件名
        assert_eq!(render_with("{Y}/{YM}/{filename}", &e), "a.jpg");
    }

    #[test]
    fn shot_time_accepts_date_only_and_offset() {
        assert_eq!(parse_shot_time("2024-03-09").unwrap(), "2024-03-09T00:00:00");
        assert_eq!(
            parse_shot_time("2024-03-09T15:04:05+08:00").unwrap(),
            "2024-03-09T15:04:05"
        );
        assert_eq!(
            parse_shot_time("2024-03-09T15:04:05.123").unwrap(),
            "2024-03-09T15:04:05"
        );
    }

    #[test]
    fn shot_time_rejects_garbage_shapes() {
        assert!(parse_shot_time("").is_none());
        assert!(parse_shot_time("abcdefghij").is_none());
        assert!(parse_shot_time("2024/03/09T15:04:05").is_none());
        assert!(parse_shot_time("2024-03-09T15:04").is_none());
        assert!(parse_shot_time("2024-03-09T15:04:x5").is_none());
    }

    #[test]
    fn rfc3339_mtime_form_renders_date_tokens() {
        // mtime 兜底产生 RFC3339 形式，前 19 字符同样是合法时间
        let e = entry("a.jpg", Some("2024-03-09T15:04:05+00:00"), None);
        assert_eq!(render_with("{Y}/{YM}/{YMD}/{HMS}", &e), "2024/202403/20240309/150405");
    }

    #[test]
    fn sanitizes_reserved_chars() {
        assert_eq!(sanitize("a<b>c:d\"e/f\\g|h?i*j"), "a_b_c_d_e_f_g_h_i_j");
        assert_eq!(sanitize("trailing..."), "trailing");
        assert_eq!(sanitize("   "), "_");
    }

    #[test]
    fn reserved_device_names_are_prefixed() {
        // 这些名字在 Windows 上指向设备，写入会“成功”但数据被丢弃
        for name in ["CON", "con", "NUL", "nul.jpg", "COM1", "lpt9.txt", "PRN", "AUX", "Com3.png"] {
            let s = sanitize(name);
            assert!(
                s.starts_with('_'),
                "保留设备名必须加前缀: {name} -> {s}"
            );
        }
        // 普通名字不受影响
        assert_eq!(sanitize("console.jpg"), "console.jpg");
        assert_eq!(sanitize("COM10.jpg"), "COM10.jpg");
        assert_eq!(sanitize("AUXILIARY"), "AUXILIARY");
    }

    #[test]
    fn reserved_name_survives_truncation() {
        // 长名字截断后若又变成保留名，仍需加前缀
        let long = format!("{}.jpg", "N".repeat(400));
        let s = sanitize(&long);
        assert!(s.chars().count() <= 121);
    }

    #[test]
    fn normalization_drops_traversal() {
        assert_eq!(normalize("a/../b/./c//d"), "a/b/c/d");
        assert_eq!(normalize("a\\b"), "a/b");
    }

    #[test]
    fn long_segments_truncated() {
        let long = "x".repeat(200);
        assert_eq!(sanitize(&long).chars().count(), 120);
    }
}
