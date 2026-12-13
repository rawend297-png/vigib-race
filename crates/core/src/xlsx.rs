//! Ekspor Excel (.xlsx) tanpa dependensi: XML SpreadsheetML + ZIP "stored".
//! Teks selalu ditulis sebagai inlineStr (tidak pernah sebagai rumus), jadi nama pemain
//! seperti `=HYPERLINK(...)` tidak bisa menjadi formula injection.

use crate::data::MODES;
use crate::model::{player_standings, team_standings, Dataset, PlayerRow, Session};
use crate::render::{mode_label, Q};
use crate::util::{DAY_MS, WIB_OFFSET_MS};

#[derive(Clone)]
pub enum Cell {
    S(String),
    N(f64),
    /// tanggal-waktu (ms UTC), ditulis dalam WIB
    D(i64),
    E,
}
pub struct Sheet {
    pub name: String,
    pub cols: Vec<(&'static str, u32)>,
    pub rows: Vec<Vec<Cell>>,
}

fn x(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\t' | '\n' | '\r' => o.push(c),
            c if (c as u32) < 0x20 || c == '\u{FFFE}' || c == '\u{FFFF}' => {}
            c => o.push(c),
        }
    }
    o
}
fn col_name(mut i: usize) -> String {
    let mut s = String::new();
    i += 1;
    while i > 0 {
        let m = (i - 1) % 26;
        s.insert(0, (b'A' + m as u8) as char);
        i = (i - 1) / 26;
    }
    s
}

fn sheet_xml(sh: &Sheet) -> String {
    let mut body = String::new();
    body.push_str(r#"<row r="1">"#);
    for (ci, (h, _)) in sh.cols.iter().enumerate() {
        body.push_str(&format!(r#"<c r="{}1" t="inlineStr" s="1"><is><t>{}</t></is></c>"#, col_name(ci), x(h)));
    }
    body.push_str("</row>");
    for (ri, r) in sh.rows.iter().enumerate() {
        let rn = ri + 2;
        body.push_str(&format!(r#"<row r="{rn}">"#));
        for (ci, v) in r.iter().enumerate() {
            let rf = format!("{}{}", col_name(ci), rn);
            match v {
                Cell::E => {}
                Cell::N(n) if n.is_finite() => body.push_str(&format!(r#"<c r="{rf}"><v>{n}</v></c>"#)),
                Cell::N(_) => {}
                Cell::D(ms) if *ms > 0 => body.push_str(&format!(r#"<c r="{rf}" s="2"><v>{}</v></c>"#, (*ms + WIB_OFFSET_MS) as f64 / DAY_MS as f64 + 25569.0)),
                Cell::D(_) => {}
                Cell::S(s) => body.push_str(&format!(r#"<c r="{rf}" t="inlineStr"><is><t xml:space="preserve">{}</t></is></c>"#, x(s))),
            }
        }
        body.push_str("</row>");
    }
    let cols: String = sh.cols.iter().enumerate().map(|(i, (_, w))| format!(r#"<col min="{0}" max="{0}" width="{1}" customWidth="1"/>"#, i + 1, w)).collect();
    let last = format!("{}{}", col_name(sh.cols.len().max(1) - 1), sh.rows.len() + 1);
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetViews><sheetView workbookViewId="0"><pane ySplit="1" topLeftCell="A2" activePane="bottomLeft" state="frozen"/></sheetView></sheetViews><cols>{cols}</cols><sheetData>{body}</sheetData>{af}</worksheet>"#,
        af = if sh.rows.is_empty() { String::new() } else { format!(r#"<autoFilter ref="A1:{last}"/>"#) }
    )
}

fn crc32(b: &[u8]) -> u32 {
    let mut t = [0u32; 256];
    for (n, e) in t.iter_mut().enumerate() {
        let mut c = n as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
        }
        *e = c;
    }
    let mut c = 0xFFFF_FFFFu32;
    for &x in b {
        c = t[((c ^ x as u32) & 0xFF) as usize] ^ (c >> 8);
    }
    c ^ 0xFFFF_FFFF
}

fn zip(files: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut out = vec![];
    let mut central = vec![];
    let (dt, dd) = (0u16, ((2026 - 1980) << 9 | 1 << 5 | 1) as u16);
    for (name, data) in files {
        let off = out.len() as u32;
        let crc = crc32(data);
        let nb = name.as_bytes();
        let mut h = vec![];
        h.extend(0x0403_4b50u32.to_le_bytes());
        h.extend(20u16.to_le_bytes());
        h.extend(0x0800u16.to_le_bytes());
        h.extend(0u16.to_le_bytes());
        h.extend(dt.to_le_bytes());
        h.extend(dd.to_le_bytes());
        h.extend(crc.to_le_bytes());
        h.extend((data.len() as u32).to_le_bytes());
        h.extend((data.len() as u32).to_le_bytes());
        h.extend((nb.len() as u16).to_le_bytes());
        h.extend(0u16.to_le_bytes());
        out.extend(&h);
        out.extend(nb);
        out.extend(data);
        let mut c = vec![];
        c.extend(0x0201_4b50u32.to_le_bytes());
        c.extend(20u16.to_le_bytes());
        c.extend(20u16.to_le_bytes());
        c.extend(0x0800u16.to_le_bytes());
        c.extend(0u16.to_le_bytes());
        c.extend(dt.to_le_bytes());
        c.extend(dd.to_le_bytes());
        c.extend(crc.to_le_bytes());
        c.extend((data.len() as u32).to_le_bytes());
        c.extend((data.len() as u32).to_le_bytes());
        c.extend((nb.len() as u16).to_le_bytes());
        c.extend([0u8; 12]);
        c.extend(off.to_le_bytes());
        c.extend(nb);
        central.extend(c);
    }
    let coff = out.len() as u32;
    let csize = central.len() as u32;
    out.extend(&central);
    out.extend(0x0605_4b50u32.to_le_bytes());
    out.extend([0u8; 4]);
    out.extend((files.len() as u16).to_le_bytes());
    out.extend((files.len() as u16).to_le_bytes());
    out.extend(csize.to_le_bytes());
    out.extend(coff.to_le_bytes());
    out.extend(0u16.to_le_bytes());
    out
}

pub fn build(sheets: &[Sheet]) -> Vec<u8> {
    let mut used: Vec<String> = vec![];
    let names: Vec<String> = sheets
        .iter()
        .map(|s| {
            let base: String = s.name.chars().map(|c| if "[]:*?/\\".contains(c) { ' ' } else { c }).take(31).collect();
            let base = if base.trim().is_empty() { "Sheet".to_string() } else { base };
            let mut t = base.clone();
            let mut k = 2;
            while used.contains(&t.to_lowercase()) {
                t = format!("{} {}", base.chars().take(28).collect::<String>(), k);
                k += 1;
            }
            used.push(t.to_lowercase());
            t
        })
        .collect();
    let n = sheets.len();
    let mut files: Vec<(String, Vec<u8>)> = vec![];
    let overrides: String = (1..=n).map(|i| format!(r#"<Override PartName="/xl/worksheets/sheet{i}.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>"#)).collect();
    files.push(("[Content_Types].xml".into(), format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/>{overrides}</Types>"#).into_bytes()));
    files.push(("_rels/.rels".into(), r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#.as_bytes().to_vec()));
    let sh: String = names.iter().enumerate().map(|(i, nm)| format!(r#"<sheet name="{}" sheetId="{}" r:id="rId{}"/>"#, x(nm), i + 1, i + 1)).collect();
    files.push(("xl/workbook.xml".into(), format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets>{sh}</sheets></workbook>"#).into_bytes()));
    let rels: String = (1..=n).map(|i| format!(r#"<Relationship Id="rId{i}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet{i}.xml"/>"#)).collect();
    files.push(("xl/_rels/workbook.xml.rels".into(), format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{rels}<Relationship Id="rId{}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>"#, n + 1).into_bytes()));
    files.push(("xl/styles.xml".into(), r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><numFmts count="1"><numFmt numFmtId="164" formatCode="dd mmm yyyy hh:mm"/></numFmts><fonts count="2"><font><sz val="11"/><name val="Calibri"/></font><font><b/><sz val="11"/><color rgb="FF1C160E"/><name val="Calibri"/></font></fonts><fills count="3"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill><fill><patternFill patternType="solid"><fgColor rgb="FFE2BA70"/><bgColor indexed="64"/></patternFill></fill></fills><borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="3"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="0" fontId="1" fillId="2" borderId="0" xfId="0" applyFont="1" applyFill="1"/><xf numFmtId="164" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/></cellXfs><cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles></styleSheet>"#.as_bytes().to_vec()));
    for (i, s) in sheets.iter().enumerate() {
        files.push((format!("xl/worksheets/sheet{}.xml", i + 1), sheet_xml(s).into_bytes()));
    }
    zip(&files)
}

fn s(v: impl Into<String>) -> Cell {
    Cell::S(v.into())
}
fn n(v: impl Into<f64>) -> Cell {
    Cell::N(v.into())
}

fn sessions_for<'a>(ds: &'a Dataset, mode: &str, w: i64, map: &str) -> Vec<&'a Session> {
    let ml = map.to_lowercase();
    ds.sessions_for(mode)
        .into_iter()
        .filter(|s| w <= 0 || s.week == w)
        .filter(|s| ml.is_empty() || s.map_label().to_lowercase() == ml)
        .collect()
}

/// Sheet sesuai tampilan: view = standings | history | players.
pub fn sheets_for(ds: &Dataset, view: &str, q: &Q) -> Vec<Sheet> {
    let modes: Vec<&str> = if crate::data::is_mode(&q.mode) { vec![q.mode.as_str()] } else { MODES.to_vec() };
    let mut out = vec![];
    for m in &modes {
        let ss = sessions_for(ds, m, q.w, if view == "history" { &q.map } else { "" });
        let label = mode_label(m);
        match view {
            "history" => {
                if ss.is_empty() {
                    continue;
                }
                let mut cols = vec![("Sesi", 7), ("Nama Sesi", 18), ("Tanggal (WIB)", 19), ("Minggu ke", 10), ("Map", 18), ("Peserta", 9), ("Juara", 8)];
                if *m == "team" {
                    cols.push(("Tim", 40));
                }
                cols.extend([("Posisi", 8), ("Pembalap", 26), ("UserId", 14)]);
                if *m == "liga" {
                    cols.push(("Poin", 8));
                }
                let mut rows = vec![];
                for x in &ss {
                    let mut head = vec![n(x.badge as f64), s(&x.title), Cell::D(x.key), if x.week > 0 { n(x.week as f64) } else { Cell::E }, s(x.map_label()), n(x.participants.len() as f64), n(x.champions.len() as f64)];
                    if *m == "team" {
                        head.push(s(x.teams.iter().enumerate().map(|(i, t)| format!("#{} {} ({} PTS)", i + 1, t.name, crate::util::fmt_num(t.points))).collect::<Vec<_>>().join(" · ")));
                    }
                    if x.champions.is_empty() {
                        let mut r = head.clone();
                        r.extend([Cell::E, s("Tidak ada yang finish."), Cell::E]);
                        rows.push(r);
                        continue;
                    }
                    for c in &x.champions {
                        let mut r = head.clone();
                        r.extend([n(c.rank as f64), s(&c.name), n(c.user_id as f64)]);
                        if *m == "liga" {
                            r.push(c.points.map(Cell::N).unwrap_or(Cell::E));
                        }
                        rows.push(r);
                    }
                }
                out.push(Sheet { name: format!("Riwayat {label}"), cols, rows });
            }
            "players" => {
                let rows = filtered_players(ds, m, &ss, q, false);
                if rows.is_empty() {
                    continue;
                }
                out.push(Sheet {
                    name: format!("Pemain {label}"),
                    cols: vec![("Rank", 7), ("Pembalap", 26), ("UserId", 14), ("Sesi", 8), ("Juara 1", 9), ("Podium", 9), ("Finish", 9), ("% Finish", 9), ("% Menang", 9), ("Posisi rata-rata", 14), ("Poin Liga", 10), ("Minggu aktif", 12), ("Map favorit", 18)],
                    rows: rows
                        .iter()
                        .map(|r| {
                            vec![
                                n(r.rank as f64),
                                s(&r.name),
                                n(r.user_id as f64),
                                n(r.sessions as f64),
                                n(r.wins as f64),
                                n(r.podiums as f64),
                                n(r.finishes as f64),
                                n((r.finish_rate() * 1000.0).round() / 10.0),
                                n((r.win_rate() * 1000.0).round() / 10.0),
                                r.avg_rank().map(|a| n((a * 10.0).round() / 10.0)).unwrap_or(Cell::E),
                                if *m == "liga" { n(r.points) } else { Cell::E },
                                n(r.weeks.len() as f64),
                                s(r.fav_map().unwrap_or("")),
                            ]
                        })
                        .collect(),
                });
            }
            _ => {
                if *m == "team" {
                    let rows = team_standings(&ss);
                    if rows.is_empty() {
                        continue;
                    }
                    out.push(Sheet {
                        name: format!("Klasemen {label}"),
                        cols: vec![("Rank", 7), ("Tim", 24), ("Sesi", 8), ("Menang", 11), ("Anggota", 10), ("Total Poin", 12)],
                        rows: rows.iter().map(|r| vec![n(r.rank as f64), s(&r.name), n(r.sessions as f64), n(r.wins as f64), n(r.members as f64), n(r.points)]).collect(),
                    });
                } else {
                    let rows = filtered_players(ds, m, &ss, q, true);
                    if rows.is_empty() {
                        continue;
                    }
                    out.push(Sheet {
                        name: format!("Klasemen {label}"),
                        cols: vec![("Rank", 7), ("Pembalap", 26), ("UserId", 14), ("Sesi Diikuti", 12), ("Juara 1", 11), ("Podium", 11), (if *m == "liga" { "Poin Liga" } else { "Total Finish" }, 12)],
                        rows: rows
                            .iter()
                            .map(|r| vec![n(r.rank as f64), s(&r.name), n(r.user_id as f64), n(r.sessions as f64), n(r.wins as f64), n(r.podiums as f64), if *m == "liga" { n(r.points) } else { n(r.finishes as f64) }])
                            .collect(),
                    });
                }
            }
        }
    }
    if out.is_empty() {
        out.push(Sheet { name: "AEVORA Race".into(), cols: vec![("Info", 40)], rows: vec![vec![s("Belum ada data untuk tabel ini")]] });
    }
    out
}

fn filtered_players(ds: &Dataset, m: &str, ss: &[&Session], q: &Q, use_board: bool) -> Vec<PlayerRow> {
    let board = if use_board && q.w == 0 { ds.mode(m).liga_lb.as_deref() } else { None };
    let mut rows = player_standings(m, ss, board);
    let ql = q.q.to_lowercase();
    rows.retain(|r| ql.is_empty() || r.name.to_lowercase().contains(&ql) || r.user_id.to_string().contains(&q.q));
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn zip_is_valid_shape() {
        let b = build(&[Sheet { name: "A/B".into(), cols: vec![("x", 5)], rows: vec![vec![Cell::S("=1+1".into()), Cell::N(2.0)]] }]);
        assert_eq!(&b[0..4], &[0x50, 0x4b, 0x03, 0x04]);
        let tail = &b[b.len() - 22..b.len() - 18];
        assert_eq!(tail, &[0x50, 0x4b, 0x05, 0x06]);
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        let s = String::from_utf8_lossy(&b);
        assert!(s.contains(r#"t="inlineStr"><is><t xml:space="preserve">=1+1"#));
        assert!(!s.contains("<f>"));
    }
}
