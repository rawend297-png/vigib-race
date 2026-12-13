//! Render HTML di server (SSR). Aturan keamanan:
//! - SEMUA teks dinamis lewat `esc()`; atribut selalu memakai tanda kutip ganda.
//! - Tidak ada `<script>` inline / event handler inline (CSP `script-src 'self'`).
//! - URL dibangun dari bagian yang sudah divalidasi + `urlenc()`.
//! - Atribut `style` hanya berisi angka atau warna hex yang sudah divalidasi.

pub mod admin;
pub mod public;

use crate::model::Dataset;
use crate::util::{esc, urlenc, Params};

pub const ROBLOX_GAME_URL: &str = "https://www.roblox.com/games/133594188290114";
pub const ASSET_VER: &str = "5";

pub const MODE_INFO: [(&str, &str, &str, &str); 3] =
    [("liga", "LIGA", "Race Liga", "trophy"), ("normal", "NORMAL", "Race Normal", "flag"), ("team", "TEAM", "Race Team", "users")];

pub fn mode_label(m: &str) -> &'static str {
    MODE_INFO.iter().find(|x| x.0 == m).map(|x| x.1).unwrap_or("SEMUA")
}
pub fn mode_long(m: &str) -> &'static str {
    MODE_INFO.iter().find(|x| x.0 == m).map(|x| x.2).unwrap_or("Semua Mode")
}
pub fn mode_icon(m: &str) -> &'static str {
    MODE_INFO.iter().find(|x| x.0 == m).map(|x| x.3).unwrap_or("layers")
}

pub fn icon_path(n: &str) -> &'static str {
    match n {
        "trophy" => r#"<path d="M6 9H4.5a2.5 2.5 0 0 1 0-5H6"/><path d="M18 9h1.5a2.5 2.5 0 0 0 0-5H18"/><path d="M4 22h16"/><path d="M10 14.66V17c0 .55-.47.98-.97 1.21C7.85 18.75 7 20.24 7 22"/><path d="M14 14.66V17c0 .55.47.98.97 1.21C16.15 18.75 17 20.24 17 22"/><path d="M18 2H6v7a6 6 0 0 0 12 0V2Z"/>"#,
        "flag" => r#"<path d="M4 15s1-1 4-1 5 2 8 2 4-1 4-1V3s-1 1-4 1-5-2-8-2-4 1-4 1z"/><line x1="4" x2="4" y1="22" y2="15"/>"#,
        "users" => r#"<path d="M16 21v-2a4 4 0 0 0-4-4H6a4 4 0 0 0-4 4v2"/><circle cx="9" cy="7" r="4"/><path d="M22 21v-2a4 4 0 0 0-3-3.87"/><path d="M16 3.13a4 4 0 0 1 0 7.75"/>"#,
        "user" => r#"<path d="M19 21v-2a4 4 0 0 0-4-4H9a4 4 0 0 0-4 4v2"/><circle cx="12" cy="7" r="4"/>"#,
        "book" => r#"<path d="M2 3h6a4 4 0 0 1 4 4v14a3 3 0 0 0-3-3H2z"/><path d="M22 3h-6a4 4 0 0 0-4 4v14a3 3 0 0 1 3-3h7z"/>"#,
        "game" => r#"<line x1="6" x2="10" y1="11" y2="11"/><line x1="8" x2="8" y1="9" y2="13"/><line x1="15" x2="15.01" y1="12" y2="12"/><line x1="18" x2="18.01" y1="10" y2="10"/><path d="M17.32 5H6.68a4 4 0 0 0-3.978 3.59c-.006.052-.01.101-.017.152C2.604 9.416 2 14.456 2 16a3 3 0 0 0 3 3c1 0 1.5-.5 2-1l1.414-1.414A2 2 0 0 1 9.828 16h4.344a2 2 0 0 1 1.414.586L17 18c.5.5 1 1 2 1a3 3 0 0 0 3-3c0-1.545-.604-6.584-.685-7.258-.007-.05-.011-.1-.017-.151A4 4 0 0 0 17.32 5z"/>"#,
        "crown" => r#"<path d="m2 4 3 12h14l3-12-6 7-4-7-4 7-6-7zm3 16h14"/>"#,
        "bookmark" => r#"<path d="M4 19.5v-15A2.5 2.5 0 0 1 6.5 2H20v20H6.5a2.5 2.5 0 0 1 0-5H20"/><polyline points="10 2 10 10 13 7 16 10 16 2"/>"#,
        "refresh" => r#"<path d="M3 12a9 9 0 0 1 9-9 9.75 9.75 0 0 1 6.74 2.74L21 8"/><path d="M21 3v5h-5"/><path d="M21 12a9 9 0 0 1-9 9 9.75 9.75 0 0 1-6.74-2.74L3 16"/><path d="M8 16H3v5"/>"#,
        "search" => r#"<circle cx="11" cy="11" r="8"/><path d="m21 21-4.3-4.3"/>"#,
        "up" => r#"<path d="m5 12 7-7 7 7"/><path d="M12 19V5"/>"#,
        "down" => r#"<path d="M12 5v14"/><path d="m19 12-7 7-7-7"/>"#,
        "calendar" => r#"<rect width="18" height="18" x="3" y="4" rx="2" ry="2"/><line x1="16" x2="16" y1="2" y2="6"/><line x1="8" x2="8" y1="2" y2="6"/><line x1="3" x2="21" y1="10" y2="10"/>"#,
        "sparkles" => r#"<path d="m12 3-1.9 5.8a2 2 0 0 1-1.3 1.3L3 12l5.8 1.9a2 2 0 0 1 1.3 1.3L12 21l1.9-5.8a2 2 0 0 1 1.3-1.3L21 12l-5.8-1.9a2 2 0 0 1-1.3-1.3Z"/>"#,
        "xls" => r#"<path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z"/><path d="M14 2v4a2 2 0 0 0 2 2h4"/><path d="m8 13 4 4"/><path d="m12 13-4 4"/>"#,
        "alert" => r#"<path d="m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3Z"/><line x1="12" x2="12" y1="9" y2="13"/><line x1="12" x2="12.01" y1="17" y2="17"/>"#,
        "map" => r#"<path d="M14.106 5.553a2 2 0 0 0 1.788 0l3.659-1.83A1 1 0 0 1 21 4.619v12.764a1 1 0 0 1-.553.894l-4.553 2.277a2 2 0 0 1-1.788 0l-4.212-2.106a2 2 0 0 0-1.788 0l-3.659 1.83A1 1 0 0 1 3 19.381V6.618a1 1 0 0 1 .553-.894l4.553-2.277a2 2 0 0 1 1.788 0z"/><path d="M15 5.764v15"/><path d="M9 3.236v15"/>"#,
        "chart" => r#"<path d="M3 3v16a2 2 0 0 0 2 2h16"/><path d="M18 17V9"/><path d="M13 17V5"/><path d="M8 17v-3"/>"#,
        "left" => r#"<path d="m15 18-6-6 6-6"/>"#,
        "right" => r#"<path d="m9 18 6-6-6-6"/>"#,
        "layers" => r#"<path d="m12.83 2.18a2 2 0 0 0-1.66 0L2.6 6.08a1 1 0 0 0 0 1.83l8.58 3.91a2 2 0 0 0 1.66 0l8.58-3.9a1 1 0 0 0 0-1.83Z"/><path d="m22 17.65-9.17 4.16a2 2 0 0 1-1.66 0L2 17.65"/><path d="m22 12.65-9.17 4.16a2 2 0 0 1-1.66 0L2 12.65"/>"#,
        "medal" => r#"<path d="M7.21 15 2.66 7.14a2 2 0 0 1 .13-2.2L4.4 2.8A2 2 0 0 1 6 2h12a2 2 0 0 1 1.6.8l1.6 2.14a2 2 0 0 1 .14 2.2L16.79 15"/><path d="M11 12 5.12 2.2"/><path d="m13 12 5.88-9.8"/><path d="M8 7h8"/><circle cx="12" cy="17" r="5"/><path d="M12 18v-2h-.5"/>"#,
        "target" => r#"<circle cx="12" cy="12" r="10"/><circle cx="12" cy="12" r="6"/><circle cx="12" cy="12" r="2"/>"#,
        "clock" => r#"<circle cx="12" cy="12" r="10"/><polyline points="12 6 12 12 16 14"/>"#,
        "key" => r#"<path d="m15.5 7.5 2.3 2.3a1 1 0 0 0 1.4 0l2.1-2.1a1 1 0 0 0 0-1.4L19 4"/><path d="m21 2-9.6 9.6"/><circle cx="7.5" cy="15.5" r="5.5"/>"#,
        "home" => r#"<path d="m3 9 9-7 9 7v11a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/><polyline points="9 22 9 12 15 12 15 22"/>"#,
        "out" => r#"<path d="M9 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h4"/><polyline points="16 17 21 12 16 7"/><line x1="21" x2="9" y1="12" y2="12"/>"#,
        "edit" => r#"<path d="M12 20h9"/><path d="M16.5 3.5a2.12 2.12 0 0 1 3 3L7 19l-4 1 1-4Z"/>"#,
        "trash" => r#"<path d="M3 6h18"/><path d="M19 6v14c0 1-1 2-2 2H7c-1 0-2-1-2-2V6"/><path d="M8 6V4c0-1 1-2 2-2h4c1 0 2 1 2 2v2"/>"#,
        "undo" => r#"<path d="M3 7v6h6"/><path d="M21 17a9 9 0 0 0-9-9 9 9 0 0 0-6 2.3L3 13"/>"#,
        "plus" => r#"<path d="M5 12h14"/><path d="M12 5v14"/>"#,
        "list" => r#"<line x1="8" x2="21" y1="6" y2="6"/><line x1="8" x2="21" y1="12" y2="12"/><line x1="8" x2="21" y1="18" y2="18"/><line x1="3" x2="3.01" y1="6" y2="6"/><line x1="3" x2="3.01" y1="12" y2="12"/><line x1="3" x2="3.01" y1="18" y2="18"/>"#,
        "x" => r#"<path d="M18 6 6 18"/><path d="m6 6 12 12"/>"#,
        "shield" => r#"<path d="M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1z"/>"#,
        _ => "",
    }
}
pub fn ico(n: &str) -> String {
    format!(r#"<svg class="ico" viewBox="0 0 24 24" aria-hidden="true">{}</svg>"#, icon_path(n))
}
pub fn ico_c(n: &str, cls: &str) -> String {
    format!(r#"<svg class="ico {}" viewBox="0 0 24 24" aria-hidden="true">{}</svg>"#, esc(cls), icon_path(n))
}

/// Latar ÆVORA (dulu dibuat oleh aevora.js) — sekarang dirender server, animasi lewat CSS.
pub fn sky(seed: u64) -> String {
    // PRNG kecil (xorshift) supaya tidak butuh crate rand; tidak dipakai untuk keamanan.
    let mut x = seed | 1;
    let mut rnd = move || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        (x % 10_000) as f64 / 10_000.0
    };
    let awan = |id: &str, freq: &str, oct: u32, s: u32, matrix: &str, mask: &str| {
        format!(
            r##"<svg class="awan {id}" viewBox="0 0 1600 1000" preserveAspectRatio="xMidYMid slice" aria-hidden="true"><defs><filter id="f-{id}" x="0" y="0" width="100%" height="100%" color-interpolation-filters="sRGB"><feTurbulence type="fractalNoise" baseFrequency="{freq}" numOctaves="{oct}" seed="{s}" result="n"/><feColorMatrix in="n" type="matrix" values="{matrix}"/></filter>{mask}</defs><rect width="1600" height="1000" filter="url(#f-{id})"{m}/></svg>"##,
            m = if mask.is_empty() { String::new() } else { format!(r##" mask="url(#m-{id})""##) }
        )
    };
    let m1 = "0 0 0 0 0.36  0 0 0 0 0.22  0 0 0 0 0.09  2.8 0 0 0 -1.05";
    let m1b = "0 0 0 0 1.0  0 0 0 0 0.74  0 0 0 0 0.36  4.2 0 0 0 -2.45";
    let m2 = "0 0 0 0 1.0  0 0 0 0 0.93  0 0 0 0 0.80  3.4 0 0 0 -1.35";
    let mask2 = r##"<linearGradient id="g-lapis2" x1="0" x2="1" y1="0" y2="0"><stop offset="0" stop-color="#fff"/><stop offset="0.2" stop-color="#bbb"/><stop offset="0.36" stop-color="#000"/><stop offset="0.64" stop-color="#000"/><stop offset="0.8" stop-color="#bbb"/><stop offset="1" stop-color="#fff"/></linearGradient><mask id="m-lapis2"><rect width="1600" height="1000" fill="url(#g-lapis2)"/></mask>"##;
    let mut detik = String::new();
    for i in 0..120 {
        let a = i as f64 / 120.0 * std::f64::consts::TAU;
        let p = if i % 10 == 0 { 16.0 } else if i % 5 == 0 { 10.0 } else { 5.0 };
        let (r1, r2) = (452.0, 452.0 + p);
        detik.push_str(&format!(r#"<line x1="{:.1}" y1="{:.1}" x2="{:.1}" y2="{:.1}"/>"#, 500.0 + a.cos() * r1, 500.0 + a.sin() * r1, 500.0 + a.cos() * r2, 500.0 + a.sin() * r2));
    }
    let mut serpih = String::new();
    for _ in 0..46 {
        let a = rnd() * std::f64::consts::TAU;
        let r = 250.0 + rnd() * 260.0;
        let p = 4.0 + rnd() * 10.0;
        serpih.push_str(&format!(
            r#"<line x1="{:.1}" y1="{:.1}" x2="{:.1}" y2="{:.1}" stroke-opacity="{:.2}"/>"#,
            500.0 + a.cos() * r,
            500.0 + a.sin() * r,
            500.0 + a.cos() * (r + p),
            500.0 + a.sin() * (r + p),
            0.35 + rnd() * 0.55
        ));
    }
    let mut bara = String::new();
    for i in 0..22 {
        let s = 2.0 + rnd() * 3.0;
        bara.push_str(&format!(
            r#"<span class="bara{}" style="left:{:.1}%;width:{:.1}px;height:{:.1}px;animation-duration:{:.1}s;animation-delay:-{:.1}s;--dx:{:.0}px"></span>"#,
            if i >= 12 { " hm" } else { "" },
            rnd() * 100.0,
            s,
            s,
            14.0 + rnd() * 18.0,
            rnd() * 30.0,
            rnd() * 120.0 - 60.0
        ));
    }
    format!(
        r##"<div class="aev-sky" aria-hidden="true">{}{}{}<div class="cincin"><svg viewBox="0 0 1000 1000" aria-hidden="true" fill="none" stroke="#e8be5c" stroke-linecap="round"><circle cx="500" cy="500" r="490" stroke-opacity=".28" stroke-width="1"/><circle cx="500" cy="500" r="430" stroke-opacity=".55" stroke-width="1.2"/><circle cx="500" cy="500" r="330" stroke-opacity=".22" stroke-width="1"/><g class="putar" stroke-opacity=".6" stroke-width="1.4">{detik}</g><g class="putarBalik" stroke-width="2">{serpih}</g></svg></div><div class="vignette"></div>{bara}</div>"##,
        awan("lapis1", "0.0055 0.0095", 6, 7, m1, ""),
        awan("lapis1b", "0.0055 0.0095", 6, 7, m1b, ""),
        awan("lapis2", "0.0048 0.0085", 6, 23, m2, mask2),
    )
}

pub struct Head<'a> {
    pub title: &'a str,
    pub admin: bool,
    pub description: &'a str,
    /// tanda tangan data untuk auto-refresh di client ("" = tidak live)
    pub live_sig: String,
}

/// Dokumen HTML lengkap. `app` = isi #app.
pub fn document(h: &Head, app: &str, seed: u64) -> String {
    let css = if h.admin {
        format!(
            r#"<link rel="stylesheet" href="/assets/admin.css?v={v}"><link rel="stylesheet" href="/aevora.css?v={v}"><link rel="stylesheet" href="/assets/extra.css?v={v}">"#,
            v = ASSET_VER
        )
    } else {
        format!(
            r#"<link rel="stylesheet" href="/assets/base.css?v={v}"><link rel="stylesheet" href="/aevora.css?v={v}"><link rel="stylesheet" href="/assets/extra.css?v={v}">"#,
            v = ASSET_VER
        )
    };
    format!(
        r##"<!DOCTYPE html>
<html lang="id">
<head>
<meta charset="UTF-8">
<meta name="viewport" content="width=device-width, initial-scale=1.0">
<title>{title}</title>
<meta name="description" content="{desc}">
{robots}<meta name="theme-color" content="#070605">
<link rel="icon" type="image/png" href="/favicon-aevora.png">
<link rel="preconnect" href="https://fonts.googleapis.com">
<link rel="preconnect" href="https://fonts.gstatic.com" crossorigin>
<link href="https://fonts.googleapis.com/css2?family=Montserrat:wght@400;500;600;700;800&amp;family=Cinzel:wght@600;700;800;900&amp;display=swap" rel="stylesheet">
{css}
<script type="module" src="/app/boot.js?v={v}"></script>
</head>
<body{live}>
<a class="skip" href="#app">Lewati ke konten</a>
{sky}
<div class="watermark"></div>
<canvas id="confetti" aria-hidden="true"></canvas>
<div class="loading-bar" id="lbar"></div>
<div id="toast" role="status" aria-live="polite"></div>
<div class="wrap" id="app" tabindex="-1">
{app}
</div>
</body>
</html>"##,
        title = esc(h.title),
        desc = esc(h.description),
        robots = if h.admin { "<meta name=\"robots\" content=\"noindex, nofollow\">\n" } else { "" },
        css = css,
        v = ASSET_VER,
        live = if h.live_sig.is_empty() { String::new() } else { format!(r#" data-live="{}""#, esc(&h.live_sig)) },
        sky = sky(seed),
        app = app
    )
}

/// Status query (filter) halaman publik. Semua nilai divalidasi ketat.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Q {
    pub mode: String,
    pub w: i64,
    pub q: String,
    pub sort: String,
    pub order: String,
    pub map: String,
}
pub const SORT_KEYS: [&str; 10] = ["default", "points", "wins", "podiums", "finishes", "sessions", "winrate", "finishrate", "avgrank", "name"];

impl Q {
    pub fn parse(p: &Params, allow_all: bool, default_mode: &str) -> Q {
        let mode = p.get("mode").unwrap_or("");
        let mode = if crate::data::is_mode(mode) || (allow_all && mode == "semua") { mode.to_string() } else { default_mode.to_string() };
        let sort = p.get("sort").unwrap_or("default");
        let order = p.get("order").unwrap_or("desc");
        Q {
            mode,
            w: p.int("w").clamp(0, 100_000),
            q: p.str("q", 64),
            sort: if SORT_KEYS.contains(&sort) { sort.into() } else { "default".into() },
            order: if order == "asc" { "asc".into() } else { "desc".into() },
            map: p.str("map", crate::data::MAX_MAP_LEN),
        }
    }
    /// URL ke `path` dengan state ini (nilai default tidak ditulis).
    pub fn href(&self, path: &str) -> String {
        let mut parts = vec![];
        if !self.mode.is_empty() {
            parts.push(format!("mode={}", urlenc(&self.mode)));
        }
        if self.w > 0 {
            parts.push(format!("w={}", self.w));
        }
        if !self.map.is_empty() {
            parts.push(format!("map={}", urlenc(&self.map)));
        }
        if !self.q.is_empty() {
            parts.push(format!("q={}", urlenc(&self.q)));
        }
        if self.sort != "default" && !self.sort.is_empty() {
            parts.push(format!("sort={}", urlenc(&self.sort)));
        }
        if self.order == "asc" {
            parts.push("order=asc".into());
        }
        if parts.is_empty() {
            path.to_string()
        } else {
            format!("{}?{}", path, parts.join("&"))
        }
    }
    pub fn with(&self, f: impl FnOnce(&mut Q)) -> Q {
        let mut q = self.clone();
        f(&mut q);
        q
    }
}

pub fn avatar(ds: &Dataset, uid: i64, name: &str, size: u32, big: bool) -> String {
    let inner = match ds.avatar(uid) {
        Some(src) => format!(r#"<img src="{}" alt="" loading="lazy" decoding="async" referrerpolicy="no-referrer">"#, esc(src)),
        None => esc(&name.chars().take(2).collect::<String>().to_uppercase()),
    };
    format!(r#"<div class="av{}" style="width:{size}px;height:{size}px">{inner}</div>"#, if big { " big" } else { "" })
}

pub fn rank_badge(r: usize) -> String {
    if r <= 3 {
        format!(r#"<span class="rank r{r}">{r}</span>"#)
    } else {
        format!(r#"<span class="rank rn">#{r}</span>"#)
    }
}
pub fn medal(rank: i64) -> String {
    match rank {
        1 => "🥇".into(),
        2 => "🥈".into(),
        3 => "🥉".into(),
        r => format!(r#"<span class="muted" style="font-size:12px;font-weight:700">#{}</span>"#, r),
    }
}
pub fn stat(label: &str, value: &str, sub: &str, icon: &str, cls: &str) -> String {
    format!(
        r#"<div class="panel stat"><div><div class="k">{}</div><div class="v cinzel">{}</div><div class="s {}">{}</div></div><div class="badge">{}</div></div>"#,
        esc(label),
        esc(value),
        esc(cls),
        esc(sub),
        ico(icon)
    )
}
pub fn empty(text: &str) -> String {
    format!(r#"<div class="empty"><img src="/logo-aevora.png" alt="" width="80" height="80"><p>{}</p></div>"#, esc(text))
}

pub fn fmt_pts(x: f64) -> String {
    crate::util::fmt_num(x)
}
