//! Autentikasi panel admin.
//! - Password: PBKDF2-SHA256 (WebCrypto), salt acak 16 byte, iterasi bisa dinaikkan (rehash saat login).
//! - Sesi: token acak 256 bit di cookie `__Host-` (HttpOnly, Secure, SameSite=Strict, Path=/);
//!   di KV hanya disimpan HASH token, jadi bocornya isi KV tidak membuat sesi bisa dibajak.
//! - CSRF: token acak per sesi wajib di setiap POST + cek header Origin/Sec-Fetch-Site.
//! - Kode akses (gerbang) sebelum halaman login, juga di-hash.
//! - Rate limit per IP dan per username.

use crate::js::{pbkdf2, rand_hex, random_bytes, safe_eq, sha256_hex, b64};
use crate::store::{get_json, get_text, put_json, put_text};
use aevora_core::util::int;
use serde_json::{json, Value};
use worker::{Env, KvStore, Request, Result};

pub const SUPER_USERNAME: &str = "Hanrietsuki";
pub const SESSION_TTL: u64 = 60 * 60 * 12;
pub const GATE_TTL: u64 = 60 * 60 * 24 * 7;
pub const LOGIN_MAX_FAIL: i64 = 10;
pub const USER_MAX_FAIL: i64 = 30;
pub const RL_WINDOW: u64 = 900;
pub const COOKIE_S: &str = "__Host-aev_s";
pub const COOKIE_G: &str = "__Host-aev_g";
const DUMMY_SALT: &str = "AAAAAAAAAAAAAAAAAAAAAA==";

/// Iterasi yang diminta eksplisit lewat variabel PBKDF2_ITER (dipakai untuk rehash saat login).
/// Tanpa variabel ini login TIDAK melakukan rehash, supaya tidak pernah melewati batas CPU plan gratis.
pub fn explicit_iter(env: &Env) -> Option<u32> {
    env.var("PBKDF2_ITER").ok().and_then(|v| v.to_string().parse::<u32>().ok()).map(|x| x.clamp(10_000, 100_000))
}

/// Iterasi untuk hash baru. Default 10000 (sama dengan versi lama) karena plan gratis Workers
/// hanya memberi ~10 ms CPU per request; di plan berbayar naikkan lewat PBKDF2_ITER=100000.
pub fn target_iter(env: &Env) -> u32 {
    explicit_iter(env).unwrap_or(10_000)
}

pub fn get_cookie(req: &Request, name: &str) -> Option<String> {
    let c = req.headers().get("cookie").ok()??;
    for part in c.split(';') {
        let Some((k, v)) = part.trim().split_once('=') else { continue };
        if k == name {
            return Some(v.to_string());
        }
    }
    None
}
pub fn valid_token(t: &str) -> bool {
    t.len() == 64 && t.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
pub fn cookie(name: &str, value: &str, max_age: u64) -> String {
    format!("{name}={value}; Path=/; HttpOnly; Secure; SameSite=Strict; Max-Age={max_age}")
}
pub fn clear_cookie(name: &str) -> String {
    cookie(name, "", 0)
}

pub fn valid_username(u: &str) -> bool {
    (3..=20).contains(&u.len()) && u.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}
pub fn user_key(u: &str) -> String {
    format!("acct:{}", u.to_lowercase())
}
/// Aturan password baru. Password lama (8+) tetap bisa dipakai login.
pub fn password_problem(pw: &str, username: &str) -> Option<&'static str> {
    let n = pw.chars().count();
    if n < 10 {
        return Some("Password minimal 10 karakter");
    }
    if n > 128 {
        return Some("Password maksimal 128 karakter");
    }
    if pw.to_lowercase().contains(&username.to_lowercase()) {
        return Some("Password tidak boleh mengandung username");
    }
    let lower = pw.to_lowercase();
    if ["password", "12345678", "qwerty", "aevora", "vigib"].iter().any(|w| lower.contains(w)) && n < 16 {
        return Some("Password terlalu mudah ditebak");
    }
    None
}

pub async fn make_hash(pw: &str, iter: u32) -> Result<Value> {
    let salt = b64(&random_bytes(16)?);
    let hash = pbkdf2(pw, &salt, iter).await?;
    Ok(json!({ "salt": salt, "hash": hash, "iter": iter }))
}

pub async fn verify(acct: &Value, pw: &str) -> bool {
    let salt = acct["salt"].as_str().unwrap_or("");
    let hash = acct["hash"].as_str().unwrap_or("");
    let iter = match int(acct.get("iter")) {
        x if x > 0 => x as u32,
        _ => 10_000,
    };
    if salt.is_empty() || hash.is_empty() {
        return false;
    }
    match pbkdf2(pw, salt, iter).await {
        Ok(h) => safe_eq(&h, hash),
        Err(_) => false,
    }
}
/// Hitungan palsu supaya waktu respons sama untuk username yang tidak ada.
pub async fn dummy_verify(pw: &str, iter: u32) {
    let _ = pbkdf2(if pw.is_empty() { "x" } else { pw }, DUMMY_SALT, iter).await;
}

pub async fn account(kv: &KvStore, username: &str) -> Option<Value> {
    if !valid_username(username) {
        return None;
    }
    get_json(kv, &user_key(username)).await.filter(|a| a.is_object())
}

pub struct User {
    pub username: String,
    pub role: String,
    pub seeded: bool,
    pub csrf: String,
    pub skey: String,
}

pub async fn current_user(kv: &KvStore, req: &Request) -> Option<User> {
    let t = get_cookie(req, COOKIE_S)?;
    if !valid_token(&t) {
        return None;
    }
    let skey = format!("s2:{}", sha256_hex(&t).await.ok()?);
    let s = get_json(kv, &skey).await?;
    let username = s["username"].as_str()?.to_string();
    let csrf = s["csrf"].as_str()?.to_string();
    let acct = account(kv, &username).await?;
    if int(acct.get("ver")) != int(s.get("ver")) {
        return None;
    }
    Some(User {
        username: acct["username"].as_str().unwrap_or(&username).to_string(),
        role: if acct["role"] == "super" { "super".into() } else { "admin".into() },
        seeded: acct["seeded"].as_bool().unwrap_or(false),
        csrf,
        skey,
    })
}

/// Buat sesi baru; mengembalikan header Set-Cookie.
pub async fn create_session(kv: &KvStore, acct: &Value, now: i64) -> Result<String> {
    let token = rand_hex(32)?;
    let csrf = rand_hex(32)?;
    let skey = format!("s2:{}", sha256_hex(&token).await?);
    put_json(kv, &skey, &json!({ "username": acct["username"], "ver": int(acct.get("ver")), "csrf": csrf, "at": now }), Some(SESSION_TTL)).await?;
    Ok(cookie(COOKIE_S, &token, SESSION_TTL))
}

pub fn csrf_ok(u: &User, sent: Option<&str>) -> bool {
    match sent {
        Some(s) if s.len() == 64 => safe_eq(s, &u.csrf),
        _ => false,
    }
}

pub async fn gate(kv: &KvStore) -> Option<Value> {
    get_json(kv, "gate:config").await.filter(|g| g["hash"].is_string() && g["salt"].is_string())
}
pub async fn gate_ok(kv: &KvStore, req: &Request) -> bool {
    let Some(g) = gate(kv).await else { return true };
    let Some(t) = get_cookie(req, COOKIE_G) else { return false };
    if !valid_token(&t) {
        return false;
    }
    let Ok(h) = sha256_hex(&t).await else { return false };
    match get_json(kv, &format!("g2:{h}")).await {
        Some(x) => int(x.get("ver")) == int(g.get("ver")),
        None => false,
    }
}
pub async fn issue_gate_token(kv: &KvStore, ver: i64, now: i64) -> Result<String> {
    let token = rand_hex(32)?;
    let h = sha256_hex(&token).await?;
    put_json(kv, &format!("g2:{h}"), &json!({ "ver": ver, "at": now }), Some(GATE_TTL)).await?;
    Ok(cookie(COOKIE_G, &token, GATE_TTL))
}

pub async fn setup_needed(kv: &KvStore) -> bool {
    if get_text(kv, "setup:done").await.is_some() {
        return false;
    }
    account(kv, SUPER_USERNAME).await.is_none()
}

// ---------------- rate limit ----------------

pub async fn rl_blocked(kv: &KvStore, key: &str, max: i64) -> bool {
    get_text(kv, key).await.and_then(|v| v.parse::<i64>().ok()).unwrap_or(0) >= max
}
pub async fn rl_fail(kv: &KvStore, key: &str) {
    let n = get_text(kv, key).await.and_then(|v| v.parse::<i64>().ok()).unwrap_or(0) + 1;
    let _ = put_text(kv, key, &n.to_string(), Some(RL_WINDOW)).await;
}
pub fn client_ip(req: &Request) -> String {
    req.headers().get("cf-connecting-ip").ok().flatten().unwrap_or_else(|| "0".into()).chars().filter(|c| c.is_ascii_hexdigit() || *c == '.' || *c == ':').take(45).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rules() {
        assert!(valid_username("Hanrietsuki"));
        assert!(!valid_username("ab"));
        assert!(!valid_username("a b c"));
        assert!(!valid_username("../../x"));
        assert!(password_problem("short", "u").is_some());
        assert!(password_problem("adminadmin1", "admin").is_some());
        assert!(password_problem("correct horse battery", "u").is_none());
        assert!(valid_token(&"a".repeat(64)));
        assert!(!valid_token(&"A".repeat(64)));
    }
}
