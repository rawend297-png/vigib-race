//! Panel admin: /admin dan /admin/*.
//! Urutan pemeriksaan setiap request:
//!   1. KV wajib ada.
//!   2. POST: Content-Type form + ukuran body ≤ 256 KB + Origin / Sec-Fetch-Site harus same-origin.
//!   3. Kode akses (gerbang) — kecuali POST /admin/gate itu sendiri.
//!   4. Login — kecuali setup & login.
//!   5. POST setelah login: token CSRF.
//!   6. Aksi khusus super admin: cek peran.

use crate::auth::{self, User};
use crate::http::{self, Kind};
use crate::store::{self, add_log, get_json, put_json};
use crate::{github, now};
use aevora_core::data::{self as cd, is_mode, purge_data, sessions, MODES};
use aevora_core::render::admin as ra;
use aevora_core::render::{document, Head};
use aevora_core::util::{esc, int, urlenc, Params};
use serde_json::{json, Value};
use worker::{Context, Env, KvStore, Method, Request, Response, Result, Url};

const MAX_BODY: usize = 256 * 1024;

fn page(title: &str, app: String, status: u16) -> Result<Response> {
    let h = Head { title: &format!("{title} · Panel Admin · AEVORA Race"), admin: true, description: "", live_sig: String::new() };
    http::html(status, document(&h, &app, 7), Kind::Admin)
}
fn go(path: &str) -> Result<Response> {
    http::redirect(path, Kind::Admin, &[])
}

/// Tolak POST dari situs lain. `Origin` harus sama persis; kalau browser mengirim `Origin: null`
/// atau tidak mengirimnya sama sekali, pakai `Sec-Fetch-Site` (header yang tidak bisa dipalsukan
/// oleh halaman web) dan wajib bernilai `same-origin`.
fn same_origin(req: &Request, url: &Url) -> bool {
    let expected = url.origin().ascii_serialization();
    let site = req.headers().get("sec-fetch-site").ok().flatten();
    if site.as_deref().is_some_and(|s| s != "same-origin" && s != "none") {
        return false;
    }
    match req.headers().get("origin").ok().flatten() {
        Some(o) if o == expected => true,
        Some(o) if o != "null" => false,
        _ => site.as_deref() == Some("same-origin"),
    }
}

async fn read_form(req: &mut Request) -> Option<Params> {
    let ct = req.headers().get("content-type").ok().flatten().unwrap_or_default().to_lowercase();
    if !ct.starts_with("application/x-www-form-urlencoded") {
        return None;
    }
    if let Some(len) = req.headers().get("content-length").ok().flatten().and_then(|l| l.parse::<usize>().ok()) {
        if len > MAX_BODY {
            return None;
        }
    }
    let body = req.text().await.ok()?;
    if body.len() > MAX_BODY {
        return None;
    }
    Some(Params::parse(&body))
}

fn au(u: &User) -> ra::AdminUser<'_> {
    ra::AdminUser { username: &u.username, role: &u.role, csrf: &u.csrf, seeded: u.seeded }
}

pub async fn handle(mut req: Request, env: &Env, ctx: &Context, url: &Url) -> Result<Response> {
    let Some(kv) = store::kv(env) else {
        return page("KV", format!(r#"<div class="panel login"><p>{}</p></div>"#, esc("KV RACE_KV belum dipasang di Cloudflare Pages.")), 503);
    };
    let path = url.path().trim_end_matches('/').to_string();
    let method = req.method();
    let is_post = method == Method::Post;
    if !is_post && method != Method::Get && method != Method::Head {
        return page("Error", ra::gate_page("Method tidak diizinkan"), 405);
    }
    let mut form = Params::default();
    if is_post {
        if !same_origin(&req, url) {
            return page("Ditolak", format!(r#"<div class="panel login"><p>{}</p><a class="btn gold" href="/admin">Kembali</a></div>"#, esc("Permintaan ditolak (asal tidak sah).")), 403);
        }
        form = match read_form(&mut req).await {
            Some(f) => f,
            None => return page("Ditolak", format!(r#"<div class="panel login"><p>{}</p><a class="btn gold" href="/admin">Kembali</a></div>"#, esc("Permintaan tidak valid atau terlalu besar.")), 400),
        };
    }
    let q = Params::parse(url.query().unwrap_or(""));
    let t = now();
    let ip = auth::client_ip(&req);

    // ---- gerbang kode akses ----
    if is_post && path == "/admin/gate" {
        return post_gate(&kv, &form, &ip, t).await;
    }
    if !auth::gate_ok(&kv, &req).await {
        return page("Kode Akses", ra::gate_page(""), 200);
    }

    // ---- setup & login ----
    let user = auth::current_user(&kv, &req).await;
    if is_post && path == "/admin/setup" {
        return post_setup(env, &kv, &form, &ip, t).await;
    }
    if is_post && path == "/admin/login" {
        return post_login(env, ctx, &kv, &form, &ip, t).await;
    }
    let Some(user) = user else {
        if is_post {
            return go("/admin");
        }
        if auth::setup_needed(&kv).await {
            let enabled = env.secret("SETUP_CODE").map(|s| s.to_string().len() >= 12).unwrap_or(false);
            return page("Setup", ra::setup_page("", auth::SUPER_USERNAME, enabled), 200);
        }
        return page("Masuk", ra::login_page("", if q.get("m") == Some("out") { "Anda sudah keluar." } else { "" }), 200);
    };

    if is_post {
        if !auth::csrf_ok(&user, form.get("csrf")) {
            return page("Ditolak", format!(r#"<div class="panel login"><p>{}</p><a class="btn gold" href="/admin">Muat ulang panel</a></div>"#, esc("Sesi formulir kedaluwarsa. Muat ulang halaman lalu coba lagi.")), 403);
        }
        return post_action(env, &kv, &user, &path, &form, t, url).await;
    }
    get_page(env, &kv, &user, &path, &q, url).await
}

// ======================= GET =======================

async fn get_page(env: &Env, kv: &KvStore, u: &User, path: &str, q: &Params, url: &Url) -> Result<Response> {
    let a = au(u);
    let mode = q.get("mode").filter(|m| is_mode(m)).unwrap_or("liga");
    match path {
        "/admin" => {
            let tab = match q.get("tab") {
                Some("klasemen") => "klasemen",
                Some("akun") => "akun",
                Some("log") => "log",
                _ => "sesi",
            };
            let mut raw = store::static_data(env, url).await;
            let ov = store::overlay(kv).await;
            purge_data(&mut raw, &ov);
            let mut accounts = vec![];
            let mut gate = None;
            if tab == "akun" && u.role == "super" {
                accounts = list_accounts(kv).await;
                gate = auth::gate(kv).await;
            }
            let log = if tab == "log" { get_json(kv, "log").await.and_then(|v| v.as_array().cloned()).unwrap_or_default() } else { vec![] };
            let flash = q.get("m").unwrap_or("");
            let d = ra::DashData { tab, mode, raw: &raw, ov: &ov, accounts: &accounts, gate: gate.as_ref(), log: &log, github_sync: github::enabled(env), flash, err: "" };
            page("Panel", ra::dashboard(&a, &d), 200)
        }
        "/admin/sesi/edit" => {
            let is_new = q.get("baru") == Some("1");
            let extra = (q.int("extra").max(ra::EXTRA_ROWS as i64) as usize).min(100);
            if is_new {
                return page("Tambah Sesi", ra::session_editor(&a, mode, None, true, "", extra), 200);
            }
            let n = q.int("n");
            let cur = current_session(env, kv, url, mode, n).await;
            match cur {
                Some(s) => page("Edit Sesi", ra::session_editor(&a, mode, Some(&s), false, "", extra), 200),
                None => go(&format!("/admin?tab=sesi&mode={mode}")),
            }
        }
        "/admin/sesi/hapus" => {
            let n = q.int("n");
            let fields = format!(r#"<input type="hidden" name="mode" value="{mode}"><input type="hidden" name="n" value="{n}">"#);
            page(
                "Hapus Sesi",
                ra::form_page(&a, &format!("Hapus Sesi #{n}?"), &esc("Sesi dihapus permanen dari website dan data.json. Sesi baru muncul lagi kalau Book itu dikirim ulang dari game."), "", "/admin/sesi/delete", &fields, "Hapus Permanen", true, &format!("/admin?tab=sesi&mode={mode}")),
                200,
            )
        }
        "/admin/sesi/hapus-semua" => {
            let fields = format!(
                r#"<input type="hidden" name="mode" value="{mode}"><label style="display:flex;gap:8px;align-items:center"><input type="radio" name="scope" value="mode" checked> Hanya mode {ml}{lb}</label><label style="display:flex;gap:8px;align-items:center"><input type="radio" name="scope" value="all"> Semua mode + klasemen liga</label>{f}"#,
                ml = aevora_core::render::mode_label(mode),
                lb = if mode == "liga" { " (+ klasemen liga)" } else { "" },
                f = ra::field("Ketik HAPUS untuk konfirmasi", "confirm", "text", "", r#"required maxlength="10" autocomplete="off""#)
            );
            page("Hapus Semua", ra::form_page(&a, "Hapus Semua Sesi", &esc("Semua sesi yang dipilih dihapus dari website dan data. Sesi muncul lagi kalau Book dikirim ulang dari game."), "", "/admin/sesi/delete-all", &fields, "Hapus Semua", true, &format!("/admin?tab=sesi&mode={mode}")), 200)
        }
        "/admin/lb/tambah" => {
            let fields = [
                ra::field("UserId Roblox", "uid", "number", "", r#"min="1" required"#),
                ra::field("Nama tampil", "name", "text", "", r#"maxlength="64" required"#),
                ra::field("Total Poin", "points", "number", "0", r#"step="any" required"#),
                ra::field("Sesi (opsional)", "sessions", "number", "", r#"min="0""#),
            ]
            .join("");
            page("Tambah Pembalap", ra::form_page(&a, "Tambah Pembalap ke Klasemen Liga", "", "", "/admin/lb/save", &fields, "Tambah", false, "/admin?tab=klasemen"), 200)
        }
        "/admin/password" => page("Ganti Password", password_form(&a, ""), 200),
        "/admin/akun/baru" if u.role == "super" => page("Buat Akun", account_form(&a, None, ""), 200),
        "/admin/akun/reset" if u.role == "super" => {
            let name = q.str("u", 20);
            page("Reset Password", account_form(&a, Some(&name), ""), 200)
        }
        "/admin/akun/hapus" if u.role == "super" => {
            let name = q.str("u", 20);
            let fields = format!(r#"<input type="hidden" name="username" value="{}">"#, esc(&name));
            page("Hapus Akun", ra::form_page(&a, &format!("Hapus akun {}?", name), &esc("Akun admin ini tidak bisa login lagi dan semua sesinya langsung berakhir."), "", "/admin/akun/delete", &fields, "Hapus Akun", true, "/admin?tab=akun"), 200)
        }
        "/admin/kode-akses" if u.role == "super" => page("Kode Akses", gate_form(&a, ""), 200),
        "/admin/akun/baru" | "/admin/akun/reset" | "/admin/akun/hapus" | "/admin/kode-akses" => page("Ditolak", ra::not_allowed(&a), 403),
        _ => go("/admin"),
    }
}

fn password_form(a: &ra::AdminUser, err: &str) -> String {
    let fields = [
        ra::field("Password Lama", "old", "password", "", r#"required maxlength="128" autocomplete="current-password""#),
        ra::field("Password Baru (min. 10 karakter)", "new", "password", "", r#"required minlength="10" maxlength="128" autocomplete="new-password""#),
        ra::field("Ulangi Password Baru", "new2", "password", "", r#"required minlength="10" maxlength="128" autocomplete="new-password""#),
    ]
    .join("");
    let mut s = ra::form_page(a, "Ganti Password", &esc("Setelah diganti, semua perangkat lain otomatis keluar."), err, "/admin/password", &fields, "Simpan", false, "/admin");
    s.push_str(&format!(
        r#"<div class="panel modal sm" style="margin:0 auto"><h3>Keluar dari semua perangkat</h3><p class="muted" style="margin:0;font-size:13px">Pakai ini kalau curiga akun Anda dipakai orang lain.</p><form method="post" action="/admin/logout-all"><input type="hidden" name="csrf" value="{}"><div class="foot"><button class="btn danger" type="submit">Keluarkan semua sesi</button></div></form></div>"#,
        esc(a.csrf)
    ));
    s
}
fn account_form(a: &ra::AdminUser, reset: Option<&str>, err: &str) -> String {
    let mut fields = String::new();
    match reset {
        None => fields.push_str(&ra::field("Username (3-20: huruf, angka, _)", "username", "text", "", r#"required maxlength="20" pattern="[A-Za-z0-9_]{3,20}" autocomplete="off""#)),
        Some(u) => fields.push_str(&format!(r#"<input type="hidden" name="username" value="{}">"#, esc(u))),
    }
    fields.push_str(&ra::field("Password (min. 10 karakter)", "password", "password", "", r#"required minlength="10" maxlength="128" autocomplete="new-password""#));
    fields.push_str(&ra::field("Ulangi Password", "password2", "password", "", r#"required minlength="10" maxlength="128" autocomplete="new-password""#));
    match reset {
        None => ra::form_page(a, "Buat Akun Admin", "", err, "/admin/akun/create", &fields, "Buat Akun", false, "/admin?tab=akun"),
        Some(u) => ra::form_page(a, &format!("Reset Password · {u}"), "", err, "/admin/akun/reset", &fields, "Reset Password", false, "/admin?tab=akun"),
    }
}
fn gate_form(a: &ra::AdminUser, err: &str) -> String {
    let fields = [
        ra::field("Kode Baru (8-64 karakter)", "code", "password", "", r#"required minlength="8" maxlength="64" autocomplete="new-password""#),
        ra::field("Ulangi Kode", "code2", "password", "", r#"required minlength="8" maxlength="64" autocomplete="new-password""#),
    ]
    .join("");
    ra::form_page(a, "Kode Akses Panel", &esc("Kode ini diminta sebelum halaman login muncul. Bagikan hanya ke admin."), err, "/admin/kode-akses", &fields, "Simpan Kode", false, "/admin?tab=akun")
}

async fn list_accounts(kv: &KvStore) -> Vec<Value> {
    let mut out = vec![];
    let mut cursor: Option<String> = None;
    for _ in 0..20 {
        let mut b = kv.list().prefix("acct:".into());
        if let Some(c) = cursor.take() {
            b = b.cursor(c);
        }
        let Ok(r) = b.execute().await else { break };
        for k in r.keys {
            if let Some(a) = get_json(kv, &k.name).await {
                out.push(json!({ "username": a["username"], "role": a["role"], "createdAt": a["createdAt"], "createdBy": a["createdBy"] }));
            }
        }
        if r.list_complete {
            break;
        }
        cursor = r.cursor;
        if cursor.is_none() {
            break;
        }
    }
    out.sort_by(|a, b| (a["role"] != "super").cmp(&(b["role"] != "super")).then(a["username"].as_str().unwrap_or("").to_lowercase().cmp(&b["username"].as_str().unwrap_or("").to_lowercase())));
    out
}

/// Sesi yang sedang tampil di panel (edit admin menang atas data game).
async fn current_session(env: &Env, kv: &KvStore, url: &Url, mode: &str, n: i64) -> Option<Value> {
    if n <= 0 {
        return None;
    }
    let ov = store::overlay(kv).await;
    if let Some(e) = ov.edits_of(mode).and_then(|e| e.get(&n.to_string())) {
        return Some(e.clone());
    }
    let mut raw = store::static_data(env, url).await;
    purge_data(&mut raw, &ov);
    sessions(&raw, mode).iter().find(|s| int(s.get("sessionNumber")) == n).cloned()
}

// ======================= POST: tanpa login =======================

async fn post_gate(kv: &KvStore, form: &Params, ip: &str, t: i64) -> Result<Response> {
    let Some(g) = auth::gate(kv).await else { return go("/admin") };
    let rl = format!("rlg:{ip}");
    if auth::rl_blocked(kv, &rl, auth::LOGIN_MAX_FAIL).await {
        return page("Kode Akses", ra::gate_page("Terlalu banyak percobaan. Coba lagi 15 menit lagi."), 429);
    }
    let code = form.raw("code", 256).unwrap_or_default();
    let fake = json!({ "salt": g["salt"], "hash": g["hash"], "iter": g["iter"] });
    if code.is_empty() || !auth::verify(&fake, &code).await {
        auth::rl_fail(kv, &rl).await;
        return page("Kode Akses", ra::gate_page("Kode akses salah"), 401);
    }
    let c = auth::issue_gate_token(kv, int(g.get("ver")), t).await?;
    http::redirect("/admin", Kind::Admin, &[c])
}

async fn post_setup(env: &Env, kv: &KvStore, form: &Params, ip: &str, t: i64) -> Result<Response> {
    if !auth::setup_needed(kv).await {
        return go("/admin");
    }
    let secret = env.secret("SETUP_CODE").map(|s| s.to_string()).unwrap_or_default();
    if secret.len() < 12 {
        return page("Setup", ra::setup_page("", auth::SUPER_USERNAME, false), 403);
    }
    let rl = format!("rl:{ip}");
    if auth::rl_blocked(kv, &rl, auth::LOGIN_MAX_FAIL).await {
        return page("Setup", ra::setup_page("Terlalu banyak percobaan. Coba lagi 15 menit lagi.", auth::SUPER_USERNAME, true), 429);
    }
    let code = form.raw("setup_code", 256).unwrap_or_default();
    let ok = crate::js::safe_eq(&crate::js::sha256_hex(&code).await?, &crate::js::sha256_hex(&secret).await?);
    if !ok {
        auth::rl_fail(kv, &rl).await;
        return page("Setup", ra::setup_page("Kode setup salah", auth::SUPER_USERNAME, true), 401);
    }
    let pw = form.raw("password", 512).unwrap_or_default();
    if Some(pw.as_str()) != form.get("password2") {
        return page("Setup", ra::setup_page("Password tidak sama", auth::SUPER_USERNAME, true), 400);
    }
    if let Some(p) = auth::password_problem(&pw, auth::SUPER_USERNAME) {
        return page("Setup", ra::setup_page(p, auth::SUPER_USERNAME, true), 400);
    }
    let mut acct = auth::make_hash(&pw, auth::target_iter(env)).await?;
    acct["username"] = json!(auth::SUPER_USERNAME);
    acct["role"] = json!("super");
    acct["ver"] = json!(1);
    acct["createdAt"] = json!(t);
    acct["createdBy"] = json!("setup");
    put_json(kv, &auth::user_key(auth::SUPER_USERNAME), &acct, None).await?;
    store::put_text(kv, "setup:done", "1", None).await?;
    let c = auth::create_session(kv, &acct, t).await?;
    add_log(kv, auth::SUPER_USERNAME, "akun", "setup super admin", t).await;
    http::redirect("/admin", Kind::Admin, &[c])
}

async fn post_login(env: &Env, ctx: &Context, kv: &KvStore, form: &Params, ip: &str, t: i64) -> Result<Response> {
    let username = form.str("username", 40);
    let rl_ip = format!("rl:{ip}");
    let rl_user = format!("rlu:{}", username.to_lowercase().chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').take(20).collect::<String>());
    if auth::rl_blocked(kv, &rl_ip, auth::LOGIN_MAX_FAIL).await || auth::rl_blocked(kv, &rl_user, auth::USER_MAX_FAIL).await {
        return page("Masuk", ra::login_page("Terlalu banyak percobaan. Coba lagi 15 menit lagi.", ""), 429);
    }
    let password = form.raw("password", 512).unwrap_or_default();
    let target = auth::target_iter(env);
    let acct = auth::account(kv, &username).await;
    let ok = match &acct {
        Some(a) => auth::verify(a, &password).await,
        None => {
            auth::dummy_verify(&password, target).await;
            false
        }
    };
    let Some(acct) = acct.filter(|_| ok) else {
        auth::rl_fail(kv, &rl_ip).await;
        auth::rl_fail(kv, &rl_user).await;
        return page("Masuk", ra::login_page("Username atau password salah", ""), 401);
    };
    // naikkan iterasi hash lama di latar belakang (hanya kalau PBKDF2_ITER dipasang)
    if auth::explicit_iter(env).is_some_and(|x| int(acct.get("iter")) < x as i64) {
        let kv2 = kv.clone();
        let mut a2 = acct.clone();
        let pw2 = password.clone();
        ctx.wait_until(async move {
            if let Ok(h) = auth::make_hash(&pw2, target).await {
                for k in ["salt", "hash", "iter"] {
                    a2[k] = h[k].clone();
                }
                let key = auth::user_key(a2["username"].as_str().unwrap_or(""));
                let _ = put_json(&kv2, &key, &a2, None).await;
            }
        });
    }
    let c = auth::create_session(kv, &acct, t).await?;
    store::delete(kv, &rl_user).await;
    add_log(kv, acct["username"].as_str().unwrap_or(""), "login", "", t).await;
    http::redirect("/admin", Kind::Admin, &[c])
}

// ======================= POST: setelah login =======================

async fn post_action(env: &Env, kv: &KvStore, u: &User, path: &str, f: &Params, t: i64, url: &Url) -> Result<Response> {
    let a = au(u);
    let mode = f.get("mode").filter(|m| is_mode(m)).unwrap_or("liga").to_string();
    let back = |m: &str| format!("/admin?tab=sesi&mode={}&m={}", mode, m);
    match path {
        "/admin/logout" => {
            store::delete(kv, &u.skey).await;
            http::redirect("/admin?m=out", Kind::Admin, &[auth::clear_cookie(auth::COOKIE_S)])
        }
        "/admin/logout-all" => {
            let Some(mut acct) = auth::account(kv, &u.username).await else { return go("/admin") };
            acct["ver"] = json!(int(acct.get("ver")) + 1);
            put_json(kv, &auth::user_key(&u.username), &acct, None).await?;
            store::delete(kv, &u.skey).await;
            let c = auth::create_session(kv, &acct, t).await?;
            add_log(kv, &u.username, "akun", "keluarkan semua sesi", t).await;
            http::redirect("/admin?m=logged_out_all", Kind::Admin, &[c])
        }
        "/admin/password" => {
            let rl = format!("rlp:{}", u.username.to_lowercase());
            if auth::rl_blocked(kv, &rl, auth::LOGIN_MAX_FAIL).await {
                return page("Ganti Password", password_form(&a, "Terlalu banyak percobaan. Coba lagi 15 menit lagi."), 429);
            }
            let Some(mut acct) = auth::account(kv, &u.username).await else { return go("/admin") };
            let old = f.raw("old", 512).unwrap_or_default();
            if !auth::verify(&acct, &old).await {
                auth::rl_fail(kv, &rl).await;
                return page("Ganti Password", password_form(&a, "Password lama salah"), 401);
            }
            let new = f.raw("new", 512).unwrap_or_default();
            if Some(new.as_str()) != f.get("new2") {
                return page("Ganti Password", password_form(&a, "Password baru tidak sama"), 400);
            }
            if let Some(p) = auth::password_problem(&new, &u.username) {
                return page("Ganti Password", password_form(&a, p), 400);
            }
            if auth::verify(&acct, &new).await {
                return page("Ganti Password", password_form(&a, "Password baru harus berbeda dari yang lama"), 400);
            }
            let h = auth::make_hash(&new, auth::target_iter(env)).await?;
            for k in ["salt", "hash", "iter"] {
                acct[k] = h[k].clone();
            }
            acct["ver"] = json!(int(acct.get("ver")) + 1);
            acct["updatedAt"] = json!(t);
            acct["seeded"] = json!(false);
            put_json(kv, &auth::user_key(&u.username), &acct, None).await?;
            store::delete(kv, &u.skey).await;
            let c = auth::create_session(kv, &acct, t).await?;
            add_log(kv, &u.username, "akun", "ganti password sendiri", t).await;
            http::redirect("/admin?m=pw_changed", Kind::Admin, &[c])
        }
        "/admin/akun/create" | "/admin/akun/reset" | "/admin/akun/delete" | "/admin/kode-akses" if u.role != "super" => page("Ditolak", ra::not_allowed(&a), 403),
        "/admin/akun/create" => {
            let name = f.str("username", 40);
            if !auth::valid_username(&name) {
                return page("Buat Akun", account_form(&a, None, "Username 3-20 karakter: huruf, angka, garis bawah"), 400);
            }
            if auth::account(kv, &name).await.is_some() {
                return page("Buat Akun", account_form(&a, None, "Username sudah dipakai"), 409);
            }
            let pw = f.raw("password", 512).unwrap_or_default();
            if Some(pw.as_str()) != f.get("password2") {
                return page("Buat Akun", account_form(&a, None, "Password tidak sama"), 400);
            }
            if let Some(p) = auth::password_problem(&pw, &name) {
                return page("Buat Akun", account_form(&a, None, p), 400);
            }
            let mut acct = auth::make_hash(&pw, auth::target_iter(env)).await?;
            acct["username"] = json!(name);
            acct["role"] = json!("admin");
            acct["ver"] = json!(1);
            acct["createdAt"] = json!(t);
            acct["createdBy"] = json!(u.username);
            put_json(kv, &auth::user_key(&name), &acct, None).await?;
            add_log(kv, &u.username, "akun", &format!("buat admin {name}"), t).await;
            go("/admin?tab=akun&m=acct_created")
        }
        "/admin/akun/reset" | "/admin/akun/delete" => {
            let name = f.str("username", 40);
            let Some(mut acct) = auth::account(kv, &name).await else { return go("/admin?tab=akun") };
            if acct["role"] == "super" {
                return page("Ditolak", ra::not_allowed(&a), 403);
            }
            let real = acct["username"].as_str().unwrap_or(&name).to_string();
            if path == "/admin/akun/delete" {
                store::delete(kv, &auth::user_key(&real)).await;
                add_log(kv, &u.username, "akun", &format!("hapus admin {real}"), t).await;
                return go("/admin?tab=akun&m=acct_deleted");
            }
            let pw = f.raw("password", 512).unwrap_or_default();
            if Some(pw.as_str()) != f.get("password2") {
                return page("Reset", account_form(&a, Some(&real), "Password tidak sama"), 400);
            }
            if let Some(p) = auth::password_problem(&pw, &real) {
                return page("Reset", account_form(&a, Some(&real), p), 400);
            }
            let h = auth::make_hash(&pw, auth::target_iter(env)).await?;
            for k in ["salt", "hash", "iter"] {
                acct[k] = h[k].clone();
            }
            acct["ver"] = json!(int(acct.get("ver")) + 1);
            acct["updatedAt"] = json!(t);
            acct["seeded"] = json!(false);
            put_json(kv, &auth::user_key(&real), &acct, None).await?;
            add_log(kv, &u.username, "akun", &format!("reset password {real}"), t).await;
            go("/admin?tab=akun&m=acct_reset")
        }
        "/admin/kode-akses" => {
            let code = f.raw("code", 256).unwrap_or_default();
            let n = code.chars().count();
            if !(8..=64).contains(&n) {
                return page("Kode Akses", gate_form(&a, "Kode akses 8-64 karakter"), 400);
            }
            if Some(code.as_str()) != f.get("code2") {
                return page("Kode Akses", gate_form(&a, "Kode tidak sama"), 400);
            }
            let old = auth::gate(kv).await;
            let ver = old.as_ref().map(|g| int(g.get("ver"))).unwrap_or(0) + 1;
            let mut g = auth::make_hash(&code, auth::target_iter(env)).await?;
            g["ver"] = json!(ver);
            g["updatedAt"] = json!(t);
            g["updatedBy"] = json!(u.username);
            put_json(kv, "gate:config", &g, None).await?;
            add_log(kv, &u.username, "akun", if old.is_some() { "ganti kode akses panel" } else { "pasang kode akses panel" }, t).await;
            let c = auth::issue_gate_token(kv, ver, t).await?;
            http::redirect("/admin?tab=akun&m=gate_set", Kind::Admin, &[c])
        }
        _ => data_action(env, kv, u, path, f, t, &mode, &back, url).await,
    }
}

#[allow(clippy::too_many_arguments)]
async fn data_action(env: &Env, kv: &KvStore, u: &User, path: &str, f: &Params, t: i64, mode: &str, back: &dyn Fn(&str) -> String, url: &Url) -> Result<Response> {
    let a = au(u);
    let mut ov = store::overlay(kv).await;
    let mut purge = false;
    let url = url.clone();
    let res: std::result::Result<(String, String), cd::DataError> = match path {
        "/admin/sesi/save" => {
            let is_new = f.get("baru") == Some("1");
            let orig = f.int("orig");
            let raw = store::static_data(env, &url).await;
            let base = if is_new { None } else { current_session(env, kv, &url, mode, orig).await };
            if !is_new && base.is_none() {
                Err(cd::DataError::new(format!("Sesi #{orig} tidak ditemukan"), 404))
            } else {
                let s = ra::session_from_form(f, base.as_ref());
                match cd::admin_session_save(&mut ov, &raw, mode, &s, is_new, t) {
                    Ok((_, d)) => Ok((d, if is_new { "added".into() } else { "saved".into() })),
                    Err(e) => {
                        let html = ra::session_editor(&a, mode, Some(&s), is_new, &e.msg, ra::EXTRA_ROWS);
                        return page("Sesi", html, e.status);
                    }
                }
            }
        }
        "/admin/sesi/revert" => cd::admin_session_revert(&mut ov, mode, f.int("n")).map(|d| (d, "reverted".into())),
        "/admin/sesi/restore" => cd::admin_session_restore(&mut ov, mode, f.int("n")).map(|d| (d, "restored".into())),
        "/admin/sesi/delete" => {
            let mut raw = store::static_data(env, &url).await;
            purge_data(&mut raw, &ov);
            purge = true;
            cd::admin_session_delete(&mut ov, &raw, mode, f.int("n"), &u.username, t).map(|d| (d, "deleted".into()))
        }
        "/admin/sesi/delete-all" => {
            if f.str("confirm", 10).to_uppercase() != "HAPUS" {
                return go(&format!("/admin/sesi/hapus-semua?mode={mode}"));
            }
            let mut raw = store::static_data(env, &url).await;
            purge_data(&mut raw, &ov);
            purge = true;
            let targets: Vec<&str> = if f.get("scope") == Some("all") { MODES.to_vec() } else { vec![mode] };
            cd::admin_delete_all(&mut ov, &raw, &targets, &u.username, t).map(|d| (d, "deleted_all".into()))
        }
        "/admin/lb/save" => {
            let sc = f.num("sessions").map(|x| x.floor() as i64);
            cd::admin_lb_save(&mut ov, f.int("uid"), &f.str("name", 64), f.num("points").unwrap_or(0.0), sc).map(|d| (d, "lb_saved".into()))
        }
        "/admin/lb/revert" => cd::admin_lb_revert(&mut ov, f.int("uid")).map(|d| (d, "reverted".into())),
        "/admin/lb/delete" => cd::admin_lb_delete(&mut ov, f.int("uid")).map(|d| (d, "lb_deleted".into())),
        "/admin/lb/restore" => cd::admin_lb_restore(&mut ov, f.int("uid")).map(|d| (d, "restored".into())),
        _ => return go("/admin"),
    };
    let lb = path.starts_with("/admin/lb/");
    let (detail, mut flash) = match res {
        Ok(x) => x,
        Err(e) => {
            let raw = {
                let mut r = store::static_data(env, &url).await;
                purge_data(&mut r, &ov);
                r
            };
            let d = ra::DashData { tab: if lb { "klasemen" } else { "sesi" }, mode, raw: &raw, ov: &ov, accounts: &[], gate: None, log: &[], github_sync: false, flash: "", err: &e.msg };
            return page("Panel", ra::dashboard(&a, &d), e.status);
        }
    };
    store::save_overlay(kv, &ov).await?;
    add_log(kv, &u.username, "data", &detail, t).await;
    if purge {
        let (ok, _msg) = github::commit_purge(env, &ov, &u.username, t).await;
        if !ok {
            flash = "deleted_gh".into();
        }
    }
    if lb {
        return go(&format!("/admin?tab=klasemen&m={}", urlenc(&flash)));
    }
    go(&back(&flash))
}

