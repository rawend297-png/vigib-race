//! Respons HTTP + header keamanan yang dipasang di SEMUA respons.

use serde_json::Value;
use worker::{Headers, Response, Result};

pub const CSP: &str = "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; style-src-elem 'self' https://fonts.googleapis.com; style-src-attr 'unsafe-inline'; font-src https://fonts.gstatic.com; img-src 'self' data: https://tr.rbxcdn.com; connect-src 'self'; form-action 'self'; frame-ancestors 'none'; base-uri 'none'; object-src 'none'; manifest-src 'self'";

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    /// halaman publik
    Page,
    /// halaman admin: tidak di-cache, tanpa referrer
    Admin,
    /// API JSON
    Api,
    /// file statis
    Asset,
}

pub fn base_headers(kind: Kind) -> Headers {
    let h = Headers::new();
    let set = |k: &str, v: &str| {
        let _ = h.set(k, v);
    };
    set("x-content-type-options", "nosniff");
    set("strict-transport-security", "max-age=63072000; includeSubDomains");
    set("x-frame-options", "DENY");
    set("cross-origin-opener-policy", "same-origin");
    set("cross-origin-resource-policy", "same-origin");
    set("permissions-policy", "accelerometer=(), camera=(), geolocation=(), gyroscope=(), magnetometer=(), microphone=(), payment=(), usb=(), interest-cohort=()");
    set("x-permitted-cross-domain-policies", "none");
    match kind {
        Kind::Page => {
            set("content-security-policy", CSP);
            set("referrer-policy", "strict-origin-when-cross-origin");
            set("cache-control", "no-cache");
        }
        Kind::Admin => {
            set("content-security-policy", CSP);
            // "same-origin": tidak membocorkan URL admin ke situs lain, tapi browser tetap mengirim
            // header Origin yang benar saat form dikirim (dengan "no-referrer" Origin menjadi "null")
            set("referrer-policy", "same-origin");
            set("cache-control", "no-store, max-age=0");
            set("x-robots-tag", "noindex, nofollow");
        }
        Kind::Api => {
            set("content-security-policy", "default-src 'none'; frame-ancestors 'none'");
            set("referrer-policy", "no-referrer");
            set("cache-control", "no-store");
        }
        Kind::Asset => {
            set("content-security-policy", "default-src 'none'; frame-ancestors 'none'");
            set("referrer-policy", "no-referrer");
        }
    }
    h
}

pub fn html(status: u16, body: String, kind: Kind) -> Result<Response> {
    let h = base_headers(kind);
    h.set("content-type", "text/html; charset=utf-8")?;
    Ok(Response::from_html(body)?.with_status(status).with_headers(h))
}

pub fn json(status: u16, v: &Value) -> Result<Response> {
    let h = base_headers(Kind::Api);
    h.set("content-type", "application/json; charset=utf-8")?;
    Ok(Response::from_bytes(serde_json::to_vec(v).unwrap_or_default())?.with_status(status).with_headers(h))
}

pub fn json_err(status: u16, msg: &str) -> Result<Response> {
    json(status, &serde_json::json!({ "ok": false, "error": msg }))
}

/// Redirect 303 ke path internal saja (mencegah open redirect).
pub fn redirect(path: &str, kind: Kind, cookies: &[String]) -> Result<Response> {
    let safe = path.starts_with('/') && !path.starts_with("//") && !path.contains('\\') && !path.chars().any(|c| c.is_control());
    let h = base_headers(kind);
    h.set("location", if safe { path } else { "/" })?;
    for c in cookies {
        h.append("set-cookie", c)?;
    }
    Ok(Response::empty()?.with_status(303).with_headers(h))
}

pub fn bytes(status: u16, body: Vec<u8>, content_type: &str, extra: &[(&str, &str)], kind: Kind) -> Result<Response> {
    let h = base_headers(kind);
    h.set("content-type", content_type)?;
    for (k, v) in extra {
        h.set(k, v)?;
    }
    Ok(Response::from_bytes(body)?.with_status(status).with_headers(h))
}

