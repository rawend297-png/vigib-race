//! Halaman publik (GET saja).

use crate::http::{self, Kind};
use crate::store;
use aevora_core::data::apply_overlay;
use aevora_core::model::Dataset;
use aevora_core::render::{document, public, Head, Q};
use aevora_core::util::Params;
use worker::{Env, Response, Result, Url};

pub async fn dataset(env: &Env, url: &Url) -> Dataset {
    let mut d = store::static_data(env, url).await;
    if let Some(kv) = store::kv(env) {
        apply_overlay(&mut d, &store::overlay(&kv).await);
    } else {
        apply_overlay(&mut d, &aevora_core::data::Overlay::empty());
    }
    Dataset::from_value(&d)
}

fn page(ds: &Dataset, p: public::Page, status: u16) -> Result<Response> {
    let h = Head { title: &p.title, admin: false, description: &p.description, live_sig: if p.live { public::live_sig(ds) } else { String::new() } };
    http::html(status, document(&h, &p.app, (crate::now() / 60_000) as u64), Kind::Page)
}

fn default_mode(ds: &Dataset) -> &'static str {
    ["liga", "normal", "team"].into_iter().find(|m| !ds.mode(m).sessions.is_empty()).unwrap_or("liga")
}

pub async fn handle(env: &Env, url: &Url) -> Result<Response> {
    let path = url.path();
    let qs = url.query().unwrap_or("");
    if qs.len() > 2048 {
        return http::html(414, crate::error_page("Alamat terlalu panjang."), Kind::Page);
    }
    let params = Params::parse(qs);
    let now = crate::now();
    let ds = dataset(env, url).await;
    let dm = default_mode(&ds);
    let segs: Vec<&str> = path.trim_end_matches('/').split('/').skip(1).collect();
    match segs.as_slice() {
        [] | [""] => page(&ds, public::page_standings(&ds, &Q::parse(&params, false, dm), now), 200),
        ["riwayat"] => page(&ds, public::page_history(&ds, &Q::parse(&params, true, dm), now), 200),
        ["map"] => page(&ds, public::page_maps(&ds, &Q::parse(&params, true, "semua"), now), 200),
        ["pemain"] => page(&ds, public::page_players(&ds, &Q::parse(&params, true, "semua"), now), 200),
        ["pemain", id] => {
            let uid = id.parse::<i64>().ok().filter(|u| *u > 0 && id.len() <= 20);
            match uid.and_then(|u| public::page_profile(&ds, u, now)) {
                Some(p) => page(&ds, p, 200),
                None => page(&ds, public::page_not_found(&ds, now), 404),
            }
        }
        ["sesi", mode, sid] if aevora_core::data::is_mode(mode) && sid.len() <= 24 => match public::page_session(&ds, mode, sid, now) {
            Some(p) => page(&ds, p, 200),
            None => page(&ds, public::page_not_found(&ds, now), 404),
        },
        ["export.xlsx"] => {
            let view = match params.get("view") {
                Some("history") => "history",
                Some("players") => "players",
                _ => "standings",
            };
            let q = Q::parse(&params, true, "semua");
            let bytes = aevora_core::xlsx::build(&aevora_core::xlsx::sheets_for(&ds, view, &q));
            let w = aevora_core::util::wib(now);
            let name = format!(
                "AEVORA_Race_{}_{}{}_{:04}-{:02}-{:02}_{:02}{:02}.xlsx",
                match view {
                    "history" => "Riwayat",
                    "players" => "Pemain",
                    _ => "Klasemen",
                },
                q.mode.to_uppercase(),
                if q.w > 0 { format!("_Minggu{}", q.w) } else { String::new() },
                w.y,
                w.mo,
                w.d,
                w.h,
                w.mi
            );
            // nama file hanya huruf/angka/_/-/. jadi aman di header
            let disp = format!("attachment; filename=\"{}\"", name.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.')).collect::<String>());
            http::bytes(200, bytes, "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", &[("content-disposition", &disp), ("cache-control", "no-store")], Kind::Asset)
        }
        _ => page(&ds, public::page_not_found(&ds, now), 404),
    }
}
