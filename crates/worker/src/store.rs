//! Akses KV (RACE_KV) dan data.json (env.ASSETS). Kunci & format JSON sama dengan versi JS.

use aevora_core::data::{normalize_data, Overlay};
use serde_json::{json, Value};
use worker::{Env, KvStore, Result, Url};

pub fn kv(env: &Env) -> Option<KvStore> {
    env.kv("RACE_KV").ok()
}

pub async fn get_json(kv: &KvStore, key: &str) -> Option<Value> {
    let t = kv.get(key).text().await.ok()??;
    serde_json::from_str(&t).ok()
}
pub async fn get_text(kv: &KvStore, key: &str) -> Option<String> {
    kv.get(key).text().await.ok()?
}
pub async fn put_json(kv: &KvStore, key: &str, v: &Value, ttl: Option<u64>) -> Result<()> {
    let s = serde_json::to_string(v)?;
    let b = kv.put(key, s.as_str())?;
    let b = match ttl {
        Some(t) => b.expiration_ttl(t.max(60)),
        None => b,
    };
    b.execute().await?;
    Ok(())
}
pub async fn put_text(kv: &KvStore, key: &str, v: &str, ttl: Option<u64>) -> Result<()> {
    let b = kv.put(key, v)?;
    let b = match ttl {
        Some(t) => b.expiration_ttl(t.max(60)),
        None => b,
    };
    b.execute().await?;
    Ok(())
}
pub async fn delete(kv: &KvStore, key: &str) {
    let _ = kv.delete(key).await;
}

pub async fn overlay(kv: &KvStore) -> Overlay {
    Overlay::from_value(get_json(kv, "overlay").await.as_ref())
}
pub async fn save_overlay(kv: &KvStore, ov: &Overlay) -> Result<()> {
    put_json(kv, "overlay", &ov.to_value(), None).await
}

/// data.json mentah dari aset statis (ditulis server Roblox ke repo GitHub).
pub async fn static_data(env: &Env, origin: &Url) -> Value {
    let mut d = async {
        let a = env.assets("ASSETS").ok()?;
        let u = origin.join("/data.json").ok()?;
        let mut r = a.fetch(u.to_string(), None).await.ok()?;
        if r.status_code() != 200 {
            return None;
        }
        let b = r.bytes().await.ok()?;
        if b.len() > 8 * 1024 * 1024 {
            return None;
        }
        serde_json::from_slice::<Value>(&b).ok()
    }
    .await
    .unwrap_or_else(|| json!({ "ok": true, "updatedAt": 0, "modes": {}, "avatars": {} }));
    normalize_data(&mut d);
    d
}

pub async fn add_log(kv: &KvStore, user: &str, action: &str, detail: &str, now: i64) {
    let mut log = get_json(kv, "log").await.and_then(|v| v.as_array().cloned()).unwrap_or_default();
    log.insert(0, json!({ "t": now, "user": user.chars().take(40).collect::<String>(), "action": action, "detail": detail.chars().take(200).collect::<String>() }));
    log.truncate(300);
    let _ = put_json(kv, "log", &Value::Array(log), None).await;
}
