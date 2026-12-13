//! Port 1:1 logika data dari `_worker.js` lama: normalisasi data.json, overlay admin di KV,
//! hapus permanen (tombstone), badge #N, dan semua aksi admin.
//! Format JSON di KV & data.json TIDAK berubah, jadi data lama tetap terbaca dan server
//! Roblox (VigibWebsite) tetap kompatibel.

use crate::util::{hex_color, int, int_or, js_number, num, str_max};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashMap, HashSet};

pub const MODES: [&str; 3] = ["liga", "normal", "team"];
pub const MAX_PURGED: usize = 3000;
pub const MAX_MAP_LEN: usize = 48;

pub fn is_mode(m: &str) -> bool {
    MODES.contains(&m)
}

#[derive(Debug, Clone, PartialEq)]
pub struct DataError {
    pub msg: String,
    pub status: u16,
}
impl DataError {
    pub fn new(msg: impl Into<String>, status: u16) -> Self {
        DataError { msg: msg.into(), status }
    }
}
pub type DResult<T> = Result<T, DataError>;

// ---------------- kunci sesi ----------------

/// Kunci utama sesi dalam milidetik (detik Unix dari game dikali 1000).
/// HARUS sama dengan stampKey() di VigibWebsite (Roblox).
pub fn stamp_key(s: &Value) -> i64 {
    let t = match s.get("timestamp").and_then(js_number) {
        Some(x) if x.is_finite() => x.floor() as i64,
        _ => return 0,
    };
    if t <= 0 {
        0
    } else if t < 100_000_000_000 {
        t * 1000
    } else {
        t
    }
}

/// Sidik jari isi sesi; HARUS sama dengan sigOf() di VigibWebsite.
pub fn sig_of(s: &Value) -> String {
    let parts = s.get("participants").and_then(Value::as_array).map(|a| a.len()).unwrap_or(0);
    let champs: Vec<String> = s
        .get("champions")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .map(|c| {
                    let f = |k: &str| match c.get(k) {
                        None | Some(Value::Null) => "undefined".to_string(),
                        Some(v) => crate::util::js_string(v),
                    };
                    if c.is_null() {
                        "null:null".into()
                    } else {
                        format!("{}:{}", f("userId"), f("rank"))
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    format!("{}|{}", parts, champs.join(","))
}

// ---------------- data.json ----------------

pub fn empty_data() -> Value {
    json!({ "ok": true, "updatedAt": 0, "modes": {}, "avatars": {} })
}

/// normalizeData(): memastikan bentuk data aman dipakai.
pub fn normalize_data(d: &mut Value) {
    if !d.is_object() {
        *d = empty_data();
    }
    let o = d.as_object_mut().unwrap();
    if !matches!(o.get("modes"), Some(Value::Object(_))) {
        o.insert("modes".into(), json!({}));
    }
    {
        let modes = o.get_mut("modes").unwrap().as_object_mut().unwrap();
        for m in MODES {
            if !matches!(modes.get(m), Some(Value::Object(_))) {
                modes.insert(m.into(), json!({}));
            }
            let md = modes.get_mut(m).unwrap().as_object_mut().unwrap();
            if !matches!(md.get("sessions"), Some(Value::Array(_))) {
                md.insert("sessions".into(), json!([]));
            }
            // buang entri sesi yang bukan objek (data rusak)
            if let Some(Value::Array(a)) = md.get_mut("sessions") {
                a.retain(Value::is_object);
            }
            if !matches!(md.get("ligaLeaderboard"), Some(Value::Array(_))) {
                md.insert("ligaLeaderboard".into(), Value::Null);
            }
        }
    }
    if !matches!(o.get("avatars"), Some(Value::Object(_))) {
        o.insert("avatars".into(), json!({}));
    }
}

fn md_mut<'a>(d: &'a mut Value, m: &str) -> &'a mut Map<String, Value> {
    d["modes"][m].as_object_mut().expect("normalize_data dulu")
}
fn sessions_mut<'a>(d: &'a mut Value, m: &str) -> &'a mut Vec<Value> {
    md_mut(d, m).get_mut("sessions").and_then(Value::as_array_mut).expect("normalize_data dulu")
}
pub fn sessions<'a>(d: &'a Value, m: &str) -> &'a [Value] {
    d["modes"][m]["sessions"].as_array().map(Vec::as_slice).unwrap_or(&[])
}

// ---------------- overlay ----------------

#[derive(Debug, Clone)]
pub struct Tomb {
    pub k: i64,
    pub t: i64,
    pub obj: Map<String, Value>,
}

/// Overlay admin di KV (kunci "overlay"). Bentuk JSON sama persis dengan versi JS.
#[derive(Debug, Clone, Default)]
pub struct Overlay {
    pub deleted: BTreeMap<String, Vec<i64>>,
    pub edits: BTreeMap<String, Map<String, Value>>,
    pub lb_edits: Map<String, Value>,
    pub lb_deleted: Vec<String>,
    pub added: BTreeMap<String, Vec<i64>>,
    pub max_num: BTreeMap<String, i64>,
    pub purged: BTreeMap<String, Vec<Tomb>>,
    pub lb_cleared_at: i64,
    /// kunci lain yang tidak dikenal tetap disimpan apa adanya
    pub extra: Map<String, Value>,
}

impl Overlay {
    pub fn empty() -> Self {
        let mut o = Overlay::default();
        for m in MODES {
            o.deleted.insert(m.into(), vec![]);
            o.edits.insert(m.into(), Map::new());
            o.added.insert(m.into(), vec![]);
            o.max_num.insert(m.into(), 0);
            o.purged.insert(m.into(), vec![]);
        }
        o
    }

    pub fn from_value(v: Option<&Value>) -> Self {
        let mut o = Overlay::empty();
        let Some(Value::Object(src)) = v else { return o };
        let per_mode = |key: &str| -> Map<String, Value> { src.get(key).and_then(Value::as_object).cloned().unwrap_or_default() };
        let nums = |v: Option<&Value>| -> Vec<i64> {
            v.and_then(Value::as_array).map(|a| a.iter().map(|x| int(Some(x))).filter(|n| *n > 0).collect()).unwrap_or_default()
        };
        let del = per_mode("deleted");
        let ed = per_mode("edits");
        let add = per_mode("added");
        let mx = per_mode("maxNum");
        let pg = per_mode("purged");
        for m in MODES {
            o.deleted.insert(m.into(), nums(del.get(m)));
            o.added.insert(m.into(), nums(add.get(m)));
            o.max_num.insert(m.into(), int(mx.get(m)).max(0));
            let mut e = Map::new();
            if let Some(Value::Object(x)) = ed.get(m) {
                for (k, v) in x {
                    if v.is_object() {
                        let n = int(Some(&Value::String(k.clone())));
                        if n > 0 {
                            e.insert(n.to_string(), v.clone());
                        }
                    }
                }
            }
            o.edits.insert(m.into(), e);
            let tombs = pg
                .get(m)
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|x| {
                            let obj = x.as_object()?.clone();
                            Some(Tomb { k: int(obj.get("k")), t: int(obj.get("t")), obj })
                        })
                        .collect()
                })
                .unwrap_or_default();
            o.purged.insert(m.into(), tombs);
        }
        if let Some(Value::Object(x)) = src.get("lbEdits").and_then(|v| v.get("liga")) {
            for (k, v) in x {
                if v.is_object() {
                    o.lb_edits.insert(k.clone(), v.clone());
                }
            }
        }
        if let Some(Value::Array(a)) = src.get("lbDeleted").and_then(|v| v.get("liga")) {
            o.lb_deleted = a.iter().map(|x| int(Some(x)).to_string()).collect();
        }
        o.lb_cleared_at = int(src.get("lbClearedAt"));
        for (k, v) in src {
            if !matches!(k.as_str(), "deleted" | "edits" | "lbEdits" | "lbDeleted" | "added" | "maxNum" | "purged" | "lbClearedAt") {
                o.extra.insert(k.clone(), v.clone());
            }
        }
        o
    }

    pub fn to_value(&self) -> Value {
        let mut out = Map::new();
        let mm = |f: &dyn Fn(&str) -> Value| -> Value {
            let mut x = Map::new();
            for m in MODES {
                x.insert(m.into(), f(m));
            }
            Value::Object(x)
        };
        out.insert("deleted".into(), mm(&|m| json!(self.deleted.get(m).cloned().unwrap_or_default())));
        out.insert("edits".into(), mm(&|m| Value::Object(self.edits.get(m).cloned().unwrap_or_default())));
        out.insert("lbEdits".into(), json!({ "liga": Value::Object(self.lb_edits.clone()) }));
        out.insert("lbDeleted".into(), json!({ "liga": self.lb_deleted }));
        out.insert("added".into(), mm(&|m| json!(self.added.get(m).cloned().unwrap_or_default())));
        out.insert("maxNum".into(), mm(&|m| json!(self.max_num.get(m).copied().unwrap_or(0))));
        out.insert(
            "purged".into(),
            mm(&|m| Value::Array(self.purged.get(m).map(|v| v.iter().map(|t| Value::Object(t.obj.clone())).collect()).unwrap_or_default())),
        );
        out.insert("lbClearedAt".into(), json!(self.lb_cleared_at));
        for (k, v) in &self.extra {
            out.insert(k.clone(), v.clone());
        }
        Value::Object(out)
    }

    fn deleted_mut(&mut self, m: &str) -> &mut Vec<i64> {
        self.deleted.entry(m.into()).or_default()
    }
    fn added_mut(&mut self, m: &str) -> &mut Vec<i64> {
        self.added.entry(m.into()).or_default()
    }
    fn edits_mut(&mut self, m: &str) -> &mut Map<String, Value> {
        self.edits.entry(m.into()).or_default()
    }
    pub fn edits_of(&self, m: &str) -> Option<&Map<String, Value>> {
        self.edits.get(m)
    }
}

pub fn tombstone(s: &Value, user: &str, now: i64) -> Tomb {
    let k = stamp_key(s);
    let t = now.max(int(s.get("syncedAt")) + 1);
    let b = {
        let b = int(s.get("bookNumber"));
        if b != 0 {
            b
        } else {
            int(s.get("sessionNumber"))
        }
    };
    let mut obj = Map::new();
    obj.insert("k".into(), json!(k));
    obj.insert("b".into(), json!(b));
    obj.insert("sig".into(), json!(sig_of(s)));
    obj.insert("n".into(), json!(int(s.get("sessionNumber"))));
    obj.insert("t".into(), json!(t));
    obj.insert("by".into(), json!(user));
    Tomb { k, t, obj }
}

pub fn add_purged(ov: &mut Overlay, mode: &str, list: Vec<Tomb>) {
    let cur = ov.purged.entry(mode.into()).or_default();
    for e in list {
        if e.k > 0 {
            cur.retain(|x| x.k != e.k);
            cur.push(e);
        }
    }
    if cur.len() > MAX_PURGED {
        let drop = cur.len() - MAX_PURGED;
        cur.drain(0..drop);
    }
}

fn purge_map(ov: &Overlay, m: &str) -> HashMap<i64, i64> {
    let mut map = HashMap::new();
    for e in ov.purged.get(m).map(Vec::as_slice).unwrap_or(&[]) {
        if e.k > 0 {
            map.insert(e.k, e.t);
        }
    }
    map
}
fn is_hidden(map: &HashMap<i64, i64>, s: &Value) -> bool {
    let k = stamp_key(s);
    k > 0 && map.get(&k).is_some_and(|t| *t > int(s.get("syncedAt")))
}

/// Badge #N = urutan sesi per mode: 1 = paling lama. Hasil diurutkan terbaru dulu.
pub fn assign_badges(list: &mut Vec<Value>) {
    list.sort_by(|a, b| stamp_key(a).cmp(&stamp_key(b)).then(int(a.get("sessionNumber")).cmp(&int(b.get("sessionNumber")))));
    for (i, s) in list.iter_mut().enumerate() {
        if let Some(o) = s.as_object_mut() {
            o.insert("badge".into(), json!(i + 1));
        }
    }
    list.reverse();
}

/// Buang sesi yang sudah dihapus permanen. Klasemen liga dikurangi poin sesi yang dibuang.
pub fn purge_data(d: &mut Value, ov: &Overlay) -> Vec<&'static str> {
    let mut changed = vec![];
    for m in MODES {
        let map = purge_map(ov, m);
        let list = std::mem::take(sessions_mut(d, m));
        let (gone, keep): (Vec<Value>, Vec<Value>) = list.into_iter().partition(|s| is_hidden(&map, s));
        let mut ubah = !gone.is_empty();
        *sessions_mut(d, m) = keep;
        if m == "liga" {
            let md = md_mut(d, m);
            let updated = int(md.get("updatedAt"));
            if let Some(Value::Array(lb)) = md.get_mut("ligaLeaderboard") {
                if ov.lb_cleared_at > 0 && updated < ov.lb_cleared_at {
                    if !lb.is_empty() {
                        lb.clear();
                        ubah = true;
                    }
                } else if !gone.is_empty() {
                    let mut minus: HashMap<String, (f64, i64)> = HashMap::new();
                    for s in &gone {
                        for l in s.get("ligaPoints").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]) {
                            let u = int(l.get("userId")).to_string();
                            let x = minus.entry(u).or_insert((0.0, 0));
                            x.0 += num(l.get("points"));
                            x.1 += 1;
                        }
                    }
                    let mut out: Vec<Value> = vec![];
                    for e in lb.drain(..) {
                        let uid = crate::util::js_string(e.get("userId").unwrap_or(&Value::Null));
                        let Some(x) = minus.get(&uid) else {
                            out.push(e);
                            continue;
                        };
                        let mut r = e.clone();
                        let tp = num(e.get("totalPoints")) - x.0;
                        r["totalPoints"] = json!(tp);
                        let has_sc = !matches!(e.get("sessionCount"), None | Some(Value::Null));
                        let sc = (int(e.get("sessionCount")) - x.1).max(0);
                        if has_sc {
                            r["sessionCount"] = json!(sc);
                        }
                        // sama dengan filter lama (dijalankan setelah map): pakai nilai yang sudah dikurangi
                        let drop = tp <= 0.0 && (!has_sc || sc <= 0);
                        if !drop {
                            out.push(r);
                        }
                    }
                    out.sort_by(|a, b| num(b.get("totalPoints")).partial_cmp(&num(a.get("totalPoints"))).unwrap_or(std::cmp::Ordering::Equal));
                    *lb = out;
                }
            }
        }
        if ubah {
            changed.push(m);
        }
    }
    changed
}

/// applyOverlay(): data publik = data.json − hapus permanen + edit/tambahan admin.
pub fn apply_overlay(d: &mut Value, ov: &Overlay) {
    purge_data(d, ov);
    for m in MODES {
        let del: HashSet<i64> = ov.deleted.get(m).map(|v| v.iter().copied().collect()).unwrap_or_default();
        let empty = Map::new();
        let ed = ov.edits.get(m).unwrap_or(&empty);
        let added: HashSet<i64> = ov.added.get(m).map(|v| v.iter().copied().collect()).unwrap_or_default();
        let list = std::mem::take(sessions_mut(d, m));
        let ada: HashSet<i64> = list.iter().map(|s| int(s.get("sessionNumber"))).collect();
        let mut out: Vec<Value> = list
            .into_iter()
            .map(|s| {
                let n = int(s.get("sessionNumber"));
                match ed.get(&n.to_string()) {
                    Some(e) if !added.contains(&n) => e.clone(),
                    _ => s,
                }
            })
            .collect();
        let mut keys: Vec<i64> = ed.keys().map(|k| int(Some(&Value::String(k.clone())))).collect();
        keys.sort();
        for n in keys {
            if !ada.contains(&n) {
                if let Some(mut e) = ed.get(&n.to_string()).cloned() {
                    if let Some(o) = e.as_object_mut() {
                        o.insert("addedByAdmin".into(), json!(true));
                    }
                    out.push(e);
                }
            }
        }
        out.retain(|s| !del.contains(&int(s.get("sessionNumber"))));
        assign_badges(&mut out);
        *sessions_mut(d, m) = out;
    }
    // klasemen liga
    let lb_raw = d["modes"]["liga"]["ligaLeaderboard"].clone();
    let lb = lb_raw.as_array().cloned().unwrap_or_default();
    let lb_del: HashSet<&str> = ov.lb_deleted.iter().map(String::as_str).collect();
    let ada: HashSet<String> = lb.iter().map(|e| crate::util::js_string(e.get("userId").unwrap_or(&Value::Null))).collect();
    let mut baru: Vec<Value> = lb
        .into_iter()
        .map(|e| {
            let uid = crate::util::js_string(e.get("userId").unwrap_or(&Value::Null));
            match (ov.lb_edits.get(&uid), e.as_object()) {
                (Some(Value::Object(ed)), Some(o)) => {
                    let mut r = o.clone();
                    for (k, v) in ed {
                        r.insert(k.clone(), v.clone());
                    }
                    Value::Object(r)
                }
                _ => e,
            }
        })
        .collect();
    for (uid, ed) in &ov.lb_edits {
        if !ada.contains(uid) {
            let mut r = Map::new();
            r.insert("userId".into(), json!(int(Some(&Value::String(uid.clone())))));
            r.insert("displayName".into(), json!(""));
            r.insert("totalPoints".into(), json!(0));
            if let Some(o) = ed.as_object() {
                for (k, v) in o {
                    r.insert(k.clone(), v.clone());
                }
            }
            r.insert("addedByAdmin".into(), json!(true));
            baru.push(Value::Object(r));
        }
    }
    baru.retain(|e| !lb_del.contains(crate::util::js_string(e.get("userId").unwrap_or(&Value::Null)).as_str()));
    d["modes"]["liga"]["ligaLeaderboard"] = if !baru.is_empty() {
        Value::Array(baru)
    } else if lb_raw.is_array() {
        json!([])
    } else {
        Value::Null
    };
}

/// cleanSession(): sanitasi sesi dari form admin sebelum disimpan di overlay.
pub fn clean_session(s: &Value, mode: &str, n: i64, now_ms: i64) -> Value {
    let arr = |k: &str| s.get(k).and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]);
    let mut out = Map::new();
    out.insert("sessionNumber".into(), json!(n));
    let b = int(s.get("bookNumber"));
    if b > 0 {
        out.insert("bookNumber".into(), json!(b));
    }
    let ts = int(s.get("timestamp"));
    out.insert("timestamp".into(), json!(if ts != 0 { ts } else { now_ms }));
    out.insert("mode".into(), json!(mode));
    for k in ["name", "title"] {
        let v = str_max(s.get(k), 64);
        if !v.is_empty() {
            out.insert(k.into(), json!(v));
        }
    }
    let map = str_max(s.get("map"), MAX_MAP_LEN);
    if !map.trim().is_empty() {
        out.insert("map".into(), json!(map.trim()));
    }
    out.insert(
        "champions".into(),
        Value::Array(
            arr("champions")
                .iter()
                .take(60)
                .map(|c| {
                    let mut o = Map::new();
                    o.insert("userId".into(), json!(int(c.get("userId"))));
                    o.insert("displayName".into(), json!(str_max(c.get("displayName"), 64)));
                    o.insert("rank".into(), json!(int(c.get("rank"))));
                    if let Some(p) = c.get("points") {
                        if !p.is_null() && p != "" {
                            o.insert("points".into(), json!(num(Some(p))));
                        }
                    }
                    Value::Object(o)
                })
                .collect(),
        ),
    );
    out.insert(
        "participants".into(),
        Value::Array(
            arr("participants")
                .iter()
                .take(300)
                .map(|p| {
                    let mut o = Map::new();
                    o.insert("userId".into(), json!(int(p.get("userId"))));
                    o.insert("displayName".into(), json!(str_max(p.get("displayName"), 64)));
                    if let Some(t) = p.get("team").filter(|t| t.is_object()) {
                        o.insert("team".into(), json!({ "name": str_max(t.get("name"), 40), "colorHex": hex_color(t.get("colorHex")) }));
                    }
                    Value::Object(o)
                })
                .collect(),
        ),
    );
    if let Some(Value::Array(lp)) = s.get("ligaPoints") {
        out.insert(
            "ligaPoints".into(),
            Value::Array(
                lp.iter()
                    .take(300)
                    .map(|l| json!({ "userId": int(l.get("userId")), "displayName": str_max(l.get("displayName"), 64), "points": num(l.get("points")) }))
                    .collect(),
            ),
        );
    }
    if let Some(Value::Array(td)) = s.get("teamData") {
        out.insert(
            "teamData".into(),
            Value::Array(
                td.iter()
                    .take(30)
                    .map(|t| {
                        json!({
                            "name": str_max(t.get("name"), 40), "colorHex": hex_color(t.get("colorHex")),
                            "points": num(t.get("points")), "memberCount": int(t.get("memberCount")),
                            "members": t.get("members").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]).iter().take(60).map(|m| json!({
                                "userId": int(m.get("userId")), "displayName": str_max(m.get("displayName"), 64),
                                "points": num(m.get("points")), "position": int_or(m.get("position"), 999),
                            })).collect::<Vec<_>>(),
                        })
                    })
                    .collect(),
            ),
        );
    }
    Value::Object(out)
}

pub fn find_conflicts(raw: &Value, ov: &Overlay) -> Vec<(&'static str, i64)> {
    let mut out = vec![];
    for m in MODES {
        let ada: HashSet<i64> = sessions(raw, m).iter().map(|s| int(s.get("sessionNumber"))).collect();
        for n in ov.added.get(m).map(Vec::as_slice).unwrap_or(&[]) {
            if ada.contains(n) && ov.edits.get(m).is_some_and(|e| e.contains_key(&n.to_string())) {
                out.push((m, *n));
            }
        }
    }
    out
}

pub fn reserved_numbers(ov: &Overlay) -> Value {
    let mut out = Map::new();
    for m in MODES {
        let mut set: Vec<i64> = vec![];
        if let Some(e) = ov.edits.get(m) {
            set.extend(e.keys().map(|k| int(Some(&Value::String(k.clone())))));
        }
        set.extend(ov.deleted.get(m).cloned().unwrap_or_default());
        set.extend(ov.added.get(m).cloned().unwrap_or_default());
        set.push(ov.max_num.get(m).copied().unwrap_or(0));
        set.retain(|n| *n > 0);
        set.sort();
        set.dedup();
        out.insert(m.into(), json!(set));
    }
    Value::Object(out)
}

/// Daftar hapus permanen untuk server Roblox (VigibWebsite.fetchReserved).
pub fn purged_list(ov: &Overlay) -> Value {
    let mut out = Map::new();
    for m in MODES {
        let l: Vec<Value> = ov.purged.get(m).map(Vec::as_slice).unwrap_or(&[]).iter().map(|e| json!({ "k": e.k.max(0), "t": e.t })).collect();
        out.insert(m.into(), Value::Array(l));
    }
    Value::Object(out)
}

// ---------------- aksi admin ----------------

/// Simpan sesi (edit atau tambah). `raw` = data.json mentah yang sudah dinormalisasi.
pub fn admin_session_save(ov: &mut Overlay, raw: &Value, mode: &str, session: &Value, is_new: bool, now_ms: i64) -> DResult<(i64, String)> {
    if !is_mode(mode) {
        return Err(DataError::new("Mode tidak dikenal", 400));
    }
    let mut n = int(session.get("sessionNumber"));
    if n <= 0 {
        let mut terpakai: Vec<i64> = sessions(raw, mode).iter().map(|s| int(s.get("sessionNumber"))).collect();
        terpakai.extend(ov.edits_mut(mode).keys().map(|k| int(Some(&Value::String(k.clone())))));
        terpakai.extend(ov.deleted_mut(mode).iter().copied());
        terpakai.push(ov.max_num.get(mode).copied().unwrap_or(0));
        n = terpakai.into_iter().max().unwrap_or(0).max(0) + 1;
        let mx = ov.max_num.entry(mode.into()).or_insert(0);
        *mx = (*mx).max(n);
        if !ov.added_mut(mode).contains(&n) {
            ov.added_mut(mode).push(n);
        }
    } else if is_new {
        let mx = ov.max_num.entry(mode.into()).or_insert(0);
        *mx = (*mx).max(n);
        if !ov.added_mut(mode).contains(&n) {
            ov.added_mut(mode).push(n);
        }
    } else if ov.deleted_mut(mode).contains(&n) {
        return Err(DataError::new(format!("Sesi #{n} sedang dihapus. Pulihkan dulu."), 409));
    }
    let mut s = session.clone();
    if int(s.get("timestamp")) == 0 {
        s["timestamp"] = json!(now_ms);
    }
    let clean = clean_session(&s, mode, n, now_ms);
    ov.edits_mut(mode).insert(n.to_string(), clean);
    Ok((n, format!("simpan sesi {mode} #{n}")))
}

pub fn admin_session_revert(ov: &mut Overlay, mode: &str, n: i64) -> DResult<String> {
    if !is_mode(mode) {
        return Err(DataError::new("Mode tidak dikenal", 400));
    }
    ov.edits_mut(mode).remove(&n.to_string());
    ov.added_mut(mode).retain(|x| *x != n);
    Ok(format!("batalkan edit {mode} #{n}"))
}

/// HAPUS PERMANEN satu sesi. `raw` harus SUDAH melewati purge_data.
pub fn admin_session_delete(ov: &mut Overlay, raw: &Value, mode: &str, n: i64, user: &str, now_ms: i64) -> DResult<String> {
    if !is_mode(mode) {
        return Err(DataError::new("Mode tidak dikenal", 400));
    }
    if n <= 0 {
        return Err(DataError::new("Nomor sesi tidak valid", 400));
    }
    let s = sessions(raw, mode).iter().find(|x| int(x.get("sessionNumber")) == n).cloned();
    match s {
        Some(s) if stamp_key(&s) > 0 => {
            add_purged(ov, mode, vec![tombstone(&s, user, now_ms)]);
            ov.deleted_mut(mode).retain(|x| *x != n);
        }
        Some(_) => {
            if !ov.deleted_mut(mode).contains(&n) {
                ov.deleted_mut(mode).push(n);
            }
        }
        None => {
            if !ov.edits_mut(mode).contains_key(&n.to_string()) {
                return Err(DataError::new(format!("Sesi #{n} tidak ditemukan"), 404));
            }
        }
    }
    ov.edits_mut(mode).remove(&n.to_string());
    ov.added_mut(mode).retain(|x| *x != n);
    Ok(format!("hapus permanen sesi {mode} #{n}"))
}

/// HAPUS SEMUA sesi pada mode-mode target. `raw` harus SUDAH melewati purge_data.
pub fn admin_delete_all(ov: &mut Overlay, raw: &Value, targets: &[&str], user: &str, now_ms: i64) -> DResult<String> {
    if targets.is_empty() || targets.iter().any(|m| !is_mode(m)) {
        return Err(DataError::new("Mode tidak dikenal", 400));
    }
    let mut total = 0usize;
    for m in targets {
        let list = sessions(raw, m);
        add_purged(ov, m, list.iter().filter(|s| stamp_key(s) > 0).map(|s| tombstone(s, user, now_ms)).collect());
        for s in list {
            let sn = int(s.get("sessionNumber"));
            if stamp_key(s) <= 0 && !ov.deleted_mut(m).contains(&sn) {
                ov.deleted_mut(m).push(sn);
            }
        }
        let raw_nums: HashSet<i64> = list.iter().map(|s| int(s.get("sessionNumber"))).collect();
        total += list.len() + ov.edits_mut(m).keys().filter(|k| !raw_nums.contains(&int(Some(&Value::String((*k).clone()))))).count();
        ov.edits.insert((*m).into(), Map::new());
        ov.added.insert((*m).into(), vec![]);
        ov.max_num.insert((*m).into(), 0);
        if *m == "liga" {
            ov.lb_edits.clear();
            ov.lb_deleted.clear();
            ov.lb_cleared_at = now_ms;
        }
    }
    Ok(format!("hapus semua sesi {} ({} sesi)", targets.join(", "), total))
}

pub fn admin_session_restore(ov: &mut Overlay, mode: &str, n: i64) -> DResult<String> {
    if !is_mode(mode) {
        return Err(DataError::new("Mode tidak dikenal", 400));
    }
    ov.deleted_mut(mode).retain(|x| *x != n);
    Ok(format!("pulihkan sesi {mode} #{n}"))
}

pub fn admin_lb_save(ov: &mut Overlay, user_id: i64, display_name: &str, total_points: f64, session_count: Option<i64>) -> DResult<String> {
    if user_id <= 0 {
        return Err(DataError::new("UserId tidak valid", 400));
    }
    let mut e = Map::new();
    e.insert("displayName".into(), json!(display_name.chars().take(64).collect::<String>()));
    e.insert("totalPoints".into(), json!(total_points));
    if let Some(sc) = session_count {
        e.insert("sessionCount".into(), json!(sc.max(0)));
    }
    ov.lb_edits.insert(user_id.to_string(), Value::Object(e));
    Ok(format!("edit klasemen liga {user_id} → {} pts", crate::util::fmt_num(total_points)))
}
pub fn admin_lb_revert(ov: &mut Overlay, user_id: i64) -> DResult<String> {
    ov.lb_edits.remove(&user_id.to_string());
    Ok(format!("batalkan edit klasemen {user_id}"))
}
pub fn admin_lb_delete(ov: &mut Overlay, user_id: i64) -> DResult<String> {
    let u = user_id.to_string();
    if !ov.lb_deleted.contains(&u) {
        ov.lb_deleted.push(u);
    }
    Ok(format!("hapus dari klasemen liga {user_id}"))
}
pub fn admin_lb_restore(ov: &mut Overlay, user_id: i64) -> DResult<String> {
    let u = user_id.to_string();
    ov.lb_deleted.retain(|x| *x != u);
    Ok(format!("pulihkan klasemen {user_id}"))
}

/// Baris daftar sesi di panel admin (sessionsView lama).
#[derive(Debug, Clone)]
pub struct AdminSessionRow {
    pub cur: Value,
    pub edited: bool,
    pub added: bool,
    pub deleted: bool,
    pub badge: Option<usize>,
}
pub fn admin_sessions_view(raw: &Value, ov: &Overlay, mode: &str) -> Vec<AdminSessionRow> {
    let raw_list = sessions(raw, mode);
    let del: HashSet<i64> = ov.deleted.get(mode).map(|v| v.iter().copied().collect()).unwrap_or_default();
    let empty = Map::new();
    let ed = ov.edits.get(mode).unwrap_or(&empty);
    let ada: HashSet<i64> = raw_list.iter().map(|s| int(s.get("sessionNumber"))).collect();
    let mut list: Vec<AdminSessionRow> = raw_list
        .iter()
        .map(|s| {
            let n = int(s.get("sessionNumber"));
            let e = ed.get(&n.to_string());
            AdminSessionRow { cur: e.cloned().unwrap_or_else(|| s.clone()), edited: e.is_some(), added: false, deleted: del.contains(&n), badge: None }
        })
        .collect();
    for (k, v) in ed {
        let n = int(Some(&Value::String(k.clone())));
        if !ada.contains(&n) {
            list.push(AdminSessionRow { cur: v.clone(), edited: false, added: true, deleted: del.contains(&n), badge: None });
        }
    }
    list.sort_by(|a, b| stamp_key(&a.cur).cmp(&stamp_key(&b.cur)).then(int(a.cur.get("sessionNumber")).cmp(&int(b.cur.get("sessionNumber")))));
    let mut i = 0;
    for x in list.iter_mut() {
        if !x.deleted {
            i += 1;
            x.badge = Some(i);
        }
    }
    list.reverse();
    list
}

#[derive(Debug, Clone)]
pub struct AdminLbRow {
    pub cur: Value,
    pub edited: bool,
    pub added: bool,
    pub deleted: bool,
}
pub fn admin_lb_view(raw: &Value, ov: &Overlay) -> Vec<AdminLbRow> {
    let lb = raw["modes"]["liga"]["ligaLeaderboard"].as_array().cloned().unwrap_or_default();
    let del: HashSet<&str> = ov.lb_deleted.iter().map(String::as_str).collect();
    let ada: HashSet<String> = lb.iter().map(|e| crate::util::js_string(e.get("userId").unwrap_or(&Value::Null))).collect();
    let mut out: Vec<AdminLbRow> = lb
        .into_iter()
        .map(|e| {
            let uid = crate::util::js_string(e.get("userId").unwrap_or(&Value::Null));
            let ed = ov.lb_edits.get(&uid);
            let mut cur = e.clone();
            if let (Some(Value::Object(x)), Some(o)) = (ed, cur.as_object_mut()) {
                for (k, v) in x {
                    o.insert(k.clone(), v.clone());
                }
            }
            AdminLbRow { cur, edited: ed.is_some(), added: false, deleted: del.contains(uid.as_str()) }
        })
        .collect();
    for (u, ed) in &ov.lb_edits {
        if !ada.contains(u) {
            let mut cur = json!({ "userId": int(Some(&Value::String(u.clone()))), "displayName": "", "totalPoints": 0 });
            if let Some(o) = ed.as_object() {
                for (k, v) in o {
                    cur[k] = v.clone();
                }
            }
            out.push(AdminLbRow { cur, edited: false, added: true, deleted: del.contains(u.as_str()) });
        }
    }
    out.sort_by(|a, b| num(b.cur.get("totalPoints")).partial_cmp(&num(a.cur.get("totalPoints"))).unwrap_or(std::cmp::Ordering::Equal));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Value {
        let mut d = json!({
            "updatedAt": 1, "avatars": {},
            "modes": {
                "normal": { "sessions": [
                    { "sessionNumber": 1, "timestamp": 1793852137, "champions": [{"userId": 5, "displayName": "A", "rank": 1}], "participants": [{"userId": 5, "displayName": "A"}] },
                    { "sessionNumber": 2, "timestamp": 1793952137, "syncedAt": 10, "champions": [], "participants": [] }
                ]},
                "liga": { "sessions": [
                    { "sessionNumber": 1, "timestamp": 1793852137, "ligaPoints": [{"userId": 7, "points": 10}], "champions": [], "participants": [] }
                ], "updatedAt": 5, "ligaLeaderboard": [{"userId": 7, "displayName": "Z", "totalPoints": 30, "sessionCount": 3}] }
            }
        });
        normalize_data(&mut d);
        d
    }

    #[test]
    fn sig_matches_js() {
        let s = json!({ "participants": [1, 2], "champions": [{"userId": 5, "rank": 1}, {"userId": 6}] });
        assert_eq!(sig_of(&s), "2|5:1,6:undefined");
    }

    #[test]
    fn overlay_roundtrip() {
        let v = json!({ "deleted": {"liga": [3, "4"]}, "edits": {"normal": {"5": {"sessionNumber": 5}}}, "purged": {"normal": [{"k": 1000, "t": 5, "by": "x"}]}, "foo": 1 });
        let o = Overlay::from_value(Some(&v));
        assert_eq!(o.deleted["liga"], vec![3, 4]);
        let back = o.to_value();
        assert_eq!(back["foo"], json!(1));
        assert_eq!(back["purged"]["normal"][0]["by"], json!("x"));
        assert_eq!(back["normal"], Value::Null);
    }

    #[test]
    fn delete_and_resend() {
        let raw = sample();
        let mut ov = Overlay::empty();
        let mut r = raw.clone();
        purge_data(&mut r, &ov);
        admin_session_delete(&mut ov, &r, "normal", 2, "adm", 100).unwrap();
        let mut d = raw.clone();
        apply_overlay(&mut d, &ov);
        assert_eq!(sessions(&d, "normal").len(), 1);
        // dikirim ulang dari game (syncedAt lebih baru) -> muncul lagi
        let mut d2 = raw.clone();
        d2["modes"]["normal"]["sessions"][1]["syncedAt"] = json!(1000);
        apply_overlay(&mut d2, &ov);
        assert_eq!(sessions(&d2, "normal").len(), 2);
        assert_eq!(sessions(&d2, "normal")[0]["badge"], json!(2));
    }

    #[test]
    fn liga_points_reduced() {
        let raw = sample();
        let mut ov = Overlay::empty();
        let mut r = raw.clone();
        purge_data(&mut r, &ov);
        admin_session_delete(&mut ov, &r, "liga", 1, "adm", 100).unwrap();
        let mut d = raw.clone();
        apply_overlay(&mut d, &ov);
        assert_eq!(d["modes"]["liga"]["ligaLeaderboard"][0]["totalPoints"], json!(20.0));
        assert_eq!(d["modes"]["liga"]["ligaLeaderboard"][0]["sessionCount"], json!(2));
    }

    #[test]
    fn admin_add_and_edit() {
        let raw = sample();
        let mut ov = Overlay::empty();
        let (n, _) = admin_session_save(&mut ov, &raw, "normal", &json!({ "map": "  Gunung <x>  ", "champions": [{"userId": "9", "displayName": "B", "rank": 1}] }), true, 1_800_000_000_000).unwrap();
        assert_eq!(n, 3);
        let mut d = raw.clone();
        apply_overlay(&mut d, &ov);
        let s = &sessions(&d, "normal")[0];
        assert_eq!(s["map"], json!("Gunung <x>"));
        assert_eq!(s["addedByAdmin"], json!(true));
        assert_eq!(s["champions"][0]["userId"], json!(9));
        assert!(admin_session_save(&mut ov, &raw, "evil", &json!({}), false, 0).is_err());
    }

    #[test]
    fn delete_all_liga_clears_board() {
        let raw = sample();
        let mut ov = Overlay::empty();
        admin_delete_all(&mut ov, &raw, &["liga"], "adm", 100).unwrap();
        let mut d = raw.clone();
        apply_overlay(&mut d, &ov);
        assert_eq!(sessions(&d, "liga").len(), 0);
        assert_eq!(d["modes"]["liga"]["ligaLeaderboard"], json!([]));
    }
}
