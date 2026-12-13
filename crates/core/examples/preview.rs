//! Render semua halaman publik dari data.json ke folder, untuk cek tampilan tanpa Cloudflare.
//! Pemakaian: cargo run -p aevora-core --example preview -- data.json OUT_DIR
use aevora_core::data::{apply_overlay, normalize_data, Overlay};
use aevora_core::model::Dataset;
use aevora_core::render::{document, public, Head, Q};
use aevora_core::util::Params;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let src = std::fs::read_to_string(&args[1]).expect("data.json");
    let out = std::path::Path::new(&args[2]);
    std::fs::create_dir_all(out).unwrap();
    let mut d: serde_json::Value = serde_json::from_str(&src).unwrap();
    normalize_data(&mut d);
    apply_overlay(&mut d, &Overlay::empty());
    let ds = Dataset::from_value(&d);
    let now = ds.updated_at + 3_600_000;
    let write = |name: &str, p: public::Page| {
        let h = Head { title: &p.title, admin: false, description: &p.description, live_sig: if p.live { public::live_sig(&ds) } else { String::new() } };
        std::fs::write(out.join(name), document(&h, &p.app, 42)).unwrap();
    };
    let q = |s: &str, all: bool| Q::parse(&Params::parse(s), all, "normal");
    write("standings.html", public::page_standings(&ds, &q("mode=normal", false), now));
    write("standings_w.html", public::page_standings(&ds, &q("mode=normal&w=2", false), now));
    write("history.html", public::page_history(&ds, &q("mode=normal", true), now));
    write("maps.html", public::page_maps(&ds, &q("mode=semua", true), now));
    write("players.html", public::page_players(&ds, &q("mode=semua", true), now));
    let s = &ds.mode("normal").sessions[0];
    write("session.html", public::page_session(&ds, "normal", &s.sid(), now).unwrap());
    let uid = s.champions.first().map(|c| c.user_id).unwrap_or(0);
    write("profile.html", public::page_profile(&ds, uid, now).unwrap());
    for v in ["standings", "history", "players"] {
        let b = aevora_core::xlsx::build(&aevora_core::xlsx::sheets_for(&ds, v, &q("mode=normal", true)));
        std::fs::write(out.join(format!("{v}.xlsx")), b).unwrap();
    }
    {
        use aevora_core::render::admin as ra;
        let u = ra::AdminUser { username: "Hanrietsuki", role: "super", csrf: "x", seeded: false };
        let ov = Overlay::empty();
        let mut raw: serde_json::Value = serde_json::from_str(&src).unwrap();
        normalize_data(&mut raw);
        let dd = ra::DashData { tab: "sesi", mode: "normal", raw: &raw, ov: &ov, accounts: &[], gate: None, log: &[], github_sync: false, flash: "saved", err: "" };
        let h = Head { title: "Admin", admin: true, description: "", live_sig: String::new() };
        std::fs::write(out.join("admin.html"), document(&h, &ra::dashboard(&u, &dd), 1)).unwrap();
        let s0 = aevora_core::data::sessions(&raw, "normal")[0].clone();
        std::fs::write(out.join("editor.html"), document(&h, &ra::session_editor(&u, "normal", Some(&s0), false, "", 5), 1)).unwrap();
    }
    println!("ok: {} sesi, minggu terakhir {}", ds.total_sessions(), ds.last_week);
}
