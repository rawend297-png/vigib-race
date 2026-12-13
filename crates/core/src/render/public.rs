//! Halaman publik: Klasemen, Riwayat (per minggu), Hasil Sesi, Statistik Map, Statistik Pemain, Profil.

use super::*;
use crate::model::{map_stats, player_standings, team_standings, week_stats, PlayerRow, Session, TeamRow, UNKNOWN_MAP};
use crate::util::{fmt_date, fmt_datetime, fmt_day, fmt_num, fmt_range, pct, time_ago, DAY_MS};
use std::collections::{BTreeMap, HashSet};

pub struct Page {
    pub title: String,
    pub description: String,
    pub app: String,
    pub live: bool,
}

/// Tanda tangan data untuk auto-refresh: berubah kalau ada sesi baru / data diperbarui.
pub fn live_sig(ds: &Dataset) -> String {
    format!("{}-{}", ds.total_sessions(), ds.updated_at)
}

fn header(ds: &Dataset, tab: &str, q: &Q, now: i64) -> String {
    let fresh = ds.updated_at > 0 && now - ds.updated_at < 7 * DAY_MS;
    let mode_for_tab = |allow_all: bool| -> Q {
        q.with(|x| {
            x.q.clear();
            x.sort = "default".into();
            x.order = "desc".into();
            x.map.clear();
            if !allow_all && x.mode == "semua" {
                x.mode = "liga".into();
            }
        })
    };
    let tabs = [
        ("standings", "Klasemen", "trophy", mode_for_tab(false).href("/")),
        ("history", "Riwayat Sesi", "book", mode_for_tab(true).href("/riwayat")),
        ("maps", "Statistik Map", "map", mode_for_tab(true).href("/map")),
        ("players", "Statistik Pemain", "chart", mode_for_tab(true).href("/pemain")),
    ];
    let mut t = String::new();
    for (k, label, icon, href) in tabs {
        t.push_str(&format!(
            r#"<a class="tab{}" href="{}" data-nav{}>{}{}</a>"#,
            if k == tab { " active" } else { "" },
            esc(&href),
            if k == tab { r#" aria-current="page""# } else { "" },
            ico(icon),
            label
        ));
    }
    t.push_str(&format!(r#"<a class="tab" href="{}" target="_blank" rel="noopener noreferrer">{}Main</a>"#, ROBLOX_GAME_URL, ico("game")));
    format!(
        r#"<header class="panel"><div class="glow"></div>
  <div class="brand"><a href="/" data-nav aria-label="Beranda"><img src="/logo-aevora.png" alt="Logo AEVORA" width="64" height="64"></a>
    <div><div class="title-row"><h1><span class="gold-text">AEVORA</span> RACE</h1>
      <span class="live {lc}" id="live"><span class="dot"></span>{lt}</span></div>
      <p>Klasemen langsung dari <b class="gold">ÆVORA OBSTACLE</b></p></div>
  </div>
  <nav class="tabs" aria-label="Menu">{t}</nav>
</header>"#,
        lc = if fresh { "on" } else { "off" },
        lt = if fresh { "Live" } else { "Update" },
        t = t
    )
}

fn mode_switch(ds: &Dataset, path: &str, q: &Q, allow_all: bool) -> String {
    let mut s = String::new();
    let mut list: Vec<(&str, &str, &str, usize)> = MODE_INFO.iter().map(|(k, l, _, i)| (*k, *l, *i, ds.mode(k).sessions.len())).collect();
    if allow_all {
        list.insert(0, ("semua", "SEMUA", "layers", ds.total_sessions()));
    }
    for (k, label, icon, n) in list {
        let href = q.with(|x| {
            x.mode = k.into();
            x.q.clear();
            x.sort = "default".into();
            x.order = "desc".into();
            x.map.clear();
        });
        s.push_str(&format!(
            r#"<a class="mode{}" href="{}" data-nav>{}{}<span class="count">{}</span></a>"#,
            if q.mode == k { " active" } else { "" },
            esc(&href.href(path)),
            ico(icon),
            label,
            n
        ));
    }
    format!(r#"<div class="modes"><div class="panel">{s}</div></div>"#)
}

fn footer() -> String {
    format!(
        r#"<footer class="panel"><div class="f"><img src="/logo-aevora.png" alt="" width="20" height="20">© 2026 AEVORA Community · ÆVORA OBSTACLE</div>
<div class="f"><span class="live-note" id="livenote">Data diperbarui otomatis</span><span>•</span><a href="{}" target="_blank" rel="noopener noreferrer">Main di Roblox</a><span>•</span><a href="/admin">Admin</a></div></footer>"#,
        ROBLOX_GAME_URL
    )
}

fn week_label(ds: &Dataset, w: i64) -> String {
    if w <= 0 {
        return "Tanpa tanggal".into();
    }
    let s = ds.week_start_of(w);
    format!("Minggu ke-{} · {}", w, fmt_range(s, s + 6 * DAY_MS))
}

/// `<select name="w">` daftar minggu.
fn week_select(ds: &Dataset, mode: &str, cur: i64) -> String {
    let mut o = format!(r#"<option value="0"{}>Semua minggu</option>"#, if cur == 0 { " selected" } else { "" });
    let mut weeks = ds.weeks(mode);
    if cur > 0 && !weeks.contains(&cur) {
        weeks.push(cur);
        weeks.sort_by(|a, b| b.cmp(a));
    }
    for w in weeks {
        o.push_str(&format!(r#"<option value="{w}"{}>{}</option>"#, if w == cur { " selected" } else { "" }, esc(&week_label(ds, w))));
    }
    format!(r#"<div class="fi"><label for="fw">Minggu</label><select id="fw" name="w" data-autosubmit>{o}</select></div>"#)
}

fn hidden(name: &str, v: &str) -> String {
    if v.is_empty() {
        String::new()
    } else {
        format!(r#"<input type="hidden" name="{}" value="{}">"#, esc(name), esc(v))
    }
}

fn filter_sessions<'a>(ds: &'a Dataset, q: &Q) -> Vec<&'a Session> {
    let ml = q.map.to_lowercase();
    ds.sessions_for(&q.mode)
        .into_iter()
        .filter(|s| q.w <= 0 || s.week == q.w)
        .filter(|s| {
            ml.is_empty()
                || match &s.map {
                    Some(m) => m.to_lowercase() == ml,
                    None => ml == UNKNOWN_MAP.to_lowercase(),
                }
        })
        .collect()
}

fn player_link(uid: i64, inner: &str) -> String {
    if uid > 0 {
        format!(r#"<a class="plink" href="/pemain/{uid}" data-nav>{inner}</a>"#)
    } else {
        inner.to_string()
    }
}

fn stats_cards(ds: &Dataset, q: &Q, sessions: &[&Session], leader: Option<(String, String)>, now: i64) -> String {
    let md = ds.mode(&q.mode);
    let uniq: HashSet<i64> = sessions.iter().flat_map(|s| s.participants.iter().map(|p| p.user_id)).collect();
    let updated = if q.mode == "semua" { ds.updated_at } else { md.updated_at.max(0) };
    let (lv, ls) = leader.unwrap_or(("-".into(), "belum ada data".into()));
    let week_sub = if q.w > 0 { week_label(ds, q.w) } else { format!("{} sesi semua mode", ds.total_sessions()) };
    format!(
        r#"<div class="stats">{}{}{}{}</div>"#,
        stat(if q.mode == "team" { "Tim Teratas" } else { "Pemimpin Klasemen" }, &lv, &ls, "crown", "gold"),
        stat(&format!("Sesi {}", mode_long(&q.mode)), &sessions.len().to_string(), &week_sub, "bookmark", "hi"),
        stat("Pembalap Terdata", &uniq.len().to_string(), if q.w > 0 { "peserta minggu ini" } else { "peserta mode ini" }, "users", "sage"),
        stat(
            "Update Terakhir",
            &time_ago(now, updated),
            &md.sent_by.as_ref().map(|s| format!("dikirim {s}")).unwrap_or_else(|| "dari game".into()),
            "refresh",
            "muted"
        ),
    )
}

fn value_of(mode: &str, r: &PlayerRow) -> String {
    if mode == "normal" {
        format!("{}× Juara 1", r.wins)
    } else {
        format!("{} PTS", fmt_num(r.points))
    }
}

fn podium_players(ds: &Dataset, mode: &str, top: &[PlayerRow]) -> String {
    if top.is_empty() {
        return String::new();
    }
    let order = [(top.get(1), 2, 80), (top.first(), 1, 112), (top.get(2), 3, 64)];
    let mut s = String::from(r#"<div class="podium">"#);
    for (d, rank, h) in order {
        let Some(d) = d else {
            s.push_str(r#"<div class="pcol"></div>"#);
            continue;
        };
        let sz = if rank == 1 { 76 } else { 60 };
        s.push_str(&format!(
            r#"<div class="pcol">{}{}<div class="who">{}</div><div class="val">{}</div><div class="step{}" style="height:{h}px"><span class="gold-text">{rank}</span></div></div>"#,
            if rank == 1 { ico_c("crown", "crown") } else { String::new() },
            player_link(d.user_id, &avatar(ds, d.user_id, &d.name, sz, rank == 1)),
            player_link(d.user_id, &esc(&d.name)),
            esc(&value_of(mode, d)),
            if rank == 1 { " first" } else { "" }
        ));
    }
    s.push_str("</div>");
    s
}

fn podium_teams(top: &[TeamRow]) -> String {
    if top.is_empty() {
        return String::new();
    }
    let order = [(top.get(1), 2, 80), (top.first(), 1, 112), (top.get(2), 3, 64)];
    let mut s = String::from(r#"<div class="podium">"#);
    for (d, rank, h) in order {
        let Some(d) = d else {
            s.push_str(r#"<div class="pcol"></div>"#);
            continue;
        };
        let sz = if rank == 1 { 76 } else { 60 };
        s.push_str(&format!(
            r#"<div class="pcol">{}<div class="team-av" style="width:{sz}px;height:{sz}px;background:{c}33;color:{c}">{}</div><div class="who">{}</div><div class="val">{} PTS</div><div class="step{}" style="height:{h}px"><span class="gold-text">{rank}</span></div></div>"#,
            if rank == 1 { ico_c("crown", "crown") } else { String::new() },
            esc(&d.name.chars().take(2).collect::<String>().to_uppercase()),
            esc(&d.name),
            fmt_num(d.points),
            if rank == 1 { " first" } else { "" },
            c = esc(&d.color)
        ));
    }
    s.push_str("</div>");
    s
}

fn sort_rows(rows: &mut [PlayerRow], key: &str, asc: bool) {
    rows.sort_by(|a, b| {
        let o = match key {
            "points" => a.points.partial_cmp(&b.points).unwrap_or(std::cmp::Ordering::Equal),
            "wins" => a.wins.cmp(&b.wins),
            "podiums" => a.podiums.cmp(&b.podiums),
            "finishes" => a.finishes.cmp(&b.finishes),
            "sessions" => a.sessions.cmp(&b.sessions),
            "winrate" => a.win_rate().partial_cmp(&b.win_rate()).unwrap_or(std::cmp::Ordering::Equal),
            "finishrate" => a.finish_rate().partial_cmp(&b.finish_rate()).unwrap_or(std::cmp::Ordering::Equal),
            // posisi rata-rata: kecil = bagus, tanpa finish ditaruh paling bawah
            "avgrank" => b.avg_rank().unwrap_or(9999.0).partial_cmp(&a.avg_rank().unwrap_or(9999.0)).unwrap_or(std::cmp::Ordering::Equal),
            "name" => b.name.to_lowercase().cmp(&a.name.to_lowercase()),
            _ => std::cmp::Ordering::Equal,
        };
        let o = if asc { o } else { o.reverse() };
        o.then(a.rank.cmp(&b.rank))
    });
}

fn matches_q(q: &str, name: &str, id: i64) -> bool {
    q.is_empty() || name.to_lowercase().contains(&q.to_lowercase()) || id.to_string().contains(q)
}

// ============================== Klasemen ==============================

pub fn page_standings(ds: &Dataset, q: &Q, now: i64) -> Page {
    let mode = q.mode.as_str();
    let sessions = filter_sessions(ds, &q.with(|x| x.map.clear()));
    let board = if q.w == 0 { ds.mode(mode).liga_lb.as_deref() } else { None };
    let mut app = String::new();
    let (head_html, table, podium, leader, n_rows, sorts): (String, String, String, Option<(String, String)>, usize, Vec<(&str, &str)>);
    if mode == "team" {
        let ranked = team_standings(&sessions);
        leader = ranked.first().map(|t| (t.name.clone(), format!("{} PTS", fmt_num(t.points))));
        podium = podium_teams(&ranked[..ranked.len().min(3)]);
        let mut rows: Vec<&TeamRow> = ranked.iter().filter(|t| q.q.is_empty() || t.name.to_lowercase().contains(&q.q.to_lowercase())).collect();
        let asc = q.order == "asc";
        match q.sort.as_str() {
            "wins" => rows.sort_by(|a, b| if asc { a.wins.cmp(&b.wins) } else { b.wins.cmp(&a.wins) }.then(a.rank.cmp(&b.rank))),
            "sessions" => rows.sort_by(|a, b| if asc { a.sessions.cmp(&b.sessions) } else { b.sessions.cmp(&a.sessions) }.then(a.rank.cmp(&b.rank))),
            _ if asc => rows.reverse(),
            _ => {}
        }
        n_rows = rows.len();
        sorts = vec![("default", "Total Poin"), ("wins", "Menang Sesi"), ("sessions", "Sesi Diikuti")];
        head_html = r#"<tr><th style="width:56px" data-sort="n">Rank</th><th class="l" data-sort="s">Tim</th><th class="hm" data-sort="n">Sesi</th><th data-sort="n">Menang 🏆</th><th class="hm" data-sort="n">Anggota</th><th class="r" data-sort="n">Total Poin</th></tr>"#.into();
        table = rows
            .iter()
            .map(|r| {
                format!(
                    r#"<tr data-s="{s}"><td data-v="{rk}">{rb}</td><td class="l" data-v="{s}"><div class="who-cell"><span class="tbar" style="background:{c}"></span><span class="nm">{n}</span></div></td><td class="muted hm" data-v="{se}">{se}</td><td data-v="{w}"><b class="gold">{w}</b></td><td class="muted hm" data-v="{m}">{m}</td><td class="r" data-v="{p}"><span class="pts">{pf} <small>PTS</small></span></td></tr>"#,
                    s = esc(&r.name.to_lowercase()),
                    rk = r.rank,
                    rb = rank_badge(r.rank),
                    c = esc(&r.color),
                    n = esc(&r.name),
                    se = r.sessions,
                    w = r.wins,
                    m = r.members,
                    p = r.points,
                    pf = fmt_num(r.points)
                )
            })
            .collect();
    } else {
        let ranked = player_standings(mode, &sessions, board);
        leader = ranked.first().map(|r| (r.name.clone(), value_of(mode, r)));
        podium = podium_players(ds, mode, &ranked[..ranked.len().min(3)]);
        let mut rows: Vec<PlayerRow> = ranked.iter().filter(|r| matches_q(&q.q, &r.name, r.user_id)).cloned().collect();
        let key = if q.sort == "default" { if mode == "normal" { "wins" } else { "points" } } else { q.sort.as_str() };
        if q.sort != "default" || q.order == "asc" {
            sort_rows(&mut rows, key, q.order == "asc");
        }
        n_rows = rows.len();
        sorts = if mode == "liga" {
            vec![("default", "Total Poin"), ("wins", "Juara 1"), ("podiums", "Podium (Top 3)"), ("sessions", "Sesi Diikuti")]
        } else {
            vec![("default", "Juara 1"), ("podiums", "Podium (Top 3)"), ("finishes", "Total Finish"), ("sessions", "Sesi Diikuti")]
        };
        head_html = format!(
            r#"<tr><th style="width:56px" data-sort="n">Rank</th><th class="l" data-sort="s">Pembalap</th><th class="hm" data-sort="n">Sesi Diikuti</th><th data-sort="n">Juara 1 🏆</th><th class="hm" data-sort="n">Podium 🥇🥈🥉</th><th class="r" data-sort="n">{}</th></tr>"#,
            if mode == "liga" { "Poin Liga" } else { "Total Finish" }
        );
        table = rows
            .iter()
            .map(|r| {
                let (val, unit) = if mode == "liga" { (r.points, "PTS") } else { (r.finishes as f64, "FINISH") };
                format!(
                    r#"<tr data-s="{s}"><td data-v="{rk}">{rb}</td><td class="l" data-v="{nl}"><a class="plink who-cell" href="/pemain/{uid}" data-nav>{av}<div style="min-width:0"><div class="nm">{n}</div><div class="sub">ID: {uid}</div></div></a></td><td class="muted hm" data-v="{se}">{se}</td><td data-v="{w}"><b class="gold">{w}</b></td><td class="muted hm" data-v="{po}">{po}</td><td class="r" data-v="{val}"><span class="pts">{vf} <small>{unit}</small></span></td></tr>"#,
                    s = esc(&format!("{} {}", r.name.to_lowercase(), r.user_id)),
                    nl = esc(&r.name.to_lowercase()),
                    rk = r.rank,
                    rb = rank_badge(r.rank),
                    uid = r.user_id,
                    av = avatar(ds, r.user_id, &r.name, 36, false),
                    n = esc(&r.name),
                    se = r.sessions,
                    w = r.wins,
                    po = r.podiums,
                    val = val,
                    vf = fmt_num(val),
                    unit = unit
                )
            })
            .collect();
    }
    let mi = mode_long(mode);
    app.push_str(&header(ds, "standings", q, now));
    app.push_str(&mode_switch(ds, "/", q, false));
    app.push_str(&stats_cards(ds, q, &sessions, leader, now));
    let sort_opts: String = sorts.iter().map(|(v, l)| format!(r#"<option value="{v}"{}>{l}</option>"#, if q.sort == *v { " selected" } else { "" })).collect();
    let flip = q.with(|x| x.order = if x.order == "asc" { "desc".into() } else { "asc".into() });
    let xls = format!(
        "/export.xlsx?view=standings&mode={}&w={}&q={}&sort={}&order={}",
        urlenc(mode),
        q.w,
        urlenc(&q.q),
        urlenc(&q.sort),
        urlenc(&q.order)
    );
    let body = if n_rows == 0 {
        format!(
            r#"<tr><td colspan="6">{}</td></tr>"#,
            empty(&if !q.q.is_empty() {
                format!("Tidak ada hasil untuk \"{}\".", q.q)
            } else if q.w > 0 {
                format!("Belum ada sesi {mi} di minggu ini.")
            } else {
                format!("Belum ada data {mi}. Kirim dari dalam game dengan tombol Kirim W.")
            })
        )
    } else {
        table
    };
    let note = if mode == "liga" {
        if q.w > 0 {
            "Poin liga dari sesi di minggu ini saja"
        } else {
            "Total poin liga akumulatif"
        }
    } else if mode == "team" {
        "Jumlah poin tim dari semua sesi"
    } else {
        "Diurutkan dari jumlah Juara 1"
    };
    app.push_str(&format!(
        r#"<main class="panel main">
<div class="main-head"><h2>{icon}Klasemen {mi}{wk}</h2><span class="muted" style="font-size:12px">{note}</span></div>
{podium}
<div class="gold-line"></div>
<form class="filters" method="get" action="/" data-nav role="search">
  {hmode}
  <div class="search">{isearch}<input id="q" name="q" type="search" value="{qv}" maxlength="64" autocomplete="off" placeholder="{ph}" data-filter="tbl" aria-label="Cari"></div>
  <div class="ctrl fbar">
    {wsel}
    <div class="fi"><label for="sort">Urutkan</label><select id="sort" name="sort" data-autosubmit>{sort_opts}</select></div>
    {horder}
    <a class="ibtn" href="{flip}" data-nav title="Ubah urutan" aria-label="Ubah urutan">{iorder}</a>
    <button class="ghost-btn nojs-only" type="submit">Terapkan</button>
    <a class="xbtn gold-btn" href="{xls}" download title="Unduh tabel ini sebagai Excel">{ixls}Download Excel</a>
  </div>
</form>
<div class="tbl-wrap"><table id="tbl"><thead>{head_html}</thead><tbody>{body}</tbody></table></div>
</main>"#,
        icon = ico(mode_icon(mode)),
        mi = mi,
        wk = if q.w > 0 { format!(r#" <span class="wk">Minggu ke-{}</span>"#, q.w) } else { String::new() },
        note = note,
        podium = podium,
        hmode = hidden("mode", mode),
        horder = hidden("order", if q.order == "asc" { "asc" } else { "" }),
        isearch = ico("search"),
        qv = esc(&q.q),
        ph = if mode == "team" { "Cari nama tim..." } else { "Cari nama pembalap atau UserId..." },
        wsel = week_select(ds, mode, q.w),
        sort_opts = sort_opts,
        flip = esc(&flip.href("/")),
        iorder = ico(if q.order == "asc" { "up" } else { "down" }),
        xls = esc(&xls),
        ixls = ico("xls"),
        head_html = head_html,
        body = body
    ));
    app.push_str(&footer());
    Page {
        title: format!("Klasemen {} · AEVORA Race", mi),
        description: "Klasemen langsung AEVORA Race dari ÆVORA OBSTACLE.".into(),
        app,
        live: true,
    }
}

// ============================== Riwayat ==============================

fn session_card(ds: &Dataset, s: &Session, _show_mode: bool) -> String {
    let mut champs = String::new();
    for c in s.champions.iter().take(9) {
        champs.push_str(&format!(
            r#"<div class="champ{}"><span class="md">{}</span>{}<span class="nm">{}</span>{}</div>"#,
            if c.rank == 1 { " first" } else { "" },
            medal(c.rank),
            avatar(ds, c.user_id, &c.name, 32, false),
            esc(&c.name),
            match (s.mode, c.points) {
                ("liga", Some(p)) => format!(r#"<span class="plus">+{}</span>"#, fmt_num(p)),
                _ => String::new(),
            }
        ));
    }
    let teams: String = s
        .teams
        .iter()
        .enumerate()
        .map(|(i, t)| {
            format!(
                r#"<span class="chip"><span class="dotc" style="background:{}"></span><b>#{} {}</b><span class="gold" style="font-weight:600">{} PTS</span></span>"#,
                esc(&t.color),
                i + 1,
                esc(&t.name),
                fmt_num(t.points)
            )
        })
        .collect();
    let more = s.champions.len().saturating_sub(9);
    format!(
        r#"<article class="sess">
<div class="sess-top"><div class="who-cell"><div class="sess-no gold-btn">#{badge}</div>
  <div><div style="font-weight:700">{title}<span class="tagm">{ml}</span></div>
  <div class="meta"><span class="sub" style="display:flex;align-items:center;gap:4px">{ical}{date}</span>{wk}<span class="mapt">{imap}{map}</span></div></div></div>
  <span class="muted" style="font-size:12px">{np} peserta · {nc} finish{nt}</span></div>
{teams}
{champs}
<a class="more" href="/sesi/{mode}/{sid}" data-nav>Lihat hasil lengkap{more}{iright}</a>
</article>"#,
        badge = s.badge,
        title = esc(&s.title),
        ml = mode_label(s.mode),
        ical = ico("calendar"),
        date = esc(&fmt_datetime(s.key)),
        wk = if s.week > 0 { format!(r#"<span class="wk">Minggu ke-{}</span>"#, s.week) } else { String::new() },
        imap = ico("map"),
        map = esc(s.map_label()),
        np = s.participants.len(),
        nc = s.champions.len(),
        nt = if s.teams.is_empty() { String::new() } else { format!(" · {} tim", s.teams.len()) },
        teams = if teams.is_empty() { String::new() } else { format!(r#"<div class="chips">{teams}</div>"#) },
        champs = if s.champions.is_empty() {
            r#"<div class="muted" style="font-size:12px;font-style:italic">Tidak ada yang finish.</div>"#.to_string()
        } else {
            format!(r#"<div class="champs">{champs}</div>"#)
        },
        mode = s.mode,
        sid = esc(&s.sid()),
        more = if more > 0 { format!(" (+{more} finish lagi)") } else { String::new() },
        iright = ico("right")
    )
}

fn map_select(ds: &Dataset, mode: &str, cur: &str) -> String {
    let mut o = format!(r#"<option value=""{}>Semua map</option>"#, if cur.is_empty() { " selected" } else { "" });
    let mut maps = ds.maps(mode);
    maps.push(UNKNOWN_MAP.into());
    for m in maps {
        o.push_str(&format!(r#"<option value="{v}"{s}>{v}</option>"#, v = esc(&m), s = if m.to_lowercase() == cur.to_lowercase() { " selected" } else { "" }));
    }
    format!(r#"<div class="fi"><label for="fm">Map</label><select id="fm" name="map" data-autosubmit>{o}</select></div>"#)
}

pub fn page_history(ds: &Dataset, q: &Q, now: i64) -> Page {
    let sessions = filter_sessions(ds, q);
    let mut app = header(ds, "history", q, now);
    app.push_str(&mode_switch(ds, "/riwayat", q, true));
    let all_for_mode = filter_sessions(ds, &q.with(|x| {
        x.w = 0;
        x.map.clear();
    }));
    // ringkasan per minggu
    let weeks = week_stats(ds, &all_for_mode);
    let mut wtable = String::new();
    for w in &weeks {
        let top = w.top_winner().map(|(u, n, c)| player_link(u, &format!(r#"<span class="nm">{}</span> <span class="muted">({c}×)</span>"#, esc(n)))).unwrap_or_else(|| "-".into());
        let top_map = w.maps.iter().max_by_key(|(_, n)| **n).map(|(m, n)| format!("{} ({n})", m)).unwrap_or_else(|| "-".into());
        wtable.push_str(&format!(
            r#"<tr{cur}><td class="l" data-v="{wk}"><a href="{href}" data-nav><b class="gold">Minggu ke-{wk}</b></a><div class="sub">{range}</div></td><td data-v="{ns}">{ns}</td><td class="hm" data-v="{np}">{np}</td><td class="l">{top}</td><td class="l hm">{tm}</td></tr>"#,
            cur = if q.w == w.week { r#" style="background:rgba(232,190,92,.08)""# } else { "" },
            wk = w.week,
            href = esc(&q.with(|x| x.w = w.week).href("/riwayat")),
            range = esc(&fmt_range(w.start_ms, w.start_ms + 6 * DAY_MS)),
            ns = w.sessions,
            np = w.players.len(),
            top = top,
            tm = esc(&top_map)
        ));
    }
    // grup per minggu
    let mut groups: BTreeMap<i64, Vec<&Session>> = BTreeMap::new();
    for s in &sessions {
        groups.entry(s.week).or_default().push(s);
    }
    let mut list = String::new();
    for (w, ss) in groups.iter().rev() {
        let winners: HashSet<i64> = ss.iter().filter_map(|s| s.winner().map(|c| c.user_id)).collect();
        list.push_str(&format!(
            r#"<div class="week-h" id="minggu-{w}"><h3>{ical}{label}</h3><span class="r">{n} sesi · {nw} juara berbeda</span></div>"#,
            ical = ico("calendar"),
            label = esc(&week_label(ds, *w)),
            n = ss.len(),
            nw = winners.len()
        ));
        for s in ss {
            list.push_str(&session_card(ds, s, q.mode == "semua"));
        }
    }
    let mi = mode_long(&q.mode);
    let xls = format!("/export.xlsx?view=history&mode={}&w={}&map={}", urlenc(&q.mode), q.w, urlenc(&q.map));
    app.push_str(&format!(
        r#"<main class="panel main">
<div class="main-head"><h2>{ibook}Riwayat Sesi · {mi}</h2><span class="muted" style="font-size:12px">{n} sesi tercatat{wk}</span></div>
<form class="fbar" method="get" action="/riwayat" data-nav>
  {hmode}{wsel}{msel}
  <button class="ghost-btn nojs-only" type="submit">Terapkan</button>
  {reset}
  <a class="xbtn gold-btn" href="{xls}" download>{ixls}Download Excel</a>
</form>
{wsum}
<div style="display:flex;flex-direction:column;gap:12px">{list}</div>
</main>"#,
        ibook = ico("book"),
        mi = mi,
        n = sessions.len(),
        wk = if q.w > 0 { format!(" · Minggu ke-{}", q.w) } else { String::new() },
        hmode = hidden("mode", &q.mode),
        wsel = week_select(ds, &q.mode, q.w),
        msel = map_select(ds, &q.mode, &q.map),
        reset = if q.w > 0 || !q.map.is_empty() {
            format!(r#"<a class="ghost-btn" href="{}" data-nav>{} Reset filter</a>"#, esc(&q.with(|x| { x.w = 0; x.map.clear(); }).href("/riwayat")), ico("x"))
        } else {
            String::new()
        },
        xls = esc(&xls),
        ixls = ico("xls"),
        wsum = if weeks.is_empty() {
            String::new()
        } else {
            format!(
                r#"<details class="card" {open}><summary style="cursor:pointer;font-weight:700">{ical} Rekap per minggu ({nw} minggu)</summary><div class="tbl-wrap" style="margin-top:10px"><table id="wtbl"><thead><tr><th class="l" data-sort="n">Minggu</th><th data-sort="n">Sesi</th><th class="hm" data-sort="n">Pemain</th><th class="l">Juara terbanyak</th><th class="l hm">Map terbanyak</th></tr></thead><tbody>{wtable}</tbody></table></div></details>"#,
                open = if q.w == 0 { "open" } else { "" },
                ical = ico("calendar"),
                nw = weeks.len(),
                wtable = wtable
            )
        },
        list = if sessions.is_empty() { empty(&format!("Belum ada sesi {mi} untuk filter ini.")) } else { list }
    ));
    app.push_str(&footer());
    Page { title: format!("Riwayat Sesi {} · AEVORA Race", mi), description: "Riwayat dan hasil setiap sesi AEVORA Race per minggu.".into(), app, live: true }
}

// ============================== Detail sesi ==============================

pub fn page_session(ds: &Dataset, mode: &str, sid: &str, now: i64) -> Option<Page> {
    let s = ds.find_session(mode, sid)?;
    let q = Q { mode: mode.into(), sort: "default".into(), order: "desc".into(), ..Default::default() };
    let list = &ds.mode(mode).sessions; // terbaru dulu
    let idx = list.iter().position(|x| x.sid() == s.sid()).unwrap_or(0);
    let newer = if idx > 0 { list.get(idx - 1) } else { None };
    let older = list.get(idx + 1);
    let finished: HashSet<i64> = s.champions.iter().map(|c| c.user_id).collect();
    let mut rows = String::new();
    for c in &s.champions {
        let team = s.participants.iter().find(|p| p.user_id == c.user_id).and_then(|p| p.team.clone());
        rows.push_str(&format!(
            r#"<tr data-s="{sl}"><td data-v="{rk}">{rb}</td><td class="l" data-v="{nl}"><a class="plink who-cell" href="/pemain/{uid}" data-nav>{av}<div style="min-width:0"><div class="nm">{n}</div><div class="sub">ID: {uid}{team}</div></div></a></td>{pts}</tr>"#,
            sl = esc(&format!("{} {}", c.name.to_lowercase(), c.user_id)),
            rk = c.rank,
            rb = if c.rank > 0 { rank_badge(c.rank as usize) } else { "-".into() },
            nl = esc(&c.name.to_lowercase()),
            uid = c.user_id,
            av = avatar(ds, c.user_id, &c.name, 36, c.rank == 1),
            n = esc(&c.name),
            team = team.map(|(t, _)| format!(" · Tim {}", esc(&t))).unwrap_or_default(),
            pts = match c.points {
                Some(p) => format!(r#"<td class="r" data-v="{p}"><span class="pts">{} <small>PTS</small></span></td>"#, fmt_num(p)),
                None => r#"<td class="r" data-v="0"><span class="muted">-</span></td>"#.into(),
            }
        ));
    }
    let dnf: String = s.participants.iter().filter(|p| !finished.contains(&p.user_id)).map(|p| format!(r#"<a class="plink" href="/pemain/{}" data-nav><span>{}</span></a>"#, p.user_id, esc(&p.name))).collect();
    let teams: String = s
        .teams
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let members: String = {
                let mut m = t.member_list.clone();
                m.sort_by_key(|x| x.position);
                m.iter().map(|x| format!(r#"<div class="sub">{} · {} pts</div>"#, esc(&x.name), fmt_num(x.points))).collect()
            };
            format!(
                r#"<div class="card"><div class="who-cell"><span class="tbar" style="background:{}"></span><div><b>#{} {}</b><div class="gold" style="font-weight:700">{} PTS · {} anggota</div>{}</div></div></div>"#,
                esc(&t.color),
                i + 1,
                esc(&t.name),
                fmt_num(t.points),
                t.members,
                members
            )
        })
        .collect();
    let link = |x: Option<&Session>, label: &str, icon: &str, right: bool| match x {
        Some(x) => format!(
            r#"<a class="ghost-btn" href="/sesi/{}/{}" data-nav>{}{} #{} · {}{}</a>"#,
            x.mode,
            esc(&x.sid()),
            if right { String::new() } else { ico(icon) },
            label,
            x.badge,
            esc(&x.title),
            if right { ico(icon) } else { String::new() }
        ),
        None => "<span></span>".into(),
    };
    let fin_rate = pct(s.champions.len() as f64, s.participants.len() as f64);
    let mut app = header(ds, "history", &q, now);
    app.push_str(&format!(
        r#"<main class="panel main">
<div class="pager">{back}{older}{newer}</div>
<div class="main-head"><h2>{ibook}{title} <span class="tagm">{ml}</span></h2><span class="sess-no gold-btn" title="Badge sesi">#{badge}</span></div>
<div class="detail-grid">
  <section class="card"><h3>{itrophy}Hasil Akhir</h3>
    {table}
    {dnf}
  </section>
  <aside style="display:flex;flex-direction:column;gap:14px">
    <section class="card"><h3>{ical}Info Sesi</h3><dl class="kv">
      <dt>Tanggal</dt><dd>{day}</dd>
      <dt>Jam</dt><dd>{dt}</dd>
      <dt>Minggu</dt><dd>{wk}</dd>
      <dt>Map</dt><dd>{map}</dd>
      <dt>Mode</dt><dd>{mlong}</dd>
      <dt>Nomor Book</dt><dd>{book}</dd>
      <dt>Peserta</dt><dd>{np}</dd>
      <dt>Finish</dt><dd>{nc} ({fin_rate})</dd>
    </dl></section>
    {teams}
  </aside>
</div>
</main>"#,
        back = format!(r#"<a class="ghost-btn" href="{}" data-nav>{} Semua riwayat</a>"#, esc(&q.with(|x| x.w = s.week.max(0)).href("/riwayat")), ico("left")),
        older = link(older, "Sebelumnya", "left", false),
        newer = link(newer, "Berikutnya", "right", true),
        ibook = ico("book"),
        title = esc(&s.title),
        ml = mode_label(mode),
        badge = s.badge,
        itrophy = ico("trophy"),
        table = if s.champions.is_empty() {
            r#"<p class="muted" style="font-style:italic">Tidak ada yang finish di sesi ini.</p>"#.to_string()
        } else {
            format!(r#"<div class="tbl-wrap"><table id="tbl"><thead><tr><th style="width:56px" data-sort="n">Posisi</th><th class="l" data-sort="s">Pembalap</th><th class="r" data-sort="n">Poin</th></tr></thead><tbody>{rows}</tbody></table></div>"#)
        },
        dnf = if dnf.is_empty() { String::new() } else { format!(r#"<h3 style="margin-top:16px">{} Tidak finish ({})</h3><div class="dnf">{}</div>"#, ico("x"), s.participants.len() - s.participants.iter().filter(|p| finished.contains(&p.user_id)).count(), dnf) },
        ical = ico("calendar"),
        day = esc(&fmt_day(s.key)),
        dt = esc(&fmt_datetime(s.key)),
        wk = if s.week > 0 { format!(r#"<a href="{}" data-nav class="wk">Minggu ke-{}</a>"#, esc(&q.with(|x| x.w = s.week).href("/riwayat")), s.week) } else { "-".into() },
        map = match &s.map {
            Some(m) => format!(r#"<a class="mapt" href="{}" data-nav>{}{}</a>"#, esc(&q.with(|x| x.mode = mode.into()).href("/map")), ico("map"), esc(m)),
            None => format!(r#"<span class="muted">{}</span>"#, UNKNOWN_MAP),
        },
        mlong = mode_long(mode),
        book = if s.book > 0 { s.book.to_string() } else { s.number.to_string() },
        np = s.participants.len(),
        nc = s.champions.len(),
        fin_rate = fin_rate,
        teams = if teams.is_empty() { String::new() } else { format!(r#"<section class="card"><h3>{}Tim</h3><div style="display:flex;flex-direction:column;gap:10px">{}</div></section>"#, ico("users"), teams) }
    ));
    app.push_str(&footer());
    Some(Page {
        title: format!("{} · {} · AEVORA Race", s.title, mode_long(mode)),
        description: format!("Hasil lengkap {} ({}) AEVORA Race.", s.title, mode_long(mode)),
        app,
        live: false,
    })
}

// ============================== Statistik Map ==============================

pub fn page_maps(ds: &Dataset, q: &Q, now: i64) -> Page {
    let sessions = filter_sessions(ds, &q.with(|x| x.map.clear()));
    let maps = map_stats(&sessions);
    let known: Vec<_> = maps.iter().filter(|m| m.known).collect();
    let max = maps.iter().map(|m| m.sessions).max().unwrap_or(1).max(1);
    let mut app = header(ds, "maps", q, now);
    app.push_str(&mode_switch(ds, "/map", q, true));
    let total_players: HashSet<i64> = sessions.iter().flat_map(|s| s.participants.iter().map(|p| p.user_id)).collect();
    let fav = known.first().map(|m| (m.name.clone(), format!("{} sesi", m.sessions)));
    let hardest = known.iter().filter(|m| m.participants >= 5).min_by(|a, b| a.finish_rate().partial_cmp(&b.finish_rate()).unwrap_or(std::cmp::Ordering::Equal));
    app.push_str(&format!(
        r#"<div class="stats">{}{}{}{}</div>"#,
        stat("Map Tercatat", &known.len().to_string(), &format!("{} sesi dianalisis", sessions.len()), "map", "gold"),
        stat("Paling Sering", &fav.as_ref().map(|f| f.0.clone()).unwrap_or("-".into()), &fav.map(|f| f.1).unwrap_or("belum ada data map".into()), "flag", "hi"),
        stat(
            "Paling Sulit",
            &hardest.map(|m| m.name.clone()).unwrap_or("-".into()),
            &hardest.map(|m| format!("finish {}", pct(m.finishers as f64, m.participants as f64))).unwrap_or("butuh lebih banyak data".into()),
            "target",
            "sage"
        ),
        stat("Pembalap", &total_players.len().to_string(), "pernah ikut di filter ini", "users", "muted"),
    ));
    let bars: String = maps
        .iter()
        .map(|m| {
            format!(
                r#"<div class="bar-row" title="{t}"><span class="lbl">{n}</span><div class="bar-track"><div class="bar-fill{c}" style="width:{w:.1}%"></div></div><span class="n">{s}</span></div>"#,
                t = esc(&format!("{}: {} sesi, rata-rata {:.1} peserta, finish {}", m.name, m.sessions, m.avg_participants(), pct(m.finishers as f64, m.participants as f64))),
                n = esc(&m.name),
                c = if m.known { "" } else { " sage" },
                w = (m.sessions as f64 / max as f64 * 100.0).max(2.0),
                s = m.sessions
            )
        })
        .collect();
    let cards: String = maps
        .iter()
        .enumerate()
        .map(|(i, m)| {
            let winners: String = m
                .top_winners(3)
                .iter()
                .map(|(u, n, c)| format!(r#"<a href="/pemain/{u}" data-nav>{}<span class="nm">{}</span><span class="c">{}× menang</span></a>"#, avatar(ds, *u, n, 26, false), esc(n), c))
                .collect();
            let modes: String = m.modes.iter().map(|(k, n)| format!(r#"<span class="tagm">{} {}</span>"#, mode_label(k), n)).collect();
            let riwayat = q.with(|x| x.map = if m.known { m.name.clone() } else { UNKNOWN_MAP.into() });
            format!(
                r#"<article class="card mapcard"><span class="rk">#{rk}</span><h3>{imap}{name}</h3>
<div class="big">{s} <span class="muted" style="font-size:12px;font-family:var(--sans)">sesi</span></div>
<div class="mini"><div><b>{avg:.1}</b><span>rata² peserta</span></div><div><b>{fr}</b><span>finish rate</span></div><div><b>{np}</b><span>pemain unik</span></div></div>
<div class="sub" style="margin-bottom:8px">Pertama {first} · Terakhir {last}</div>
<div style="display:flex;gap:4px;flex-wrap:wrap;margin-bottom:10px">{modes}</div>
<div class="winners">{winners}</div>
<a class="more gold" style="display:inline-flex;margin-top:10px;font-size:12px;font-weight:700;text-decoration:none" href="{href}" data-nav>Lihat sesi di map ini {iright}</a>
</article>"#,
                rk = i + 1,
                imap = ico("map"),
                name = esc(&m.name),
                s = m.sessions,
                avg = m.avg_participants(),
                fr = pct(m.finishers as f64, m.participants as f64),
                np = m.players.len(),
                first = esc(&fmt_date(m.first_ms)),
                last = esc(&fmt_date(m.last_ms)),
                modes = modes,
                winners = if winners.is_empty() { r#"<span class="muted" style="font-size:12px">Belum ada juara</span>"#.to_string() } else { winners },
                href = esc(&riwayat.href("/riwayat")),
                iright = ico("right")
            )
        })
        .collect();
    let notice = if known.is_empty() && !sessions.is_empty() {
        r#"<div class="notice"><b>Belum ada data map.</b> Sesi lama belum menyimpan nama map. Admin bisa mengisi map setiap sesi di Panel Admin → Edit sesi, dan server Roblox bisa mengirim field <code>"map": "Nama Map"</code> di setiap sesi Book supaya tercatat otomatis.</div>"#
    } else {
        ""
    };
    app.push_str(&format!(
        r#"<main class="panel main">
<div class="main-head"><h2>{imap}Statistik Map · {mi}</h2><span class="muted" style="font-size:12px">{wk}</span></div>
<form class="fbar" method="get" action="/map" data-nav>{hmode}{wsel}<button class="ghost-btn nojs-only" type="submit">Terapkan</button></form>
{notice}
{bars}
<div class="grid-cards">{cards}</div>
</main>"#,
        imap = ico("map"),
        mi = mode_long(&q.mode),
        wk = if q.w > 0 { week_label(ds, q.w) } else { "Semua minggu".into() },
        hmode = hidden("mode", &q.mode),
        wsel = week_select(ds, &q.mode, q.w),
        notice = notice,
        bars = if maps.is_empty() { String::new() } else { format!(r#"<section class="card"><h3>{}Jumlah sesi per map</h3><div class="bars">{}</div></section>"#, ico("chart"), bars) },
        cards = if maps.is_empty() { empty("Belum ada sesi untuk filter ini.") } else { cards }
    ));
    app.push_str(&footer());
    Page { title: "Statistik Map · AEVORA Race".into(), description: "Statistik setiap map AEVORA Race: jumlah sesi, finish rate, dan juara terbanyak.".into(), app, live: true }
}

// ============================== Statistik Pemain ==============================

pub fn page_players(ds: &Dataset, q: &Q, now: i64) -> Page {
    let sessions = filter_sessions(ds, &q.with(|x| x.map.clear()));
    let mode = q.mode.as_str();
    let ranked = player_standings(if mode == "semua" { "normal" } else { mode }, &sessions, None);
    let mut rows: Vec<PlayerRow> = ranked.iter().filter(|r| matches_q(&q.q, &r.name, r.user_id)).cloned().collect();
    let key = if q.sort == "default" { "wins" } else { q.sort.as_str() };
    sort_rows(&mut rows, key, q.order == "asc");
    let show_pts = mode == "liga";
    let mut app = header(ds, "players", q, now);
    app.push_str(&mode_switch(ds, "/pemain", q, true));
    let active = ranked.iter().filter(|r| r.sessions > 0).count();
    let top_win = ranked.iter().max_by_key(|r| (r.wins, r.podiums));
    let most = ranked.iter().max_by_key(|r| r.sessions);
    let best_fr = ranked.iter().filter(|r| r.sessions >= 3).max_by(|a, b| a.finish_rate().partial_cmp(&b.finish_rate()).unwrap_or(std::cmp::Ordering::Equal));
    app.push_str(&format!(
        r#"<div class="stats">{}{}{}{}</div>"#,
        stat("Pemain Aktif", &active.to_string(), &format!("{} sesi", sessions.len()), "users", "gold"),
        stat("Juara Terbanyak", &top_win.map(|r| r.name.clone()).unwrap_or("-".into()), &top_win.map(|r| format!("{}× Juara 1", r.wins)).unwrap_or_default(), "crown", "hi"),
        stat("Paling Rajin", &most.map(|r| r.name.clone()).unwrap_or("-".into()), &most.map(|r| format!("{} sesi diikuti", r.sessions)).unwrap_or_default(), "calendar", "sage"),
        stat("Finish Paling Konsisten", &best_fr.map(|r| r.name.clone()).unwrap_or("-".into()), &best_fr.map(|r| format!("finish {} (min. 3 sesi)", pct(r.finishes as f64, r.sessions as f64))).unwrap_or("min. 3 sesi".into()), "target", "muted"),
    ));
    let sorts = [
        ("default", "Juara 1"),
        ("points", "Poin Liga"),
        ("podiums", "Podium"),
        ("finishes", "Total Finish"),
        ("sessions", "Sesi Diikuti"),
        ("winrate", "% Menang"),
        ("finishrate", "% Finish"),
        ("avgrank", "Posisi rata-rata"),
        ("name", "Nama"),
    ];
    let sort_opts: String = sorts
        .iter()
        .filter(|(k, _)| *k != "points" || show_pts)
        .map(|(v, l)| format!(r#"<option value="{v}"{}>{l}</option>"#, if q.sort == *v { " selected" } else { "" }))
        .collect();
    let body: String = rows
        .iter()
        .map(|r| {
            format!(
                r#"<tr data-s="{s}"><td data-v="{rk}">{rb}</td><td class="l" data-v="{nl}"><a class="plink who-cell" href="/pemain/{uid}" data-nav>{av}<div style="min-width:0"><div class="nm">{n}</div><div class="sub">{fav}</div></div></a></td><td data-v="{se}">{se}</td><td data-v="{w}"><b class="gold">{w}</b></td><td class="hm" data-v="{po}">{po}</td><td class="hm" data-v="{fi}">{fi}</td><td data-v="{fr:.4}">{frp}</td><td class="hm" data-v="{wr:.4}">{wrp}</td><td class="hm" data-v="{ar}">{arf}</td>{pts}<td class="hm" data-v="{aw}">{aw}</td></tr>"#,
                s = esc(&format!("{} {}", r.name.to_lowercase(), r.user_id)),
                rk = r.rank,
                rb = rank_badge(r.rank),
                nl = esc(&r.name.to_lowercase()),
                uid = r.user_id,
                av = avatar(ds, r.user_id, &r.name, 32, false),
                n = esc(&r.name),
                fav = r.fav_map().map(|m| format!("Map favorit: {}", esc(m))).unwrap_or_else(|| format!("ID: {}", r.user_id)),
                se = r.sessions,
                w = r.wins,
                po = r.podiums,
                fi = r.finishes,
                fr = r.finish_rate(),
                frp = pct(r.finishes as f64, r.sessions as f64),
                wr = r.win_rate(),
                wrp = pct(r.wins as f64, r.sessions as f64),
                ar = r.avg_rank().unwrap_or(9999.0),
                arf = r.avg_rank().map(|x| format!("{:.1}", x)).unwrap_or_else(|| "-".into()),
                pts = if show_pts { format!(r#"<td class="r" data-v="{}"><span class="pts">{}</span></td>"#, r.points, fmt_num(r.points)) } else { String::new() },
                aw = r.weeks.len()
            )
        })
        .collect();
    app.push_str(&format!(
        r#"<main class="panel main">
<div class="main-head"><h2>{ichart}Statistik Pemain · {mi}</h2><span class="muted" style="font-size:12px">{wk} · klik kolom untuk mengurutkan</span></div>
<form class="filters" method="get" action="/pemain" data-nav role="search">
  {hmode}
  <div class="search">{isearch}<input name="q" type="search" value="{qv}" maxlength="64" autocomplete="off" placeholder="Cari nama pembalap atau UserId..." data-filter="ptbl" aria-label="Cari pemain"></div>
  <div class="ctrl fbar">{wsel}<div class="fi"><label for="psort">Urutkan</label><select id="psort" name="sort" data-autosubmit>{sort_opts}</select></div>{horder}
  <a class="ibtn" href="{flip}" data-nav title="Ubah urutan" aria-label="Ubah urutan">{iorder}</a>
  <button class="ghost-btn nojs-only" type="submit">Terapkan</button>
  <a class="xbtn gold-btn" href="{xls}" download>{ixls}Download Excel</a></div>
</form>
<div class="tbl-wrap"><table id="ptbl"><thead><tr><th style="width:56px" data-sort="n">Rank</th><th class="l" data-sort="s">Pembalap</th><th data-sort="n">Sesi</th><th data-sort="n">Juara 1</th><th class="hm" data-sort="n">Podium</th><th class="hm" data-sort="n">Finish</th><th data-sort="n">% Finish</th><th class="hm" data-sort="n">% Menang</th><th class="hm" data-sort="n" data-asc="1">Posisi rata²</th>{thpts}<th class="hm" data-sort="n">Minggu aktif</th></tr></thead><tbody>{body}</tbody></table></div>
</main>"#,
        ichart = ico("chart"),
        mi = mode_long(mode),
        wk = if q.w > 0 { week_label(ds, q.w) } else { "Semua minggu".into() },
        hmode = hidden("mode", mode),
        isearch = ico("search"),
        qv = esc(&q.q),
        wsel = week_select(ds, mode, q.w),
        sort_opts = sort_opts,
        horder = hidden("order", if q.order == "asc" { "asc" } else { "" }),
        flip = esc(&q.with(|x| x.order = if x.order == "asc" { "desc".into() } else { "asc".into() }).href("/pemain")),
        iorder = ico(if q.order == "asc" { "up" } else { "down" }),
        xls = esc(&format!("/export.xlsx?view=players&mode={}&w={}&q={}&sort={}&order={}", urlenc(mode), q.w, urlenc(&q.q), urlenc(&q.sort), urlenc(&q.order))),
        ixls = ico("xls"),
        thpts = if show_pts { r#"<th class="r" data-sort="n">Poin Liga</th>"# } else { "" },
        body = if rows.is_empty() { format!(r#"<tr><td colspan="11">{}</td></tr>"#, empty("Tidak ada pemain untuk filter ini.")) } else { body }
    ));
    app.push_str(&footer());
    Page { title: format!("Statistik Pemain {} · AEVORA Race", mode_long(mode)), description: "Statistik lengkap setiap pembalap AEVORA Race.".into(), app, live: true }
}

// ============================== Profil pemain ==============================

pub fn page_profile(ds: &Dataset, uid: i64, now: i64) -> Option<Page> {
    let all = ds.sessions_for("semua");
    let mine: Vec<&Session> = all.iter().copied().filter(|s| s.participants.iter().any(|p| p.user_id == uid) || s.champions.iter().any(|c| c.user_id == uid)).collect();
    if mine.is_empty() {
        return None;
    }
    let name = mine
        .iter()
        .find_map(|s| s.participants.iter().find(|p| p.user_id == uid).map(|p| p.name.clone()).or_else(|| s.champions.iter().find(|c| c.user_id == uid).map(|c| c.name.clone())))
        .unwrap_or_else(|| format!("Player_{uid}"));
    let q = Q { mode: "semua".into(), sort: "default".into(), order: "desc".into(), ..Default::default() };
    let mut app = header(ds, "players", &q, now);
    // ringkasan per mode
    let mut per_mode = String::new();
    let mut overall = PlayerRow::default();
    for (m, label, long, icon) in MODE_INFO {
        let ss: Vec<&Session> = mine.iter().copied().filter(|s| s.mode == m).collect();
        if ss.is_empty() {
            continue;
        }
        let all_mode = ds.sessions_for(m);
        let board = ds.mode(m).liga_lb.as_deref();
        let table = player_standings(m, &all_mode, board);
        let me = table.iter().find(|r| r.user_id == uid).cloned().unwrap_or_default();
        overall.sessions += me.sessions;
        overall.wins += me.wins;
        overall.podiums += me.podiums;
        overall.finishes += me.finishes;
        per_mode.push_str(&format!(
            r#"<section class="card"><h3>{ic}{long} <span class="tagm">{label}</span></h3><div class="mini"><div><b>#{rk}</b><span>peringkat</span></div><div><b>{w}</b><span>juara 1</span></div><div><b>{v}</b><span>{vl}</span></div></div><div class="sub">{se} sesi · {po} podium · finish {fr} · posisi terbaik {best}</div></section>"#,
            ic = ico(icon),
            long = long,
            label = label,
            rk = me.rank,
            w = me.wins,
            v = if m == "liga" { fmt_num(me.points) } else { me.finishes.to_string() },
            vl = if m == "liga" { "poin liga" } else { "total finish" },
            se = me.sessions,
            po = me.podiums,
            fr = pct(me.finishes as f64, me.sessions as f64),
            best = if me.best_rank > 0 { format!("#{}", me.best_rank) } else { "-".into() }
        ));
    }
    let ring = |label: &str, a: i64, b: i64| {
        let p = if b > 0 { (a as f64 / b as f64 * 100.0).round() as i64 } else { 0 };
        format!(r#"<figure><div class="ring" style="--p:{p}"><b>{p}%</b></div>{}</figure>"#, esc(label))
    };
    // per minggu (grafik kolom)
    let mut weeks: BTreeMap<i64, (i64, i64)> = BTreeMap::new();
    for s in &mine {
        if s.week > 0 {
            let e = weeks.entry(s.week).or_insert((0, 0));
            e.0 += 1;
            if s.winner().is_some_and(|c| c.user_id == uid) {
                e.1 += 1;
            }
        }
    }
    let wmax = weeks.values().map(|x| x.0).max().unwrap_or(1).max(1);
    let cols: String = weeks
        .iter()
        .map(|(w, (n, win))| {
            format!(
                r#"<a class="col" href="/riwayat?mode=semua&amp;w={w}" data-nav title="{t}"><span class="v">{n}</span><div style="display:flex;gap:2px;width:100%;align-items:flex-end;height:100%"><div class="c" style="height:{h1:.0}%;flex:1"></div><div class="c w" style="height:{h2:.0}%;flex:1"></div></div><span class="x">M{w}</span></a>"#,
                t = esc(&format!("Minggu ke-{w}: {n} sesi, {win}× menang")),
                h1 = *n as f64 / wmax as f64 * 100.0,
                h2 = (*win as f64 / wmax as f64 * 100.0).max(if *win > 0 { 4.0 } else { 0.0 })
            )
        })
        .collect();
    // per map
    let mut maps: BTreeMap<String, (String, i64, i64, i64)> = BTreeMap::new();
    for s in &mine {
        let e = maps.entry(s.map_label().to_lowercase()).or_insert((s.map_label().to_string(), 0, 0, 0));
        e.1 += 1;
        if let Some(c) = s.champions.iter().find(|c| c.user_id == uid) {
            e.2 += 1;
            if c.rank == 1 {
                e.3 += 1;
            }
        }
    }
    let mut maps: Vec<_> = maps.into_values().collect();
    maps.sort_by(|a, b| b.1.cmp(&a.1));
    let map_rows: String = maps
        .iter()
        .map(|(n, se, fi, w)| format!(r#"<tr><td class="l" data-v="{nl}">{n}</td><td data-v="{se}">{se}</td><td data-v="{fi}">{fi}</td><td data-v="{w}"><b class="gold">{w}</b></td><td>{fr}</td></tr>"#, nl = esc(&n.to_lowercase()), n = esc(n), fr = pct(*fi as f64, *se as f64)))
        .collect();
    // riwayat sesi
    let hist: String = mine
        .iter()
        .take(60)
        .map(|s| {
            let c = s.champions.iter().find(|c| c.user_id == uid);
            format!(
                r#"<tr><td data-v="{k}"><a href="/sesi/{m}/{sid}" data-nav><b>{t}</b></a><div class="sub">{d}</div></td><td><span class="tagm">{ml}</span></td><td class="hm">{wk}</td><td class="hm l">{map}</td><td data-v="{rv}">{res}</td></tr>"#,
                k = s.key,
                m = s.mode,
                sid = esc(&s.sid()),
                t = esc(&s.title),
                d = esc(&fmt_datetime(s.key)),
                ml = mode_label(s.mode),
                wk = if s.week > 0 { format!("Minggu ke-{}", s.week) } else { "-".into() },
                map = esc(s.map_label()),
                rv = c.map(|c| c.rank).unwrap_or(9999),
                res = match c {
                    Some(c) => format!("{}{}", medal(c.rank), c.points.map(|p| format!(r#" <span class="plus" style="color:var(--sage);font-weight:800">+{}</span>"#, fmt_num(p))).unwrap_or_default()),
                    None => r#"<span class="muted">Tidak finish</span>"#.into(),
                }
            )
        })
        .collect();
    let first = mine.iter().map(|s| s.key).filter(|k| *k > 0).min().unwrap_or(0);
    let last = mine.iter().map(|s| s.key).max().unwrap_or(0);
    app.push_str(&format!(
        r#"<main class="panel main">
<div class="pager"><a class="ghost-btn" href="/pemain?mode=semua" data-nav>{ileft} Semua pemain</a></div>
<div class="prof">{av}<div><h2>{n}</h2><div class="sub">UserId {uid} · aktif {first} – {last}</div>
<div class="meta"><a class="tagm" href="https://www.roblox.com/users/{uid}/profile" target="_blank" rel="noopener noreferrer">Profil Roblox ↗</a></div></div>
<div class="rings" style="margin-left:auto">{r1}{r2}{r3}</div></div>
<div class="grid-cards">{per_mode}</div>
<div class="detail-grid">
  <section class="card"><h3>{ichart}Aktivitas per minggu</h3>{cols}<div class="legend"><span><i></i>Sesi diikuti</span><span><i class="w"></i>Menang</span></div></section>
  <section class="card"><h3>{imap}Performa per map</h3><div class="tbl-wrap"><table id="mtbl"><thead><tr><th class="l" data-sort="s">Map</th><th data-sort="n">Sesi</th><th data-sort="n">Finish</th><th data-sort="n">Menang</th><th>% Finish</th></tr></thead><tbody>{map_rows}</tbody></table></div></section>
</div>
<section class="card"><h3>{ibook}Riwayat sesi ({ns})</h3><div class="tbl-wrap"><table id="htbl"><thead><tr><th class="l" data-sort="n">Sesi</th><th>Mode</th><th class="hm">Minggu</th><th class="hm l">Map</th><th data-sort="n" data-asc="1">Hasil</th></tr></thead><tbody>{hist}</tbody></table></div></section>
</main>"#,
        ileft = ico("left"),
        av = avatar(ds, uid, &name, 76, true),
        n = esc(&name),
        uid = uid,
        first = esc(&fmt_date(first)),
        last = esc(&fmt_date(last)),
        r1 = ring("Finish", overall.finishes, overall.sessions),
        r2 = ring("Podium", overall.podiums, overall.sessions),
        r3 = ring("Menang", overall.wins, overall.sessions),
        per_mode = per_mode,
        ichart = ico("chart"),
        cols = if cols.is_empty() { r#"<p class="muted">Belum ada sesi bertanggal.</p>"#.to_string() } else { format!(r#"<div class="cols">{cols}</div>"#) },
        imap = ico("map"),
        map_rows = map_rows,
        ibook = ico("book"),
        ns = mine.len(),
        hist = hist
    ));
    app.push_str(&footer());
    Some(Page { title: format!("{} · Statistik Pemain · AEVORA Race", name), description: format!("Statistik pembalap {} di AEVORA Race.", name), app, live: false })
}

pub fn page_not_found(ds: &Dataset, now: i64) -> Page {
    let q = Q { mode: "liga".into(), sort: "default".into(), order: "desc".into(), ..Default::default() };
    let mut app = header(ds, "", &q, now);
    app.push_str(&format!(r#"<main class="panel main">{}<p style="text-align:center"><a class="xbtn gold-btn" href="/" data-nav>Kembali ke Klasemen</a></p></main>"#, empty("Halaman tidak ditemukan.")));
    app.push_str(&footer());
    Page { title: "Tidak ditemukan · AEVORA Race".into(), description: String::new(), app, live: false }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::{apply_overlay, normalize_data, Overlay};
    use serde_json::json;

    fn ds() -> Dataset {
        let mut d = json!({ "modes": { "normal": { "sessions": [
            { "sessionNumber": 1, "timestamp": 1796000000, "map": "<script>alert(1)</script>", "participants": [{"userId": 1, "displayName": "\"><img src=x onerror=alert(1)>"}], "champions": [{"userId": 1, "displayName": "\"><img src=x onerror=alert(1)>", "rank": 1}],
              "teamData": [{"name": "A", "colorHex": "red;}body{display:none"}] }
        ]}}});
        normalize_data(&mut d);
        apply_overlay(&mut d, &Overlay::empty());
        Dataset::from_value(&d)
    }

    #[test]
    fn no_xss_in_any_page() {
        let d = ds();
        let q = Q { mode: "normal".into(), q: "<zz>".into(), sort: "default".into(), order: "desc".into(), ..Default::default() };
        let qa = q.with(|x| x.mode = "semua".into());
        let pages = vec![
            page_standings(&d, &q, 0).app,
            page_history(&d, &qa, 0).app,
            page_maps(&d, &qa, 0).app,
            page_players(&d, &qa, 0).app,
            page_session(&d, "normal", "1796000000000", 0).unwrap().app,
            page_profile(&d, 1, 0).unwrap().app,
        ];
        for p in pages {
            assert!(!p.contains("<script"), "{p}");
            assert!(!p.contains("<img src=x"), "{p}");
            assert!(!p.contains("<zz>"), "{p}");
            assert!(!p.contains("display:none"), "{p}");
        }
    }
}
