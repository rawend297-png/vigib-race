//! AEVORA Race — Cloudflare Pages advanced mode (`_worker.js`), ditulis 100% Rust.
//!
//! Binding Cloudflare Pages:
//!   KV namespace : RACE_KV
//!   Secret opsional : GITHUB_TOKEN (Contents: Read and write, hanya repo ini),
//!                     SETUP_CODE (hanya untuk setup awal super admin)
//!   Variabel opsional : GITHUB_REPO, GITHUB_BRANCH, PBKDF2_ITER (10000..100000, default 10000)
//!
//! Kompatibilitas: kunci KV (acct:*, overlay, log, gate:config, setup:done) dan format data.json
//! tidak berubah. Endpoint untuk server Roblox tetap: GET /api/data, GET /api/reserved, GET /api/health.

mod admin;
mod auth;
mod github;
mod http;
mod js;
mod public;
mod store;

use http::{html, json, json_err, Kind};
use worker::*;

pub fn now() -> i64 {
    Date::now().as_millis() as i64
}

/// Pengecekan alamat lama (vigib-race.pages.dev → aevora-race.pages.dev), disimpan 5 menit per isolate.
static NEW_SITE: std::sync::Mutex<(i64, bool)> = std::sync::Mutex::new((0, false));
async fn new_site_alive() -> bool {
    let t = now();
    if let Ok(g) = NEW_SITE.lock() {
        if t - g.0 < 5 * 60 * 1000 {
            return g.1;
        }
    }
    let ok = async {
        let mut r = Fetch::Url(Url::parse("https://aevora-race.pages.dev/api/health").ok()?).send().await.ok()?;
        let v: serde_json::Value = r.json().await.ok()?;
        Some(r.status_code() == 200 && v["ok"] == true)
    }
    .await
    .unwrap_or(false);
    if let Ok(mut g) = NEW_SITE.lock() {
        *g = (t, ok);
    }
    ok
}

#[event(fetch)]
async fn fetch(req: Request, env: Env, ctx: Context) -> Result<Response> {
    let url = match req.url() {
        Ok(u) => u,
        Err(_) => return json_err(400, "URL tidak valid"),
    };
    let path = url.path().to_string();
    if url.host_str() == Some("vigib-race.pages.dev") && !path.starts_with("/api/") && new_site_alive().await {
        let mut target = format!("https://aevora-race.pages.dev{}", path);
        if let Some(q) = url.query() {
            target.push('?');
            target.push_str(q);
        }
        let h = http::base_headers(Kind::Asset);
        h.set("location", &target)?;
        return Ok(Response::empty()?.with_status(301).with_headers(h));
    }
    let res = route(req, &env, &ctx, &url).await;
    match res {
        Ok(r) => Ok(r),
        Err(e) => {
            // detail hanya ke log Cloudflare, tidak pernah ke pengunjung
            console_error!("error {}: {:?}", path, e);
            if path.starts_with("/api/") {
                json_err(500, "Kesalahan server")
            } else {
                html(500, error_page("Terjadi kesalahan di server. Coba lagi sebentar."), Kind::Admin)
            }
        }
    }
}

pub fn error_page(msg: &str) -> String {
    let h = aevora_core::render::Head { title: "Kesalahan · AEVORA Race", admin: true, description: "", live_sig: String::new() };
    aevora_core::render::document(
        &h,
        &format!(r#"<div class="panel login"><img src="/logo-aevora.png" alt="" width="84" height="84"><p>{}</p><a class="btn gold" href="/">Kembali</a></div>"#, aevora_core::util::esc(msg)),
        1,
    )
}

async fn route(req: Request, env: &Env, ctx: &Context, url: &Url) -> Result<Response> {
    let path = url.path();
    let method = req.method();
    if path.starts_with("/api/") {
        return api(req, env, url).await;
    }
    if path == "/admin" || path.starts_with("/admin/") {
        return admin::handle(req, env, ctx, url).await;
    }
    if method != Method::Get && method != Method::Head {
        let h = http::base_headers(Kind::Api);
        h.set("allow", "GET, HEAD")?;
        return Ok(Response::error("Method Not Allowed", 405)?.with_headers(h));
    }
    match path {
        "/index.html" => return http::redirect("/", Kind::Page, &[]),
        "/admin.html" => return http::redirect("/admin", Kind::Page, &[]),
        "/robots.txt" => return http::bytes(200, b"User-agent: *\nDisallow: /admin\nDisallow: /api/\nDisallow: /export.xlsx\n".to_vec(), "text/plain; charset=utf-8", &[("cache-control", "public, max-age=86400")], Kind::Asset),
        _ => {}
    }
    if let Some(r) = static_asset(env, url).await? {
        return Ok(r);
    }
    public::handle(env, url).await
}

/// Hanya file yang ada di daftar ini yang boleh dilayani dari repo (source Rust, Cargo.toml,
/// workflow, dsb. TIDAK pernah ikut terbuka walaupun ada di output Pages).
fn asset_type(path: &str) -> Option<(&'static str, &'static str)> {
    const IMG: &str = "public, max-age=86400";
    const CSS: &str = "public, max-age=3600";
    Some(match path {
        "/aevora.css" | "/assets/base.css" | "/assets/admin.css" | "/assets/extra.css" => ("text/css; charset=utf-8", CSS),
        "/logo-aevora.png" | "/logo-vg.png" | "/favicon-aevora.png" | "/aevora-papan.png" => ("image/png", IMG),
        "/favicon.ico" => ("image/png", IMG),
        "/data.json" => ("application/json; charset=utf-8", "no-store"),
        p if p.starts_with("/app/") => {
            let name = &p[5..];
            let ok = !name.is_empty() && name.len() <= 64 && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-' || b == b'.') && !name.contains("..");
            if !ok {
                return None;
            }
            if name.ends_with(".js") {
                ("text/javascript; charset=utf-8", "public, max-age=300")
            } else if name.ends_with(".wasm") {
                ("application/wasm", "public, max-age=300")
            } else {
                return None;
            }
        }
        _ => return None,
    })
}

async fn static_asset(env: &Env, url: &Url) -> Result<Option<Response>> {
    let Some((ct, cache)) = asset_type(url.path()) else { return Ok(None) };
    let real = if url.path() == "/favicon.ico" { "/favicon-aevora.png" } else { url.path() };
    let a = env.assets("ASSETS")?;
    let mut r = a.fetch(url.join(real)?.to_string(), None).await?;
    if r.status_code() != 200 {
        return Ok(None);
    }
    let body = r.bytes().await?;
    Ok(Some(http::bytes(200, body, ct, &[("cache-control", cache)], Kind::Asset)?))
}

async fn api(req: Request, env: &Env, url: &Url) -> Result<Response> {
    let p = url.path().trim_end_matches('/');
    if req.method() != Method::Get && req.method() != Method::Head {
        return json_err(405, "Method tidak diizinkan");
    }
    let kv = store::kv(env);
    match p {
        "/api/health" => json(200, &serde_json::json!({ "ok": true, "kv": kv.is_some() })),
        "/api/data" => {
            let mut d = store::static_data(env, url).await;
            if let Some(kv) = &kv {
                aevora_core::data::apply_overlay(&mut d, &store::overlay(kv).await);
            }
            json(200, &d)
        }
        "/api/reserved" => {
            let ov = match &kv {
                Some(kv) => store::overlay(kv).await,
                None => aevora_core::data::Overlay::empty(),
            };
            json(200, &serde_json::json!({ "ok": true, "reserved": aevora_core::data::reserved_numbers(&ov), "purged": aevora_core::data::purged_list(&ov) }))
        }
        _ => json_err(404, "Tidak ditemukan"),
    }
}
