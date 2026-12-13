//! Kriptografi lewat WebCrypto bawaan Workers (native, cepat, CPU rendah):
//! PBKDF2-SHA256, SHA-256, dan bilangan acak kriptografis.

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use worker::js_sys::{Array, Function, Object, Reflect, Uint8Array};
use worker::wasm_bindgen::{JsCast, JsValue};
use worker::wasm_bindgen_futures::JsFuture;
use worker::{Error, Result};

fn get(o: &JsValue, k: &str) -> Result<JsValue> {
    Reflect::get(o, &JsValue::from_str(k)).map_err(|_| Error::RustError(format!("js: {k}")))
}
fn crypto() -> Result<JsValue> {
    get(&worker::js_sys::global().into(), "crypto")
}
fn subtle() -> Result<JsValue> {
    get(&crypto()?, "subtle")
}
async fn call(obj: &JsValue, name: &str, args: &[JsValue]) -> Result<JsValue> {
    let f: Function = get(obj, name)?.dyn_into().map_err(|_| Error::RustError(format!("js: {name} bukan fungsi")))?;
    let arr = Array::new();
    for a in args {
        arr.push(a);
    }
    let p = f.apply(obj, &arr).map_err(|e| Error::RustError(format!("js {name}: {e:?}")))?;
    JsFuture::from(worker::js_sys::Promise::resolve(&p)).await.map_err(|e| Error::RustError(format!("js {name}: {e:?}")))
}

pub fn random_bytes(n: usize) -> Result<Vec<u8>> {
    let c = crypto()?;
    let buf = Uint8Array::new_with_length(n as u32);
    let f: Function = get(&c, "getRandomValues")?.dyn_into().map_err(|_| Error::RustError("getRandomValues".into()))?;
    f.call1(&c, &buf).map_err(|_| Error::RustError("getRandomValues".into()))?;
    Ok(buf.to_vec())
}
pub fn rand_hex(n: usize) -> Result<String> {
    Ok(hex(&random_bytes(n)?))
}
pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{:02x}", x)).collect()
}
pub fn b64(b: &[u8]) -> String {
    B64.encode(b)
}
pub fn unb64(s: &str) -> Option<Vec<u8>> {
    B64.decode(s.trim()).ok()
}

pub async fn sha256(data: &[u8]) -> Result<Vec<u8>> {
    let s = subtle()?;
    let out = call(&s, "digest", &[JsValue::from_str("SHA-256"), Uint8Array::from(data).into()]).await?;
    Ok(Uint8Array::new(&out).to_vec())
}
pub async fn sha256_hex(s: &str) -> Result<String> {
    Ok(hex(&sha256(s.as_bytes()).await?))
}

/// PBKDF2-HMAC-SHA256, 256 bit, hasil base64 — identik dengan versi JS lama.
pub async fn pbkdf2(password: &str, salt_b64: &str, iter: u32) -> Result<String> {
    let salt = unb64(salt_b64).ok_or_else(|| Error::RustError("salt rusak".into()))?;
    let iter = iter.clamp(1, 100_000); // batas WebCrypto di Workers
    let s = subtle()?;
    let usages = Array::of1(&JsValue::from_str("deriveBits"));
    let key = call(
        &s,
        "importKey",
        &[JsValue::from_str("raw"), Uint8Array::from(password.as_bytes()).into(), JsValue::from_str("PBKDF2"), JsValue::FALSE, usages.into()],
    )
    .await?;
    let params = Object::new();
    Reflect::set(&params, &"name".into(), &"PBKDF2".into()).ok();
    Reflect::set(&params, &"hash".into(), &"SHA-256".into()).ok();
    Reflect::set(&params, &"salt".into(), &Uint8Array::from(salt.as_slice())).ok();
    Reflect::set(&params, &"iterations".into(), &JsValue::from_f64(iter as f64)).ok();
    let bits = call(&s, "deriveBits", &[params.into(), key, JsValue::from_f64(256.0)]).await?;
    Ok(b64(&Uint8Array::new(&bits).to_vec()))
}

/// Perbandingan waktu-konstan (panjang juga tidak dibocorkan lewat early-return).
pub fn safe_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    let mut d = (a.len() ^ b.len()) as u32;
    for i in 0..a.len().max(b.len()) {
        d |= (*a.get(i).unwrap_or(&0) ^ *b.get(i).unwrap_or(&0)) as u32;
    }
    d == 0
}
