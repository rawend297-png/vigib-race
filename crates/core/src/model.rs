//! Model bertipe untuk tampilan & statistik, dibangun dari data publik (setelah overlay).
//! Semua teks dari game/admin dianggap TIDAK tepercaya: dibatasi panjangnya di sini dan
//! selalu di-escape saat dirender.

use crate::data::{stamp_key, MODES};
use crate::util::{int, js_string, num, safe_color, str_max, week_start, WEEK_MS};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};

pub const DEFAULT_TEAM_COLOR: &str = "#e2ba70";

#[derive(Debug, Clone)]
pub struct Champ {
    pub user_id: i64,
    pub name: String,
    pub rank: i64,
    /// poin liga sesi ini (ligaPoints) atau `points` dari juara
    pub points: Option<f64>,
}
#[derive(Debug, Clone)]
pub struct Participant {
    pub user_id: i64,
    pub name: String,
    pub team: Option<(String, String)>,
}
#[derive(Debug, Clone)]
pub struct TeamMember {
    pub user_id: i64,
    pub name: String,
    pub points: f64,
    pub position: i64,
}
#[derive(Debug, Clone)]
pub struct TeamRes {
    pub name: String,
    pub color: String,
    pub points: f64,
    pub members: i64,
    pub member_list: Vec<TeamMember>,
}

#[derive(Debug, Clone)]
pub struct Session {
    pub mode: &'static str,
    pub badge: i64,
    pub number: i64,
    pub book: i64,
    /// kunci waktu (ms). 0 = tanpa tanggal
    pub key: i64,
    pub title: String,
    pub map: Option<String>,
    pub champions: Vec<Champ>,
    pub participants: Vec<Participant>,
    pub liga_points: Vec<(i64, String, f64)>,
    pub teams: Vec<TeamRes>,
    pub added_by_admin: bool,
    /// Minggu ke-N sejak sesi pertama (0 = tanpa tanggal)
    pub week: i64,
}
impl Session {
    /// id stabil untuk URL: kunci waktu, atau "n<nomor>" untuk sesi lama tanpa tanggal.
    pub fn sid(&self) -> String {
        if self.key > 0 {
            self.key.to_string()
        } else {
            format!("n{}", self.number)
        }
    }
    pub fn winner(&self) -> Option<&Champ> {
        self.champions.iter().find(|c| c.rank == 1)
    }
    pub fn map_label(&self) -> &str {
        self.map.as_deref().unwrap_or("Map tidak tercatat")
    }
}

#[derive(Debug, Clone)]
pub struct LbEntry {
    pub user_id: i64,
    pub name: String,
    pub total_points: f64,
    pub session_count: Option<i64>,
}

#[derive(Debug, Clone, Default)]
pub struct ModeData {
    pub sessions: Vec<Session>,
    pub updated_at: i64,
    pub sent_by: Option<String>,
    pub liga_lb: Option<Vec<LbEntry>>,
}

#[derive(Debug, Clone, Default)]
pub struct Dataset {
    pub modes: BTreeMap<&'static str, ModeData>,
    pub avatars: HashMap<i64, String>,
    pub updated_at: i64,
    /// Senin 00.00 WIB dari minggu sesi pertama (0 = belum ada sesi bertanggal)
    pub week0: i64,
    /// minggu terakhir yang punya sesi
    pub last_week: i64,
}

fn clean_name(v: Option<&Value>, uid: i64) -> String {
    let s = str_max(v, 64);
    let s = s.trim();
    if s.is_empty() {
        format!("Player_{uid}")
    } else {
        s.to_string()
    }
}

/// Nama map dari game (`map` / `mapName`) atau admin. Dibatasi 48 karakter.
pub fn map_of(s: &Value) -> Option<String> {
    for k in ["map", "mapName", "Map"] {
        if let Some(v) = s.get(k) {
            if v.is_string() || v.is_number() {
                let m: String = str_max(Some(v), crate::data::MAX_MAP_LEN).split_whitespace().collect::<Vec<_>>().join(" ");
                if !m.is_empty() {
                    return Some(m);
                }
            }
        }
    }
    None
}

/// URL avatar hanya diterima dari CDN Roblox dengan karakter aman.
pub fn safe_avatar(u: &str) -> Option<String> {
    let rest = u.strip_prefix("https://tr.rbxcdn.com/")?;
    if u.len() > 300 || rest.is_empty() || !rest.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '-' | '_' | '.')) || rest.contains("..") {
        return None;
    }
    Some(u.to_string())
}

fn arr<'a>(v: &'a Value, k: &str) -> &'a [Value] {
    v.get(k).and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[])
}

pub fn session_from(v: &Value, mode: &'static str) -> Session {
    let number = int(v.get("sessionNumber"));
    let book = int(v.get("bookNumber"));
    let liga_points: Vec<(i64, String, f64)> = arr(v, "ligaPoints")
        .iter()
        .take(300)
        .map(|l| {
            let u = int(l.get("userId"));
            (u, clean_name(l.get("displayName"), u), num(l.get("points")))
        })
        .collect();
    let lp: HashMap<i64, f64> = liga_points.iter().map(|(u, _, p)| (*u, *p)).collect();
    let mut champions: Vec<Champ> = arr(v, "champions")
        .iter()
        .filter(|c| c.is_object())
        .take(300)
        .map(|c| {
            let u = int(c.get("userId"));
            let own = c.get("points").filter(|p| !p.is_null() && *p != "").map(|p| num(Some(p)));
            Champ { user_id: u, name: clean_name(c.get("displayName"), u), rank: int(c.get("rank")), points: lp.get(&u).copied().or(own) }
        })
        .collect();
    champions.sort_by_key(|c| (if c.rank > 0 { c.rank } else { i64::MAX }, c.user_id));
    let participants = arr(v, "participants")
        .iter()
        .filter(|p| p.is_object())
        .take(500)
        .map(|p| {
            let u = int(p.get("userId"));
            let team = p.get("team").filter(|t| t.is_object()).map(|t| {
                (str_max(t.get("name"), 40), safe_color(&str_max(t.get("colorHex"), 9)).unwrap_or_else(|| DEFAULT_TEAM_COLOR.into()))
            });
            Participant { user_id: u, name: clean_name(p.get("displayName"), u), team }
        })
        .collect();
    let mut teams: Vec<TeamRes> = arr(v, "teamData")
        .iter()
        .filter(|t| t.is_object())
        .take(30)
        .map(|t| {
            let name = str_max(t.get("name"), 40);
            TeamRes {
                name: if name.trim().is_empty() { "TIM".into() } else { name },
                color: safe_color(&str_max(t.get("colorHex"), 9)).unwrap_or_else(|| DEFAULT_TEAM_COLOR.into()),
                points: num(t.get("points")),
                members: int(t.get("memberCount")),
                member_list: arr(t, "members")
                    .iter()
                    .take(60)
                    .map(|m| {
                        let u = int(m.get("userId"));
                        TeamMember { user_id: u, name: clean_name(m.get("displayName"), u), points: num(m.get("points")), position: crate::util::int_or(m.get("position"), 999) }
                    })
                    .collect(),
            }
        })
        .collect();
    teams.sort_by(|a, b| b.points.partial_cmp(&a.points).unwrap_or(std::cmp::Ordering::Equal));
    let custom = [str_max(v.get("name"), 64), str_max(v.get("title"), 64)].into_iter().find(|s| !s.trim().is_empty());
    let title = custom.unwrap_or_else(|| format!("Sesi {}", if book != 0 { book } else { number }));
    Session {
        mode,
        badge: {
            let b = int(v.get("badge"));
            if b > 0 {
                b
            } else {
                number
            }
        },
        number,
        book,
        key: stamp_key(v),
        title,
        map: map_of(v),
        champions,
        participants,
        liga_points,
        teams,
        added_by_admin: v.get("addedByAdmin").and_then(Value::as_bool).unwrap_or(false),
        week: 0,
    }
}

impl Dataset {
    /// `d` = data publik yang sudah melewati `apply_overlay`.
    pub fn from_value(d: &Value) -> Self {
        let mut ds = Dataset { updated_at: int(d.get("updatedAt")), ..Default::default() };
        if let Some(Value::Object(av)) = d.get("avatars") {
            for (k, v) in av.iter().take(5000) {
                if let (Ok(u), Some(url)) = (k.parse::<i64>(), v.as_str().and_then(safe_avatar)) {
                    ds.avatars.insert(u, url);
                }
            }
        }
        for m in MODES {
            let md = &d["modes"][m];
            let mut sessions: Vec<Session> = arr(md, "sessions").iter().filter(|s| s.is_object()).map(|s| session_from(s, m)).collect();
            sessions.sort_by(|a, b| b.badge.cmp(&a.badge));
            let liga_lb = md.get("ligaLeaderboard").and_then(Value::as_array).filter(|a| !a.is_empty()).map(|a| {
                a.iter()
                    .filter(|e| e.is_object())
                    .map(|e| {
                        let u = int(e.get("userId"));
                        LbEntry {
                            user_id: u,
                            name: clean_name(e.get("displayName"), u),
                            total_points: num(e.get("totalPoints")),
                            session_count: e.get("sessionCount").filter(|x| !x.is_null()).map(|x| int(Some(x))),
                        }
                    })
                    .collect()
            });
            let sent_by = md.get("sentBy").and_then(|s| s.get("displayName")).map(|x| js_string(x).chars().take(64).collect::<String>()).filter(|s| !s.is_empty());
            ds.modes.insert(m, ModeData { sessions, updated_at: int(md.get("updatedAt")), sent_by, liga_lb });
        }
        let first = ds.modes.values().flat_map(|m| m.sessions.iter()).map(|s| s.key).filter(|k| *k > 0).min();
        if let Some(f) = first {
            ds.week0 = week_start(f);
        }
        let w0 = ds.week0;
        let mut last = 0;
        for md in ds.modes.values_mut() {
            for s in md.sessions.iter_mut() {
                if s.key > 0 && w0 > 0 {
                    s.week = (week_start(s.key) - w0) / WEEK_MS + 1;
                    last = last.max(s.week);
                }
            }
        }
        ds.last_week = last;
        ds
    }

    pub fn mode(&self, m: &str) -> &ModeData {
        static EMPTY: std::sync::OnceLock<ModeData> = std::sync::OnceLock::new();
        self.modes.get(m).unwrap_or_else(|| EMPTY.get_or_init(ModeData::default))
    }
    pub fn total_sessions(&self) -> usize {
        self.modes.values().map(|m| m.sessions.len()).sum()
    }
    /// Senin 00.00 WIB dari minggu ke-N
    pub fn week_start_of(&self, w: i64) -> i64 {
        self.week0 + (w - 1) * WEEK_MS
    }
    pub fn avatar(&self, uid: i64) -> Option<&str> {
        self.avatars.get(&uid).map(String::as_str)
    }
    /// Sesi dari satu mode atau semua mode ("semua"), terbaru dulu.
    pub fn sessions_for(&self, mode: &str) -> Vec<&Session> {
        let mut v: Vec<&Session> = if mode == "semua" {
            self.modes.values().flat_map(|m| m.sessions.iter()).collect()
        } else {
            self.mode(mode).sessions.iter().collect()
        };
        v.sort_by(|a, b| b.key.cmp(&a.key).then(b.badge.cmp(&a.badge)));
        v
    }
    pub fn find_session(&self, mode: &str, sid: &str) -> Option<&Session> {
        self.mode(mode).sessions.iter().find(|s| s.sid() == sid)
    }
    /// Daftar minggu yang punya sesi (untuk pilihan filter), terbaru dulu.
    pub fn weeks(&self, mode: &str) -> Vec<i64> {
        let set: HashSet<i64> = self.sessions_for(mode).iter().map(|s| s.week).filter(|w| *w > 0).collect();
        let mut v: Vec<i64> = set.into_iter().collect();
        v.sort_by(|a, b| b.cmp(a));
        v
    }
    pub fn maps(&self, mode: &str) -> Vec<String> {
        let mut seen: BTreeMap<String, String> = BTreeMap::new();
        for s in self.sessions_for(mode) {
            if let Some(m) = &s.map {
                seen.entry(m.to_lowercase()).or_insert_with(|| m.clone());
            }
        }
        seen.into_values().collect()
    }
}

// ======================= statistik =======================

#[derive(Debug, Clone, Default)]
pub struct PlayerRow {
    pub user_id: i64,
    pub name: String,
    pub points: f64,
    pub wins: i64,
    pub podiums: i64,
    pub finishes: i64,
    pub sessions: i64,
    pub rank: usize,
    pub best_rank: i64,
    pub rank_sum: i64,
    pub first_ms: i64,
    pub last_ms: i64,
    pub weeks: HashSet<i64>,
    pub maps: HashMap<String, (String, i64, i64)>,
}
impl PlayerRow {
    pub fn finish_rate(&self) -> f64 {
        if self.sessions > 0 {
            self.finishes as f64 / self.sessions as f64
        } else {
            0.0
        }
    }
    pub fn win_rate(&self) -> f64 {
        if self.sessions > 0 {
            self.wins as f64 / self.sessions as f64
        } else {
            0.0
        }
    }
    pub fn avg_rank(&self) -> Option<f64> {
        if self.finishes > 0 {
            Some(self.rank_sum as f64 / self.finishes as f64)
        } else {
            None
        }
    }
    /// map yang paling sering dimainkan
    pub fn fav_map(&self) -> Option<&str> {
        self.maps.values().max_by_key(|(_, n, w)| (*n, *w)).map(|(name, _, _)| name.as_str())
    }
}

/// Klasemen pemain (port playerStandings + urutan computeRows).
/// `use_board`: pakai ligaLeaderboard dari game untuk poin liga (hanya tanpa filter minggu).
pub fn player_standings(mode: &str, sessions: &[&Session], board: Option<&[LbEntry]>) -> Vec<PlayerRow> {
    let mut map: HashMap<i64, PlayerRow> = HashMap::new();
    let mut order: Vec<i64> = vec![];
    fn get<'a>(map: &'a mut HashMap<i64, PlayerRow>, order: &mut Vec<i64>, uid: i64, name: &str) -> &'a mut PlayerRow {
        if !map.contains_key(&uid) {
            order.push(uid);
        }
        let e = map.entry(uid).or_insert_with(|| PlayerRow { user_id: uid, name: name.to_string(), ..Default::default() });
        if !name.is_empty() {
            e.name = name.to_string();
        }
        e
    }
    let mut asc: Vec<&&Session> = sessions.iter().collect();
    asc.sort_by(|a, b| a.key.cmp(&b.key).then(a.badge.cmp(&b.badge)));
    for s in asc {
        let mk = s.map.as_ref().map(|m| (m.to_lowercase(), m.clone()));
        let mut seen: HashSet<i64> = HashSet::new();
        for p in &s.participants {
            if !seen.insert(p.user_id) {
                continue;
            }
            let e = get(&mut map, &mut order, p.user_id, &p.name);
            e.sessions += 1;
            if s.key > 0 {
                if e.first_ms == 0 || s.key < e.first_ms {
                    e.first_ms = s.key;
                }
                e.last_ms = e.last_ms.max(s.key);
            }
            if s.week > 0 {
                e.weeks.insert(s.week);
            }
            if let Some((k, label)) = &mk {
                let m = e.maps.entry(k.clone()).or_insert((label.clone(), 0, 0));
                m.1 += 1;
            }
        }
        for c in &s.champions {
            let e = get(&mut map, &mut order, c.user_id, &c.name);
            e.finishes += 1;
            if c.rank == 1 {
                e.wins += 1;
                if let Some((k, label)) = &mk {
                    e.maps.entry(k.clone()).or_insert((label.clone(), 0, 0)).2 += 1;
                }
            }
            if (1..=3).contains(&c.rank) {
                e.podiums += 1;
            }
            if c.rank > 0 {
                e.rank_sum += c.rank;
                e.best_rank = if e.best_rank == 0 { c.rank } else { e.best_rank.min(c.rank) };
            }
        }
        if mode == "liga" {
            for (u, n, p) in &s.liga_points {
                get(&mut map, &mut order, *u, n).points += p;
            }
        }
    }
    if mode == "liga" {
        if let Some(b) = board.filter(|b| !b.is_empty()) {
            for e in map.values_mut() {
                e.points = 0.0;
            }
            for l in b {
                get(&mut map, &mut order, l.user_id, &l.name).points = l.total_points;
            }
        }
    }
    let mut rows: Vec<PlayerRow> = order.into_iter().filter_map(|u| map.remove(&u)).collect();
    sort_default(mode, &mut rows);
    for (i, r) in rows.iter_mut().enumerate() {
        r.rank = i + 1;
    }
    rows
}

pub fn sort_default(mode: &str, rows: &mut [PlayerRow]) {
    // sort stabil = urutan kemunculan dipertahankan saat seri (sama dengan Array.sort JS)
    if mode == "normal" {
        rows.sort_by(|a, b| b.wins.cmp(&a.wins).then(b.podiums.cmp(&a.podiums)).then(b.finishes.cmp(&a.finishes)));
    } else {
        rows.sort_by(|a, b| b.points.partial_cmp(&a.points).unwrap_or(std::cmp::Ordering::Equal).then(b.wins.cmp(&a.wins)));
    }
}

#[derive(Debug, Clone, Default)]
pub struct TeamRow {
    pub name: String,
    pub color: String,
    pub points: f64,
    pub wins: i64,
    pub sessions: i64,
    pub members: i64,
    pub rank: usize,
}
pub fn team_standings(sessions: &[&Session]) -> Vec<TeamRow> {
    let mut map: HashMap<String, TeamRow> = HashMap::new();
    let mut order = vec![];
    let mut asc: Vec<&&Session> = sessions.iter().collect();
    asc.sort_by(|a, b| a.key.cmp(&b.key).then(a.badge.cmp(&b.badge)));
    for s in asc {
        for (i, t) in s.teams.iter().enumerate() {
            let k = t.name.to_uppercase();
            if !map.contains_key(&k) {
                order.push(k.clone());
            }
            let e = map.entry(k).or_insert_with(|| TeamRow { name: t.name.clone(), color: DEFAULT_TEAM_COLOR.into(), ..Default::default() });
            e.points += t.points;
            e.sessions += 1;
            if i == 0 && t.points > 0.0 {
                e.wins += 1;
            }
            e.color = t.color.clone();
            e.members = e.members.max(t.members);
        }
    }
    let mut rows: Vec<TeamRow> = order.into_iter().filter_map(|k| map.remove(&k)).collect();
    rows.sort_by(|a, b| b.points.partial_cmp(&a.points).unwrap_or(std::cmp::Ordering::Equal).then(b.wins.cmp(&a.wins)));
    for (i, r) in rows.iter_mut().enumerate() {
        r.rank = i + 1;
    }
    rows
}

#[derive(Debug, Clone, Default)]
pub struct MapRow {
    pub name: String,
    pub known: bool,
    pub sessions: i64,
    pub participants: i64,
    pub finishers: i64,
    pub players: HashSet<i64>,
    pub first_ms: i64,
    pub last_ms: i64,
    pub winners: HashMap<i64, (String, i64)>,
    pub modes: BTreeMap<&'static str, i64>,
    pub weeks: BTreeMap<i64, i64>,
    pub fastest_field: i64,
}
impl MapRow {
    pub fn finish_rate(&self) -> f64 {
        if self.participants > 0 {
            self.finishers as f64 / self.participants as f64
        } else {
            0.0
        }
    }
    pub fn avg_participants(&self) -> f64 {
        if self.sessions > 0 {
            self.participants as f64 / self.sessions as f64
        } else {
            0.0
        }
    }
    pub fn top_winners(&self, n: usize) -> Vec<(i64, String, i64)> {
        let mut v: Vec<(i64, String, i64)> = self.winners.iter().map(|(u, (name, c))| (*u, name.clone(), *c)).collect();
        v.sort_by(|a, b| b.2.cmp(&a.2).then(a.1.to_lowercase().cmp(&b.1.to_lowercase())));
        v.truncate(n);
        v
    }
}

pub const UNKNOWN_MAP: &str = "Map tidak tercatat";

pub fn map_stats(sessions: &[&Session]) -> Vec<MapRow> {
    let mut map: HashMap<String, MapRow> = HashMap::new();
    for s in sessions {
        let (k, name, known) = match &s.map {
            Some(m) => (m.to_lowercase(), m.clone(), true),
            None => ("\u{0}".to_string(), UNKNOWN_MAP.to_string(), false),
        };
        let e = map.entry(k).or_insert_with(|| MapRow { name, known, ..Default::default() });
        e.sessions += 1;
        e.participants += s.participants.len() as i64;
        e.finishers += s.champions.len() as i64;
        for p in &s.participants {
            e.players.insert(p.user_id);
        }
        for c in &s.champions {
            e.players.insert(c.user_id);
        }
        if s.key > 0 {
            e.first_ms = if e.first_ms == 0 { s.key } else { e.first_ms.min(s.key) };
            e.last_ms = e.last_ms.max(s.key);
        }
        *e.modes.entry(s.mode).or_insert(0) += 1;
        if s.week > 0 {
            *e.weeks.entry(s.week).or_insert(0) += 1;
        }
        e.fastest_field = e.fastest_field.max(s.participants.len() as i64);
        if let Some(w) = s.winner() {
            let x = e.winners.entry(w.user_id).or_insert((w.name.clone(), 0));
            x.0 = w.name.clone();
            x.1 += 1;
        }
    }
    let mut rows: Vec<MapRow> = map.into_values().collect();
    rows.sort_by(|a, b| b.known.cmp(&a.known).then(b.sessions.cmp(&a.sessions)).then(a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    rows
}

#[derive(Debug, Clone, Default)]
pub struct WeekRow {
    pub week: i64,
    pub start_ms: i64,
    pub sessions: i64,
    pub players: HashSet<i64>,
    pub winners: HashMap<i64, (String, i64)>,
    pub maps: BTreeMap<String, i64>,
}
impl WeekRow {
    pub fn top_winner(&self) -> Option<(i64, &str, i64)> {
        self.winners.iter().max_by(|a, b| a.1 .1.cmp(&b.1 .1).then(b.1 .0.cmp(&a.1 .0))).map(|(u, (n, c))| (*u, n.as_str(), *c))
    }
}
pub fn week_stats(ds: &Dataset, sessions: &[&Session]) -> Vec<WeekRow> {
    let mut map: BTreeMap<i64, WeekRow> = BTreeMap::new();
    for s in sessions.iter().filter(|s| s.week > 0) {
        let e = map.entry(s.week).or_insert_with(|| WeekRow { week: s.week, start_ms: ds.week_start_of(s.week), ..Default::default() });
        e.sessions += 1;
        for p in &s.participants {
            e.players.insert(p.user_id);
        }
        if let Some(w) = s.winner() {
            let x = e.winners.entry(w.user_id).or_insert((w.name.clone(), 0));
            x.1 += 1;
        }
        *e.maps.entry(s.map_label().to_string()).or_insert(0) += 1;
    }
    map.into_values().rev().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::{apply_overlay, normalize_data, Overlay};
    use serde_json::json;

    fn ds() -> Dataset {
        let mut d = json!({ "modes": { "normal": { "sessions": [
            { "sessionNumber": 1, "timestamp": 1796000000, "map": "Gunung", "participants": [{"userId": 1, "displayName": "A"}, {"userId": 2, "displayName": "B"}], "champions": [{"userId": 1, "displayName": "A", "rank": 1}] },
            { "sessionNumber": 2, "timestamp": 1796700000, "mapName": "gunung ", "participants": [{"userId": 1, "displayName": "A"}, {"userId": 2, "displayName": "B"}], "champions": [{"userId": 2, "displayName": "B", "rank": 1}, {"userId": 1, "displayName": "A", "rank": 2}] },
            { "sessionNumber": 3, "timestamp": 1796700500, "participants": [{"userId": 2, "displayName": "B"}], "champions": [{"userId": 2, "displayName": "B", "rank": 1}] }
        ]}}, "avatars": { "1": "https://tr.rbxcdn.com/abc/150/150/AvatarHeadshot/Png/noFilter", "2": "javascript:alert(1)" } });
        normalize_data(&mut d);
        apply_overlay(&mut d, &Overlay::empty());
        Dataset::from_value(&d)
    }

    #[test]
    fn weeks_and_maps() {
        let d = ds();
        let s = d.sessions_for("normal");
        assert_eq!(s.len(), 3);
        assert_eq!(s.last().unwrap().week, 1);
        assert_eq!(s[0].week, 2);
        let maps = map_stats(&s);
        assert_eq!(maps[0].name.to_lowercase(), "gunung");
        assert_eq!(maps[0].sessions, 2);
        assert_eq!(maps[1].known, false);
        assert_eq!(d.avatars.len(), 1);
    }

    #[test]
    fn standings() {
        let d = ds();
        let s = d.sessions_for("normal");
        let r = player_standings("normal", &s, None);
        assert_eq!(r[0].name, "B");
        assert_eq!(r[0].wins, 2);
        assert_eq!(r[1].best_rank, 1);
        assert_eq!(r[1].fav_map(), Some("Gunung"));
        let w = week_stats(&d, &s);
        assert_eq!(w[0].week, 2);
        assert_eq!(w[0].top_winner().unwrap().1, "B");
    }
}
