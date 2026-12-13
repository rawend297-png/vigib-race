//! Opsional: tulis data.json yang sudah dibersihkan langsung ke GitHub (butuh secret GITHUB_TOKEN,
//! fine-grained, hanya repo ini, izin Contents: Read and write).

use crate::js::{b64, unb64};
use aevora_core::data::{normalize_data, purge_data, Overlay};
use serde_json::json;
use worker::wasm_bindgen::JsValue;
use worker::{Env, Fetch, Headers, Method, Request, RequestInit};

fn valid_repo(r: &str) -> bool {
    let mut it = r.split('/');
    let ok = |s: &str| !s.is_empty() && s.len() <= 100 && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')) && s != "." && s != "..";
    matches!((it.next(), it.next(), it.next()), (Some(a), Some(b), None) if ok(a) && ok(b))
}
fn valid_branch(b: &str) -> bool {
    !b.is_empty() && b.len() <= 100 && b.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '/')) && !b.contains("..")
}

pub fn enabled(env: &Env) -> bool {
    env.secret("GITHUB_TOKEN").map(|s| !s.to_string().is_empty()).unwrap_or(false)
}

fn headers(token: &str) -> worker::Result<Headers> {
    let h = Headers::new();
    h.set("authorization", &format!("Bearer {token}"))?;
    h.set("accept", "application/vnd.github+json")?;
    h.set("x-github-api-version", "2022-11-28")?;
    h.set("user-agent", "aevora-race-worker-rs")?;
    h.set("content-type", "application/json")?;
    Ok(h)
}

/// Mengembalikan (ok, pesan). Gagal di sini tidak membatalkan hapus.
pub async fn commit_purge(env: &Env, ov: &Overlay, user: &str, now: i64) -> (bool, String) {
    let Ok(token) = env.secret("GITHUB_TOKEN").map(|s| s.to_string()) else { return (true, "off".into()) };
    if token.is_empty() {
        return (true, "off".into());
    }
    let repo = env.var("GITHUB_REPO").map(|v| v.to_string()).unwrap_or_else(|_| "rawend297-png/vigib-race".into());
    let branch = env.var("GITHUB_BRANCH").map(|v| v.to_string()).unwrap_or_else(|_| "main".into());
    if !valid_repo(&repo) || !valid_branch(&branch) {
        return (false, "GITHUB_REPO / GITHUB_BRANCH tidak valid".into());
    }
    let url = format!("https://api.github.com/repos/{repo}/contents/data.json");
    let user: String = user.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').take(20).collect();
    for attempt in 1..=3u32 {
        let Ok(h) = headers(&token) else { return (false, "header".into()) };
        let mut init = RequestInit::new();
        init.with_method(Method::Get).with_headers(h);
        let get_url = format!("{url}?ref={}", aevora_core::util::urlenc(&branch));
        let Ok(req) = Request::new_with_init(&get_url, &init) else { return (false, "request".into()) };
        let mut g = match Fetch::Request(req).send().await {
            Ok(r) => r,
            Err(_) => return (false, "GitHub tidak bisa dihubungi".into()),
        };
        if g.status_code() == 404 {
            return (true, "ok".into());
        }
        if g.status_code() != 200 {
            return (false, format!("GitHub {} saat membaca data.json", g.status_code()));
        }
        let Ok(meta) = g.json::<serde_json::Value>().await else { return (false, "data.json di GitHub tidak bisa dibaca".into()) };
        let content: String = meta["content"].as_str().unwrap_or("").chars().filter(|c| !c.is_whitespace()).collect();
        let sha = meta["sha"].as_str().unwrap_or("").to_string();
        let Some(raw) = unb64(&content) else { return (false, "data.json di GitHub tidak bisa dibaca".into()) };
        let Ok(mut d) = serde_json::from_slice::<serde_json::Value>(&raw) else { return (false, "data.json di GitHub tidak bisa dibaca".into()) };
        normalize_data(&mut d);
        let changed = purge_data(&mut d, ov);
        if changed.is_empty() {
            return (true, "ok".into());
        }
        for m in &changed {
            d["modes"][*m]["updatedAt"] = json!(now);
        }
        d["updatedAt"] = json!(now);
        let body = json!({
            "message": format!("Admin {user}: hapus permanen sesi ({})", changed.join(", ")),
            "content": b64(&serde_json::to_vec(&d).unwrap_or_default()),
            "sha": sha,
            "branch": branch,
        });
        let Ok(h) = headers(&token) else { return (false, "header".into()) };
        let mut init = RequestInit::new();
        init.with_method(Method::Put).with_headers(h).with_body(Some(JsValue::from_str(&body.to_string())));
        let Ok(req) = Request::new_with_init(&url, &init) else { return (false, "request".into()) };
        let p = match Fetch::Request(req).send().await {
            Ok(r) => r,
            Err(_) => return (false, "GitHub tidak bisa dihubungi".into()),
        };
        let st = p.status_code();
        if (200..300).contains(&st) {
            return (true, "ok".into());
        }
        if st != 409 && st != 422 {
            return (false, format!("GitHub {st} saat menyimpan data.json"));
        }
        worker::Delay::from(std::time::Duration::from_millis(800 * attempt as u64)).await;
    }
    (false, "bentrok saat menyimpan data.json, coba lagi".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn repo_validation() {
        assert!(valid_repo("rawend297-png/vigib-race"));
        assert!(!valid_repo("a/b/c"));
        assert!(!valid_repo("../x"));
        assert!(!valid_repo("a/b?x=1"));
        assert!(valid_branch("main"));
        assert!(!valid_branch("a/../b"));
    }
}
