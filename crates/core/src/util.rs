//! Helper kecil yang meniru semantik JavaScript lama (`Number(v)`, `String(v)`)
//! supaya data lama di KV dan data.json dibaca persis sama seperti versi JS.

use serde_json::Value;

/// `Number(v)` versi JS. `None` = NaN / tidak bisa dibaca.
pub fn js_number(v: &Value) -> Option<f64> {
    match v {
        Value::Null => Some(0.0),
        Value::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
        Value::Number(n) => n.as_f64(),
        Value::String(s) => {
            let t = s.trim();
            if t.is_empty() {
                return Some(0.0);
            }
            if let Some(h) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
                return u64::from_str_radix(h, 16).ok().map(|x| x as f64);
            }
            match t {
                "Infinity" | "+Infinity" => Some(f64::INFINITY),
                "-Infinity" => Some(f64::NEG_INFINITY),
                _ => t.parse::<f64>().ok().filter(|_| !t.contains(|c: char| c.is_alphabetic() && c != 'e' && c != 'E')),
            }
        }
        Value::Array(a) if a.is_empty() => Some(0.0),
        Value::Array(a) if a.len() == 1 => js_number(&a[0]),
        _ => None,
    }
}

/// `num(v, d)` lama: angka berhingga atau default.
pub fn num_or(v: Option<&Value>, d: f64) -> f64 {
    match v.and_then(js_number) {
        Some(x) if x.is_finite() => x,
        _ => d,
    }
}
pub fn num(v: Option<&Value>) -> f64 {
    num_or(v, 0.0)
}

/// `int(v, d)` lama: `Math.floor(Number(v))` atau default.
pub fn int_or(v: Option<&Value>, d: i64) -> i64 {
    match v.and_then(js_number) {
        Some(x) if x.is_finite() => {
            let f = x.floor();
            if f > 9.0e15 {
                9_000_000_000_000_000
            } else if f < -9.0e15 {
                -9_000_000_000_000_000
            } else {
                f as i64
            }
        }
        _ => d,
    }
}
pub fn int(v: Option<&Value>) -> i64 {
    int_or(v, 0)
}

/// `String(v)` versi JS untuk nilai skalar.
pub fn js_string(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => fmt_num(n.as_f64().unwrap_or(0.0)),
        Value::Array(a) => a.iter().map(js_string).collect::<Vec<_>>().join(","),
        Value::Object(_) => "[object Object]".into(),
    }
}

/// `str(v, max)` lama, ditambah pembersihan karakter kontrol (tidak pernah dibutuhkan di nama).
pub fn str_max(v: Option<&Value>, max: usize) -> String {
    let s = v.map(js_string).unwrap_or_default();
    s.chars().filter(|c| !c.is_control()).take(max).collect()
}

/// Format angka seperti JS: 12 bukan 12.0.
pub fn fmt_num(x: f64) -> String {
    if !x.is_finite() {
        return "0".into();
    }
    if x.fract() == 0.0 && x.abs() < 1e15 {
        format!("{}", x as i64)
    } else {
        let s = format!("{:.4}", x);
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

/// Warna hex aman untuk dipakai di atribut style: hanya `#RGB`, `#RRGGBB`, `#RRGGBBAA`.
pub fn hex_color(v: Option<&Value>) -> String {
    let s: String = str_max(v, 9).chars().filter(|c| *c == '#' || c.is_ascii_hexdigit()).collect();
    if s.is_empty() {
        return String::new();
    }
    let s = if s.starts_with('#') { s } else { format!("#{s}") };
    safe_color(&s).unwrap_or_default()
}
/// Validasi ketat warna untuk CSS. Mengembalikan `None` kalau tidak valid.
pub fn safe_color(s: &str) -> Option<String> {
    let h = s.strip_prefix('#')?;
    if matches!(h.len(), 3 | 6 | 8) && h.chars().all(|c| c.is_ascii_hexdigit()) {
        Some(format!("#{}", h.to_ascii_lowercase()))
    } else {
        None
    }
}

/// Escape HTML untuk teks & nilai atribut (selalu pakai tanda kutip ganda di atribut).
pub fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\'' => o.push_str("&#39;"),
            '`' => o.push_str("&#96;"),
            c if c.is_control() && c != '\n' && c != '\t' => {}
            c => o.push(c),
        }
    }
    o
}

/// Percent-encode untuk nilai query string.
pub fn urlenc(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => o.push(b as char),
            _ => o.push_str(&format!("%{:02X}", b)),
        }
    }
    o
}

/// Decode `application/x-www-form-urlencoded` (juga untuk query string).
pub fn urldec(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < b.len() => {
                let h = std::str::from_utf8(&b[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok());
                match h {
                    Some(x) => {
                        out.push(x);
                        i += 2;
                    }
                    None => out.push(b'%'),
                }
            }
            x => out.push(x),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Parse query/form menjadi daftar pasangan (urutan dipertahankan, kunci boleh berulang).
pub fn parse_pairs(s: &str) -> Vec<(String, String)> {
    s.split('&')
        .filter(|p| !p.is_empty())
        .take(5000)
        .map(|p| {
            let (k, v) = p.split_once('=').unwrap_or((p, ""));
            (urldec(k), urldec(v))
        })
        .collect()
}

/// Akses nilai form/query.
#[derive(Default, Debug, Clone)]
pub struct Params(pub Vec<(String, String)>);
impl Params {
    pub fn parse(s: &str) -> Self {
        Params(parse_pairs(s.trim_start_matches('?')))
    }
    pub fn get(&self, k: &str) -> Option<&str> {
        self.0.iter().find(|(a, _)| a == k).map(|(_, v)| v.as_str())
    }
    pub fn str(&self, k: &str, max: usize) -> String {
        self.get(k).unwrap_or("").chars().filter(|c| !c.is_control()).take(max).collect::<String>().trim().to_string()
    }
    /// Nilai mentah (tanpa trim) untuk password.
    pub fn raw(&self, k: &str, max_bytes: usize) -> Option<String> {
        let v = self.get(k)?;
        if v.len() > max_bytes {
            None
        } else {
            Some(v.to_string())
        }
    }
    pub fn int(&self, k: &str) -> i64 {
        self.get(k).and_then(|v| v.trim().parse::<f64>().ok()).filter(|x| x.is_finite()).map(|x| x.floor().clamp(-9e15, 9e15) as i64).unwrap_or(0)
    }
    pub fn num(&self, k: &str) -> Option<f64> {
        let v = self.get(k)?.trim();
        if v.is_empty() {
            return None;
        }
        v.parse::<f64>().ok().filter(|x| x.is_finite() && x.abs() < 1e12)
    }
    pub fn has(&self, k: &str) -> bool {
        self.get(k).is_some()
    }
}

// ---------------- waktu (WIB, UTC+7) ----------------

pub const WIB_OFFSET_MS: i64 = 7 * 3600 * 1000;
pub const DAY_MS: i64 = 86_400_000;
pub const WEEK_MS: i64 = 7 * DAY_MS;

const BULAN: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "Mei", "Jun", "Jul", "Agu", "Sep", "Okt", "Nov", "Des"];
const HARI: [&str; 7] = ["Senin", "Selasa", "Rabu", "Kamis", "Jumat", "Sabtu", "Minggu"];

/// (tahun, bulan 1-12, tanggal) dari jumlah hari sejak 1970-01-01 (algoritma Howard Hinnant).
pub fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

pub fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let m = m as i64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

pub struct Wib {
    pub y: i64,
    pub mo: u32,
    pub d: u32,
    pub h: u32,
    pub mi: u32,
    /// 0 = Senin
    pub wd: u32,
}
pub fn wib(ms: i64) -> Wib {
    let l = ms + WIB_OFFSET_MS;
    let days = l.div_euclid(DAY_MS);
    let rem = l.rem_euclid(DAY_MS);
    let (y, mo, d) = civil_from_days(days);
    // 1970-01-01 = Kamis (indeks 3 kalau Senin = 0)
    let wd = ((days + 3).rem_euclid(7)) as u32;
    Wib { y, mo, d, h: (rem / 3_600_000) as u32, mi: ((rem / 60_000) % 60) as u32, wd }
}

/// "13 Des 2026 · 16.51 WIB"
pub fn fmt_datetime(ms: i64) -> String {
    if ms <= 0 {
        return "-".into();
    }
    let w = wib(ms);
    format!("{:02} {} {} · {:02}.{:02} WIB", w.d, BULAN[(w.mo - 1) as usize], w.y, w.h, w.mi)
}
pub fn fmt_date(ms: i64) -> String {
    if ms <= 0 {
        return "-".into();
    }
    let w = wib(ms);
    format!("{} {} {}", w.d, BULAN[(w.mo - 1) as usize], w.y)
}
pub fn fmt_day(ms: i64) -> String {
    if ms <= 0 {
        return "-".into();
    }
    let w = wib(ms);
    format!("{}, {}", HARI[w.wd as usize], fmt_date(ms))
}
/// "7–13 Des 2026" atau "29 Nov – 5 Des 2026"
pub fn fmt_range(start_ms: i64, end_ms: i64) -> String {
    let a = wib(start_ms);
    let b = wib(end_ms);
    if a.y == b.y && a.mo == b.mo {
        format!("{}–{} {} {}", a.d, b.d, BULAN[(b.mo - 1) as usize], b.y)
    } else if a.y == b.y {
        format!("{} {} – {} {} {}", a.d, BULAN[(a.mo - 1) as usize], b.d, BULAN[(b.mo - 1) as usize], b.y)
    } else {
        format!("{} – {}", fmt_date(start_ms), fmt_date(end_ms))
    }
}
/// Nilai untuk `<input type="datetime-local">` dalam WIB.
pub fn to_local_input(ms: i64) -> String {
    if ms <= 0 {
        return String::new();
    }
    let w = wib(ms);
    format!("{:04}-{:02}-{:02}T{:02}:{:02}", w.y, w.mo, w.d, w.h, w.mi)
}
/// Kebalikan `to_local_input` (input dianggap WIB). Mengembalikan milidetik UTC.
pub fn from_local_input(s: &str) -> Option<i64> {
    let s = s.trim();
    if s.len() < 16 {
        return None;
    }
    let y: i64 = s.get(0..4)?.parse().ok()?;
    let mo: u32 = s.get(5..7)?.parse().ok()?;
    let d: u32 = s.get(8..10)?.parse().ok()?;
    let h: i64 = s.get(11..13)?.parse().ok()?;
    let mi: i64 = s.get(14..16)?.parse().ok()?;
    if !(2000..=2200).contains(&y) || !(1..=12).contains(&mo) || !(1..=31).contains(&d) || h > 23 || mi > 59 {
        return None;
    }
    Some(days_from_civil(y, mo, d) * DAY_MS + h * 3_600_000 + mi * 60_000 - WIB_OFFSET_MS)
}

/// Awal minggu (Senin 00.00 WIB) dalam milidetik UTC.
pub fn week_start(ms: i64) -> i64 {
    let l = ms + WIB_OFFSET_MS;
    let days = l.div_euclid(DAY_MS);
    let wd = (days + 3).rem_euclid(7);
    (days - wd) * DAY_MS - WIB_OFFSET_MS
}

pub fn time_ago(now_ms: i64, ms: i64) -> String {
    if ms <= 0 {
        return "belum ada".into();
    }
    let s = ((now_ms - ms) / 1000).max(0);
    if s < 60 {
        "baru saja".into()
    } else if s < 3600 {
        format!("{} menit lalu", s / 60)
    } else if s < 86400 {
        format!("{} jam lalu", s / 3600)
    } else {
        format!("{} hari lalu", s / 86400)
    }
}

pub fn pct(a: f64, b: f64) -> String {
    if b <= 0.0 {
        return "-".into();
    }
    format!("{}%", ((a / b) * 100.0).round() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn js_semantics() {
        assert_eq!(int(Some(&json!("12"))), 12);
        assert_eq!(int(Some(&json!(null))), 0);
        assert_eq!(int_or(Some(&json!("abc")), 7), 7);
        assert_eq!(int(Some(&json!(3.9))), 3);
        assert_eq!(int(Some(&json!(-3.1))), -4);
        assert_eq!(str_max(Some(&json!(12)), 10), "12");
        assert_eq!(fmt_num(1.5), "1.5");
        assert_eq!(fmt_num(2.0), "2");
    }

    #[test]
    fn colors_and_escape() {
        assert_eq!(hex_color(Some(&json!("ff0000"))), "#ff0000");
        assert_eq!(hex_color(Some(&json!("red;background:url(x)"))), "");
        assert_eq!(safe_color("#12"), None);
        assert_eq!(esc("<a href='x'>\"&"), "&lt;a href=&#39;x&#39;&gt;&quot;&amp;");
    }

    #[test]
    fn urls() {
        assert_eq!(urldec("a+b%20c%2"), "a b c%2");
        assert_eq!(urlenc("a b/ü"), "a%20b%2F%C3%BC");
        let p = Params::parse("?mode=liga&q=x%26y&w=3");
        assert_eq!(p.get("q"), Some("x&y"));
        assert_eq!(p.int("w"), 3);
        assert_eq!(urldec("%"), "%");
        assert_eq!(urldec("%4"), "%4");
    }

    #[test]
    fn time() {
        // 2026-12-13 09:51:00 UTC = 16.51 WIB, hari Minggu
        let ms = 1_797_155_460_000;
        let w = wib(ms);
        assert_eq!((w.y, w.mo, w.d, w.h, w.mi, w.wd), (2026, 12, 13, 16, 51, 6));
        let ws = week_start(ms);
        let s = wib(ws);
        assert_eq!((s.d, s.h, s.wd), (7, 0, 0));
        assert_eq!(from_local_input(&to_local_input(ms)), Some(ms - 0));
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(fmt_range(ws, ws + 6 * DAY_MS), "7–13 Des 2026");
    }
}
