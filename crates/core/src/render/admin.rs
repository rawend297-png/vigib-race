//! Panel admin (SSR, tanpa JavaScript wajib). Setiap form POST membawa token CSRF,
//! aksi berbahaya selalu lewat halaman konfirmasi, dan pesan sukses memakai kode tetap
//! (bukan teks dari URL) supaya tidak bisa dipakai untuk menyisipkan pesan palsu.

use super::*;
use crate::data::{admin_lb_view, admin_sessions_view, find_conflicts, stamp_key, Overlay, MODES};
use crate::util::{fmt_datetime, fmt_num, int, js_string, num, str_max, to_local_input};
use serde_json::{json, Value};

pub struct AdminUser<'a> {
    pub username: &'a str,
    pub role: &'a str,
    pub csrf: &'a str,
    pub seeded: bool,
}
impl AdminUser<'_> {
    pub fn is_super(&self) -> bool {
        self.role == "super"
    }
}

pub fn flash_text(code: &str) -> Option<&'static str> {
    Some(match code {
        "saved" => "Perubahan disimpan.",
        "added" => "Sesi ditambahkan.",
        "reverted" => "Edit dibatalkan.",
        "deleted" => "Sesi dihapus permanen.",
        "deleted_gh" => "Sesi dihapus dari website. data.json di GitHub belum ikut dibersihkan; akan dibersihkan saat game mengirim Book berikutnya.",
        "deleted_all" => "Semua sesi yang dipilih sudah dihapus.",
        "restored" => "Dipulihkan.",
        "lb_saved" => "Klasemen disimpan.",
        "lb_deleted" => "Dihapus dari klasemen.",
        "acct_created" => "Akun admin dibuat.",
        "acct_deleted" => "Akun admin dihapus.",
        "acct_reset" => "Password direset. Semua sesi login akun itu sudah dikeluarkan.",
        "pw_changed" => "Password diganti. Perangkat lain otomatis keluar.",
        "gate_set" => "Kode akses panel disimpan. Perangkat lain harus memasukkan kode baru.",
        "logged_out_all" => "Semua sesi login akun Anda sudah dikeluarkan.",
        _ => return None,
    })
}

fn csrf_field(u: &AdminUser) -> String {
    format!(r#"<input type="hidden" name="csrf" value="{}">"#, esc(u.csrf))
}

fn msg(kind: &str, text: &str) -> String {
    if text.is_empty() {
        String::new()
    } else {
        format!(r#"<div class="msg {}" role="alert">{}</div>"#, esc(kind), esc(text))
    }
}

fn login_shell(title: &str, sub: &str, inner: &str) -> String {
    format!(
        r#"<div class="panel login"><img src="/logo-aevora.png" alt="AEVORA" width="84" height="84"><div><h1 class="gold-text">{}</h1><div class="muted" style="margin-top:4px">{}</div></div>{}<a class="muted" href="/" style="font-size:12px;text-decoration:none">← Kembali ke website</a></div>"#,
        esc(title),
        esc(sub),
        inner
    )
}

pub fn gate_page(err: &str) -> String {
    login_shell(
        "PANEL ADMIN",
        "Masukkan kode akses khusus untuk membuka panel.",
        &format!(
            r#"{}<form method="post" action="/admin/gate" autocomplete="off"><div><label class="lb" for="k">Kode akses</label><input class="in" id="k" name="code" type="password" maxlength="64" required autofocus></div><button class="btn gold" type="submit" style="justify-content:center;padding:11px">Buka Panel</button></form>"#,
            msg("err", err)
        ),
    )
}

pub fn setup_page(err: &str, username: &str, enabled: bool) -> String {
    if !enabled {
        return login_shell(
            "SETUP AWAL",
            "Akun Super Admin belum dibuat",
            r#"<div class="msg warn">Setup dikunci. Pasang secret <b>SETUP_CODE</b> di Cloudflare Pages (Settings → Variables and Secrets), lalu buka halaman ini lagi dan masukkan kode itu.</div>"#,
        );
    }
    login_shell(
        "SETUP AWAL",
        "Buat akun Super Admin (hanya sekali)",
        &format!(
            r#"{}<form method="post" action="/admin/setup" autocomplete="off">
<div><label class="lb" for="sc">Kode setup (SETUP_CODE)</label><input class="in" id="sc" name="setup_code" type="password" required maxlength="128"></div>
<div><label class="lb" for="su">Username</label><input class="in" id="su" value="{}" readonly></div>
<div><label class="lb" for="sp">Password</label><input class="in" id="sp" name="password" type="password" required minlength="10" maxlength="128" autocomplete="new-password"></div>
<div><label class="lb" for="sp2">Ulangi Password</label><input class="in" id="sp2" name="password2" type="password" required minlength="10" maxlength="128" autocomplete="new-password"></div>
<button class="btn gold" type="submit" style="justify-content:center;padding:11px">Buat Super Admin</button></form>"#,
            msg("err", err),
            esc(username)
        ),
    )
}

pub fn login_page(err: &str, info: &str) -> String {
    login_shell(
        "PANEL ADMIN",
        "AEVORA Race",
        &format!(
            r#"{}{}<form method="post" action="/admin/login" autocomplete="on">
<div><label class="lb" for="u">Username</label><input class="in" id="u" name="username" autocomplete="username" required maxlength="20" pattern="[A-Za-z0-9_]{{3,20}}"></div>
<div><label class="lb" for="p">Password</label><input class="in" id="p" name="password" type="password" autocomplete="current-password" required maxlength="128"></div>
<button class="btn gold" type="submit" style="justify-content:center;padding:11px">Masuk</button></form>"#,
            msg("err", err),
            msg("ok", info)
        ),
    )
}

fn admin_header(u: &AdminUser) -> String {
    format!(
        r#"<header class="panel"><div class="brand"><a href="/admin"><img src="/logo-aevora.png" alt="AEVORA" width="48" height="48"></a><div><h1 class="gold-text">PANEL ADMIN</h1><p>AEVORA Race</p></div></div>
<div class="who"><span class="role {role}">{rl}</span><b>{user}</b>
<a class="btn sm" href="/admin/password">{ikey} Ganti Password</a>
<a class="btn sm" href="/" target="_blank" rel="noopener">{ihome} Website</a>
<form method="post" action="/admin/logout" style="display:inline">{csrf}<button class="btn sm danger" type="submit">{iout} Keluar</button></form></div></header>{seeded}"#,
        role = if u.is_super() { "super" } else { "admin" },
        rl = if u.is_super() { "Super Admin" } else { "Admin" },
        user = esc(u.username),
        ikey = ico("key"),
        ihome = ico("home"),
        iout = ico("out"),
        csrf = csrf_field(u),
        seeded = if u.seeded { r#"<div class="msg warn">Akun ini masih memakai password awal. Segera <b>Ganti Password</b>.</div>"# } else { "" }
    )
}

fn tabs(u: &AdminUser, cur: &str) -> String {
    let mut list = vec![("sesi", "Data Sesi", "book"), ("klasemen", "Klasemen Liga", "trophy")];
    if u.is_super() {
        list.push(("akun", "Akun & Keamanan", "shield"));
    }
    list.push(("log", "Log", "list"));
    let t: String = list
        .iter()
        .map(|(k, l, i)| format!(r#"<a class="tab{}" href="/admin?tab={k}">{} {l}</a>"#, if *k == cur { " active" } else { "" }, ico(i)))
        .collect();
    format!(r#"<nav class="tabs">{t}</nav>"#)
}

fn seg(cur: &str, base: &str) -> String {
    let b: String = MODES.iter().map(|m| format!(r#"<a class="{}" href="{base}&amp;mode={m}">{}</a>"#, if *m == cur { "active" } else { "" }, mode_label(m))).collect();
    format!(r#"<div class="seg">{b}</div>"#)
}

pub struct DashData<'a> {
    pub tab: &'a str,
    pub mode: &'a str,
    pub raw: &'a Value,
    pub ov: &'a Overlay,
    pub accounts: &'a [Value],
    pub gate: Option<&'a Value>,
    pub log: &'a [Value],
    pub github_sync: bool,
    pub flash: &'a str,
    pub err: &'a str,
}

pub fn dashboard(u: &AdminUser, d: &DashData) -> String {
    let body = match d.tab {
        "klasemen" => klasemen_body(u, d),
        "akun" if u.is_super() => akun_body(u, d),
        "log" => log_body(d),
        _ => sesi_body(u, d),
    };
    format!(
        r#"{}{}{}{}<section class="panel main">{}</section>"#,
        admin_header(u),
        msg("ok", flash_text(d.flash).unwrap_or("")),
        msg("err", d.err),
        tabs(u, if d.tab == "akun" && !u.is_super() { "sesi" } else { d.tab }),
        body
    )
}

fn hidden(name: &str, v: &str) -> String {
    format!(r#"<input type="hidden" name="{}" value="{}">"#, esc(name), esc(v))
}

fn post_btn(u: &AdminUser, action: &str, fields: &[(&str, String)], label: &str, cls: &str) -> String {
    let f: String = fields.iter().map(|(k, v)| hidden(k, v)).collect();
    format!(r#"<form method="post" action="{}" style="display:inline">{}{}<button class="btn sm {}" type="submit">{}</button></form>"#, esc(action), csrf_field(u), f, esc(cls), label)
}

fn sesi_body(u: &AdminUser, d: &DashData) -> String {
    let mode = d.mode;
    let list = admin_sessions_view(d.raw, d.ov, mode);
    let konflik = find_conflicts(d.raw, d.ov);
    let bentrok: std::collections::HashSet<i64> = konflik.iter().filter(|(m, _)| *m == mode).map(|(_, n)| *n).collect();
    let banner = if konflik.is_empty() {
        String::new()
    } else {
        let li: String = konflik.iter().map(|(m, n)| format!("<li>{} · Sesi #{}</li>", mode_label(m), n)).collect();
        format!(r#"<div class="warnbox"><b>Bentrok nomor sesi ({})</b><br>Sesi buatan admin di bawah memakai nomor yang kini juga dipakai sesi asli dari game. Website menampilkan sesi dari game. Salin data yang masih dibutuhkan lewat <b>Tambah Sesi</b>, lalu klik <b>Batalkan Edit</b> pada sesi bentrok.<ul>{li}</ul></div>"#, konflik.len())
    };
    let mut items = String::new();
    for r in &list {
        let c = &r.cur;
        let n = int(c.get("sessionNumber"));
        let mut champs: Vec<(i64, String)> = c.get("champions").and_then(Value::as_array).map(|a| a.iter().map(|x| (int(x.get("rank")), str_max(x.get("displayName"), 64))).collect()).unwrap_or_default();
        champs.sort_by_key(|x| x.0);
        let champs: Vec<String> = champs.iter().take(3).map(|(r, n)| format!("{r}. {n}")).collect();
        let name = [str_max(c.get("name"), 64), str_max(c.get("title"), 64)].into_iter().find(|s| !s.is_empty()).unwrap_or_else(|| {
            let b = int(c.get("bookNumber"));
            format!("Sesi {}", if b != 0 { b } else { n })
        });
        let map = crate::model::map_of(c);
        let acts = if r.deleted {
            post_btn(u, "/admin/sesi/restore", &[("mode", mode.into()), ("n", n.to_string())], &format!("{} Pulihkan", ico("undo")), "")
        } else {
            format!(
                r#"<a class="btn sm" href="/admin/sesi/edit?mode={mode}&amp;n={n}">{} Edit</a>{}<a class="btn sm danger" href="/admin/sesi/hapus?mode={mode}&amp;n={n}">{} Hapus</a>"#,
                ico("edit"),
                if r.edited { post_btn(u, "/admin/sesi/revert", &[("mode", mode.into()), ("n", n.to_string())], &format!("{} Batalkan Edit", ico("undo")), "ghost") } else { String::new() },
                ico("trash")
            )
        };
        items.push_str(&format!(
            r#"<div class="item{del}"><div><div class="t">{name} {added}{bentrok}{edited}{deleted}</div><div class="s">{badge}Nomor #{n} · {date} · {np} peserta · Map: {map}{champs}</div></div><div class="acts">{acts}</div></div>"#,
            del = if r.deleted { " deleted" } else { "" },
            name = esc(&name),
            added = if r.added { r#"<span class="tag ed">Ditambah admin</span> "# } else { "" },
            bentrok = if bentrok.contains(&n) { r#"<span class="tag warn">Bentrok</span> "# } else { "" },
            edited = if r.edited { r#"<span class="tag ed">Diedit</span> "# } else { "" },
            deleted = if r.deleted { r#"<span class="tag del">Dihapus</span>"# } else { "" },
            badge = r.badge.map(|b| format!("Badge #{b} · ")).unwrap_or_default(),
            n = n,
            date = esc(&fmt_datetime(stamp_key(c))),
            np = c.get("participants").and_then(Value::as_array).map(|a| a.len()).unwrap_or(0),
            map = esc(map.as_deref().unwrap_or("-")),
            champs = if champs.is_empty() { String::new() } else { format!(" · {}", esc(&champs.join(" · "))) },
            acts = acts
        ));
    }
    format!(
        r#"<div class="bar"><h2>Data Sesi</h2><div style="display:flex;gap:8px;flex-wrap:wrap">{seg}<a class="btn sm gold" href="/admin/sesi/edit?mode={mode}&amp;baru=1">{iplus} Tambah Sesi</a><a class="btn sm" href="/export.xlsx?view=history&amp;mode={mode}">{ixls} Excel</a><a class="btn sm danger" href="/admin/sesi/hapus-semua?mode={mode}">{itrash} Hapus Semua</a></div></div>
<p class="muted" style="margin:-6px 0 14px;font-size:12.5px">Perubahan tampil di website saat itu juga. Edit bisa dibatalkan. Sesi yang dihapus langsung hilang dari website dan data, tapi <b>muncul lagi kalau Book dikirim ulang dari game</b>. Isi kolom <b>Map</b> di Edit supaya statistik map lengkap.</p>
{banner}<div class="list">{items}</div>"#,
        seg = seg(mode, "/admin?tab=sesi"),
        mode = mode,
        iplus = ico("plus"),
        ixls = ico("xls"),
        itrash = ico("trash"),
        banner = banner,
        items = if items.is_empty() { format!(r#"<div class="empty">Belum ada sesi {}.</div>"#, mode_label(mode)) } else { items }
    )
}

fn klasemen_body(u: &AdminUser, d: &DashData) -> String {
    let rows = admin_lb_view(d.raw, d.ov);
    let mut body = String::new();
    for (i, r) in rows.iter().enumerate() {
        let uid = int(r.cur.get("userId"));
        let fid = format!("lb{uid}");
        let sc = match r.cur.get("sessionCount") {
            None | Some(Value::Null) => String::new(),
            Some(v) => js_string(v),
        };
        let acts = if r.deleted {
            post_btn(u, "/admin/lb/restore", &[("uid", uid.to_string())], &format!("{} Pulihkan", ico("undo")), "")
        } else {
            format!(
                r#"<form id="{fid}" method="post" action="/admin/lb/save" style="display:inline">{csrf}<input type="hidden" name="uid" value="{uid}"><button class="btn sm gold" type="submit">Simpan</button></form>{rev}{del}"#,
                csrf = csrf_field(u),
                rev = if r.edited { post_btn(u, "/admin/lb/revert", &[("uid", uid.to_string())], &ico("undo"), "ghost") } else { String::new() },
                del = post_btn(u, "/admin/lb/delete", &[("uid", uid.to_string())], &ico("trash"), "danger")
            )
        };
        let dis = if r.deleted { " disabled" } else { "" };
        body.push_str(&format!(
            r#"<tr class="{cls}"><td data-l="Rank">{rank}</td><td data-l="Pembalap"><div style="flex:1"><input class="cell" form="{fid}" name="name" value="{name}" maxlength="64" aria-label="Nama"{dis}><div class="muted" style="font-size:11px;margin-top:3px">ID {uid} {tags}</div></div></td><td data-l="Total Poin"><input class="cell n" form="{fid}" name="points" type="number" step="any" value="{pts}" aria-label="Total poin"{dis}></td><td data-l="Sesi"><input class="cell n" form="{fid}" name="sessions" type="number" min="0" value="{sc}" aria-label="Jumlah sesi"{dis}></td><td><div class="acts">{acts}</div></td></tr>"#,
            cls = if r.deleted { "deleted" } else { "" },
            rank = if r.deleted { "-".into() } else { (i + 1).to_string() },
            fid = fid,
            name = esc(&str_max(r.cur.get("displayName"), 64)),
            dis = dis,
            uid = uid,
            tags = format!(
                "{}{}{}",
                if r.added { r#"<span class="tag ed">Ditambah admin</span> "# } else { "" },
                if r.edited { r#"<span class="tag ed">Diedit</span> "# } else { "" },
                if r.deleted { r#"<span class="tag del">Dihapus</span>"# } else { "" }
            ),
            pts = fmt_num(num(r.cur.get("totalPoints"))),
            sc = esc(&sc),
            acts = acts
        ));
    }
    format!(
        r#"<div class="bar"><h2>Klasemen Liga</h2><div style="display:flex;gap:8px;flex-wrap:wrap"><a class="btn sm gold" href="/admin/lb/tambah">{iplus} Tambah Pembalap</a><a class="btn sm" href="/export.xlsx?view=standings&amp;mode=liga">{ixls} Excel</a></div></div>
<p class="muted" style="margin:-6px 0 14px;font-size:12.5px">Klasemen akumulatif yang dikirim dari game. Ubah nama atau poin lalu tekan Simpan.</p>
{t}"#,
        iplus = ico("plus"),
        ixls = ico("xls"),
        t = if rows.is_empty() {
            r#"<div class="empty">Belum ada klasemen liga. Kirim dari mode Liga di dalam game, atau tekan Tambah Pembalap.</div>"#.to_string()
        } else {
            format!(r#"<div class="tw"><table class="stack"><thead><tr><th>#</th><th>Pembalap</th><th>Total Poin</th><th>Sesi</th><th></th></tr></thead><tbody>{body}</tbody></table></div>"#)
        }
    )
}

fn akun_body(_u: &AdminUser, d: &DashData) -> String {
    let rows: String = d
        .accounts
        .iter()
        .map(|a| {
            let name = str_max(a.get("username"), 20);
            let role = str_max(a.get("role"), 10);
            let acts = if role == "super" {
                r#"<span class="muted" style="font-size:12px">Ganti lewat tombol "Ganti Password"</span>"#.to_string()
            } else {
                format!(
                    r#"<a class="btn sm" href="/admin/akun/reset?u={u}">{ikey} Reset Password</a><a class="btn sm danger" href="/admin/akun/hapus?u={u}">{itrash} Hapus</a>"#,
                    u = urlenc(&name),
                    ikey = ico("key"),
                    itrash = ico("trash")
                )
            };
            format!(
                r#"<tr><td data-l="Username"><b>{}</b></td><td data-l="Peran"><span class="role {}">{}</span></td><td class="muted" data-l="Dibuat"><div>{}<div style="font-size:11px">oleh {}</div></div></td><td><div class="acts">{}</div></td></tr>"#,
                esc(&name),
                if role == "super" { "super" } else { "admin" },
                if role == "super" { "Super Admin" } else { "Admin" },
                esc(&fmt_datetime(int(a.get("createdAt")))),
                esc(&str_max(a.get("createdBy"), 20)),
                acts
            )
        })
        .collect();
    let g = d.gate;
    format!(
        r#"<div class="bar"><h2>Akun Admin</h2><a class="btn gold" href="/admin/akun/baru">{iplus} Buat Akun Admin</a></div>
<div class="tw"><table class="stack"><thead><tr><th>Username</th><th>Peran</th><th>Dibuat</th><th></th></tr></thead><tbody>{rows}</tbody></table></div>
<div class="item" style="margin-top:18px"><div><div class="t">{ikey} Kode Akses Panel {gtag}</div><div class="s">{gtext}</div></div><div class="acts"><a class="btn sm gold" href="/admin/gate">{ikey} {glabel}</a></div></div>
<div class="item" style="margin-top:10px"><div><div class="t">{ishield} Sinkron GitHub</div><div class="s">{gh}</div></div></div>"#,
        iplus = ico("plus"),
        rows = rows,
        ikey = ico("key"),
        ishield = ico("shield"),
        gtag = if g.is_some() { r#"<span class="tag ed">Aktif</span>"# } else { r#"<span class="tag del">Belum dipasang</span>"# },
        gtext = match g {
            Some(g) => format!(
                "Halaman admin wajib memakai kode ini. Terakhir diubah {} oleh {}. Mengganti kode membuat semua perangkat lain harus memasukkan kode baru.",
                esc(&fmt_datetime(int(g.get("updatedAt")))),
                esc(&str_max(g.get("updatedBy"), 20))
            ),
            None => "Pasang kode supaya halaman admin tidak bisa dibuka tanpa kode khusus (sangat disarankan).".into(),
        },
        glabel = if g.is_some() { "Ganti Kode" } else { "Pasang Kode" },
        gh = if d.github_sync {
            "Aktif: hapus permanen ikut membersihkan data.json di GitHub."
        } else {
            "Mati: secret GITHUB_TOKEN belum dipasang. Hapus tetap berlaku di website; data.json dibersihkan oleh server game."
        }
    )
}

fn log_body(d: &DashData) -> String {
    let rows: String = d
        .log
        .iter()
        .map(|l| {
            format!(
                r#"<tr><td class="muted" style="white-space:nowrap" data-l="Waktu">{}</td><td data-l="Akun"><b>{}</b></td><td data-l="Jenis">{}</td><td data-l="Detail"><span>{}</span></td></tr>"#,
                esc(&fmt_datetime(int(l.get("t")))),
                esc(&str_max(l.get("user"), 40)),
                esc(&str_max(l.get("action"), 20)),
                esc(&str_max(l.get("detail"), 200))
            )
        })
        .collect();
    format!(
        r#"<div class="bar"><h2>Log Aktivitas</h2></div>{}"#,
        if rows.is_empty() {
            r#"<div class="empty">Belum ada aktivitas.</div>"#.to_string()
        } else {
            format!(r#"<div class="tw log"><table class="stack"><thead><tr><th>Waktu</th><th>Akun</th><th>Jenis</th><th>Detail</th></tr></thead><tbody>{rows}</tbody></table></div>"#)
        }
    )
}

/// Halaman kecil berisi satu form (pengganti modal lama).
pub fn form_page(u: &AdminUser, title: &str, intro: &str, err: &str, action: &str, fields: &str, submit: &str, danger: bool, back: &str) -> String {
    format!(
        r#"{hdr}<div class="panel modal sm" style="margin:0 auto"><h3>{title}</h3>{intro}{err}<form method="post" action="{action}" class="sec" autocomplete="off">{csrf}{fields}<div class="foot"><a class="btn" href="{back}">Batal</a><button class="btn {cls}" type="submit">{submit}</button></div></form></div>"#,
        hdr = admin_header(u),
        title = esc(title),
        intro = if intro.is_empty() { String::new() } else { format!(r#"<p class="muted" style="margin:0;font-size:13px">{}</p>"#, intro) },
        err = msg("err", err),
        action = esc(action),
        csrf = csrf_field(u),
        fields = fields,
        back = esc(back),
        cls = if danger { "danger" } else { "gold" },
        submit = esc(submit)
    )
}

pub fn field(label: &str, name: &str, ty: &str, value: &str, attrs: &str) -> String {
    format!(
        r#"<div><label class="lb" for="f-{n}">{l}</label><input class="in" id="f-{n}" name="{n}" type="{t}" value="{v}" {a}></div>"#,
        n = esc(name),
        l = esc(label),
        t = esc(ty),
        v = esc(value),
        a = attrs
    )
}

// ---------------- editor sesi ----------------

struct Col {
    f: &'static str,
    key: &'static str,
    label: &'static str,
    num: bool,
}
const C_CHAMP: [Col; 4] = [
    Col { f: "rank", key: "rank", label: "Posisi", num: true },
    Col { f: "name", key: "displayName", label: "Nama", num: false },
    Col { f: "pts", key: "points", label: "Poin", num: true },
    Col { f: "uid", key: "userId", label: "UserId", num: true },
];
const C_LIGA: [Col; 3] = [
    Col { f: "name", key: "displayName", label: "Nama", num: false },
    Col { f: "pts", key: "points", label: "Poin Liga", num: true },
    Col { f: "uid", key: "userId", label: "UserId", num: true },
];
const C_TEAM: [Col; 4] = [
    Col { f: "name", key: "name", label: "Tim", num: false },
    Col { f: "color", key: "colorHex", label: "Warna (#hex)", num: false },
    Col { f: "pts", key: "points", label: "Poin", num: true },
    Col { f: "cnt", key: "memberCount", label: "Anggota", num: true },
];
const C_PART: [Col; 2] = [Col { f: "name", key: "displayName", label: "Nama", num: false }, Col { f: "uid", key: "userId", label: "UserId", num: true }];

pub const EXTRA_ROWS: usize = 5;
pub const MAX_ROWS: usize = 300;

fn rows_editor(prefix: &str, title: &str, rows: &[Value], cols: &[Col], extra: usize) -> String {
    let total = (rows.len() + extra).min(MAX_ROWS);
    let head: String = cols.iter().map(|c| format!("<th>{}</th>", esc(c.label))).collect();
    let mut body = String::new();
    for i in 0..total {
        let r = rows.get(i);
        let cells: String = cols
            .iter()
            .map(|c| {
                let v = r.and_then(|r| r.get(c.key)).map(|v| if v.is_null() { String::new() } else { js_string(v) }).unwrap_or_default();
                format!(
                    r#"<td><input class="cell{}" name="{}{}_{}" {} value="{}" aria-label="{}"></td>"#,
                    if c.num { " n" } else { "" },
                    prefix,
                    i,
                    c.f,
                    if c.num { r#"type="number" step="any""# } else { r#"maxlength="64""# },
                    esc(&v),
                    esc(c.label)
                )
            })
            .collect();
        body.push_str(&format!(r#"<tr{}>{cells}</tr>"#, if r.is_none() { r#" class="blank""# } else { "" }));
    }
    format!(
        r#"<div class="sec" data-sec="{prefix}"><h4>{title}</h4><input type="hidden" name="{prefix}_n" value="{total}"><div class="tw"><table><thead><tr>{head}</tr></thead><tbody>{body}</tbody></table></div><p class="muted" style="font-size:11.5px;margin:0">Kosongkan semua kolom pada satu baris untuk menghapus baris itu. Baris kosong di bawah untuk tambahan.</p></div>"#,
        title = esc(title)
    )
}

pub fn session_editor(u: &AdminUser, mode: &str, cur: Option<&Value>, is_new: bool, err: &str, extra: usize) -> String {
    let empty = json!({});
    let s = cur.unwrap_or(&empty);
    let arr = |k: &str| s.get(k).and_then(Value::as_array).cloned().unwrap_or_default();
    let n = int(s.get("sessionNumber"));
    let mut secs = vec![rows_editor("c", "Juara / Finish", &arr("champions"), &C_CHAMP, extra)];
    if mode == "liga" || s.get("ligaPoints").is_some() {
        secs.push(rows_editor("l", "Poin Liga Sesi Ini", &arr("ligaPoints"), &C_LIGA, extra));
    }
    if mode == "team" || s.get("teamData").is_some() {
        secs.push(rows_editor("t", "Tim", &arr("teamData"), &C_TEAM, extra.min(3)));
    }
    secs.push(rows_editor("p", "Peserta", &arr("participants"), &C_PART, extra));
    let name = [str_max(s.get("name"), 64), str_max(s.get("title"), 64)].into_iter().find(|x| !x.is_empty()).unwrap_or_default();
    let map = crate::model::map_of(s).unwrap_or_default();
    let more = format!("/admin/sesi/edit?mode={}&{}extra={}", mode, if is_new { "baru=1&".to_string() } else { format!("n={n}&") }, (extra + 10).min(100));
    format!(
        r#"{hdr}<div class="panel modal" style="margin:0 auto">
<h3>{verb} Sesi {ml}</h3>
<div class="muted" style="font-size:12.5px;margin-top:-8px">{sub}</div>
{err}
<form method="post" action="/admin/sesi/save" autocomplete="off" class="sec">{csrf}
<input type="hidden" name="mode" value="{mode}"><input type="hidden" name="orig" value="{orig}">{newf}
<div class="grid2">
  <div><label class="lb" for="sessNum">Nomor Sesi (Book)</label><input class="cell n" id="sessNum" name="number" type="number" min="1" value="{numv}"></div>
  <div><label class="lb" for="sessName">Nama Sesi (opsional)</label><input class="cell" id="sessName" name="name" maxlength="64" value="{name}" placeholder="Contoh: Final Minggu ke-3"></div>
</div>
<div class="grid2">
  <div><label class="lb" for="sessDate">Tanggal &amp; jam (WIB)</label><input class="cell dt" id="sessDate" name="date" type="datetime-local" value="{date}"></div>
  <div><label class="lb" for="sessMap">Map</label><input class="cell" id="sessMap" name="map" maxlength="48" value="{map}" placeholder="Nama map, mis. Gunung Emas"></div>
</div>
{secs}
<div class="foot"><a class="btn" href="{more}">{iplus} Tambah 10 baris kosong</a><a class="btn" href="/admin?tab=sesi&amp;mode={mode}">Batal</a><button class="btn gold" type="submit">Simpan Perubahan</button></div>
</form></div>"#,
        hdr = admin_header(u),
        verb = if is_new { "Tambah" } else { "Edit" },
        ml = mode_label(mode),
        sub = if is_new { "Sesi baru dibuat dari panel admin".to_string() } else { esc(&fmt_datetime(stamp_key(s))) },
        err = msg("err", err),
        csrf = csrf_field(u),
        mode = mode,
        orig = if is_new { String::new() } else { n.to_string() },
        newf = if is_new { r#"<input type="hidden" name="baru" value="1">"# } else { "" },
        numv = if n > 0 { n.to_string() } else { String::new() },
        name = esc(&name),
        date = esc(&to_local_input(if stamp_key(s) > 0 { stamp_key(s) } else { 0 })),
        map = esc(&map),
        secs = secs.join(""),
        more = esc(&more),
        iplus = ico("plus")
    )
}

/// Bangun JSON sesi dari form editor. `base` = sesi asli (diambil server, bukan dari form)
/// supaya field yang tidak tampil di form (mis. anggota tim) tetap terjaga.
pub fn session_from_form(p: &Params, base: Option<&Value>) -> Value {
    let mut out = base.cloned().unwrap_or_else(|| json!({}));
    if !out.is_object() {
        out = json!({});
    }
    let read = |prefix: &str, cols: &[Col], orig: &[Value]| -> Vec<Value> {
        let total = (p.int(&format!("{prefix}_n")).max(0) as usize).min(MAX_ROWS);
        let mut v = vec![];
        for i in 0..total {
            let mut any = false;
            let mut o = orig.get(i).and_then(Value::as_object).cloned().unwrap_or_default();
            for c in cols {
                let k = format!("{prefix}{i}_{}", c.f);
                let raw = p.str(&k, 64);
                if !raw.is_empty() {
                    any = true;
                }
                if c.num {
                    match p.num(&k) {
                        Some(x) => o.insert(c.key.into(), json!(x)),
                        None => o.remove(c.key),
                    };
                } else {
                    o.insert(c.key.into(), json!(raw));
                }
            }
            if any {
                v.push(Value::Object(o));
            }
        }
        v
    };
    let orig = |k: &str| base.and_then(|b| b.get(k)).and_then(Value::as_array).cloned().unwrap_or_default();
    let has = |prefix: &str| p.has(&format!("{prefix}_n"));
    if has("c") {
        out["champions"] = Value::Array(read("c", &C_CHAMP, &orig("champions")));
    }
    if has("l") {
        out["ligaPoints"] = Value::Array(read("l", &C_LIGA, &orig("ligaPoints")));
    }
    if has("t") {
        out["teamData"] = Value::Array(read("t", &C_TEAM, &orig("teamData")));
    }
    if has("p") {
        out["participants"] = Value::Array(read("p", &C_PART, &orig("participants")));
    }
    let n = p.int("number");
    if n > 0 {
        out["sessionNumber"] = json!(n);
    }
    let name = p.str("name", 64);
    let o = out.as_object_mut().unwrap();
    o.remove("title");
    if name.is_empty() {
        o.remove("name");
    } else {
        o.insert("name".into(), json!(name));
    }
    o.remove("mapName");
    let map = p.str("map", crate::data::MAX_MAP_LEN);
    if map.is_empty() {
        o.remove("map");
    } else {
        o.insert("map".into(), json!(map));
    }
    if let Some(ms) = crate::util::from_local_input(&p.str("date", 20)) {
        o.insert("timestamp".into(), json!(ms / 1000));
    }
    o.remove("badge");
    o.remove("addedByAdmin");
    out
}

pub fn not_allowed(u: &AdminUser) -> String {
    format!(r#"{}<div class="panel main"><div class="empty">Khusus Super Admin.</div></div>"#, admin_header(u))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn form_roundtrip_keeps_hidden_fields() {
        let base = json!({ "sessionNumber": 4, "timestamp": 1793852137, "teamData": [{"name": "A", "points": 3, "members": [{"userId": 1}]}], "participants": [{"userId": 1, "displayName": "X", "team": {"name": "A"}}] });
        let p = Params::parse("number=4&map=Gunung&t_n=2&t0_name=A&t0_pts=5&t0_color=%23ff0000&t1_name=&p_n=2&p0_name=X&p0_uid=1&p1_name=Y&p1_uid=2&date=2026-12-13T16%3A51");
        let s = session_from_form(&p, Some(&base));
        assert_eq!(s["teamData"].as_array().unwrap().len(), 1);
        assert_eq!(s["teamData"][0]["members"][0]["userId"], json!(1));
        assert_eq!(s["teamData"][0]["points"], json!(5.0));
        assert_eq!(s["participants"][0]["team"]["name"], json!("A"));
        assert_eq!(s["participants"][1]["userId"], json!(2.0));
        assert_eq!(s["map"], json!("Gunung"));
        assert_eq!(s["timestamp"], json!(1_797_155_460));
    }

    #[test]
    fn editor_escapes() {
        let u = AdminUser { username: "<x>", role: "admin", csrf: "\"><", seeded: false };
        let s = json!({ "sessionNumber": 1, "name": "\"><script>", "champions": [{"displayName": "<img>"}] });
        let h = session_editor(&u, "normal", Some(&s), false, "<err>", 5);
        assert!(!h.contains("<script>") && !h.contains("<img>") && !h.contains("<err>") && !h.contains("<x>"));
    }
}
