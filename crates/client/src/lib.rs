//! AEVORA Race — interaksi di browser, 100% Rust (WebAssembly).
//!
//! Situs tetap berfungsi penuh tanpa modul ini (semua dirender server). Modul ini menambah:
//! - navigasi antarhalaman tanpa reload (link & form bertanda `data-nav`), dengan riwayat browser;
//! - pencarian tabel instan (`input[data-filter]`) dan urut kolom dengan klik (`th[data-sort]`);
//! - `select[data-autosubmit]` langsung menerapkan filter;
//! - auto-refresh tiap 30 detik di halaman live + notifikasi & konfeti saat ada sesi baru.
//!
//! Keamanan: hanya mengambil URL dari origin yang sama; isi yang disisipkan hanyalah HTML dari
//! server kita sendiri (sudah di-escape server); teks notifikasi memakai textContent.

use js_sys::Math;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::{spawn_local, JsFuture};
use web_sys::{Document, Element, Event, HtmlElement, HtmlFormElement, HtmlInputElement, HtmlSelectElement, MouseEvent, Window};

const REFRESH_MS: i32 = 30_000;

thread_local! {
    static BUSY: Cell<bool> = const { Cell::new(false) };
}

fn win() -> Window {
    web_sys::window().expect("window")
}
fn doc() -> Document {
    win().document().expect("document")
}
fn by_id(id: &str) -> Option<Element> {
    doc().get_element_by_id(id)
}
fn closest(t: &Option<web_sys::EventTarget>, sel: &str) -> Option<Element> {
    let el: Element = t.as_ref()?.clone().dyn_into::<Element>().ok().or_else(|| t.as_ref()?.clone().dyn_into::<web_sys::Node>().ok()?.parent_element())?;
    el.closest(sel).ok()?
}

fn same_origin(href: &str) -> Option<web_sys::Url> {
    let loc = win().location();
    let base = loc.href().ok()?;
    let u = web_sys::Url::new_with_base(href, &base).ok()?;
    if u.origin() == loc.origin().ok()? && (u.protocol() == "https:" || u.protocol() == "http:") {
        Some(u)
    } else {
        None
    }
}

fn set_loading(on: bool) {
    if let Some(b) = by_id("lbar") {
        let cl = b.class_list();
        if on {
            let _ = cl.remove_1("done");
            let _ = cl.add_1("on");
        } else {
            let _ = cl.add_1("done");
            let _ = cl.remove_1("on");
        }
    }
}

async fn fetch_html(url: &str) -> Result<(String, String), JsValue> {
    let init = web_sys::RequestInit::new();
    init.set_credentials(web_sys::RequestCredentials::SameOrigin);
    init.set_cache(web_sys::RequestCache::NoStore);
    let h = web_sys::Headers::new()?;
    h.set("accept", "text/html")?;
    init.set_headers(&h);
    let resp: web_sys::Response = JsFuture::from(win().fetch_with_str_and_init(url, &init)).await?.dyn_into()?;
    let ct = resp.headers().get("content-type")?.unwrap_or_default();
    if !ct.starts_with("text/html") {
        return Err("bukan html".into());
    }
    // ikuti URL akhir (setelah redirect) supaya alamat di browser benar
    let final_url = resp.url();
    let text = JsFuture::from(resp.text()?).await?.as_string().unwrap_or_default();
    Ok((text, final_url))
}

struct Parsed {
    title: String,
    app: String,
    live: Option<String>,
}
fn parse(html: &str) -> Option<Parsed> {
    let p = web_sys::DomParser::new().ok()?;
    let d = p.parse_from_string(html, web_sys::SupportedType::TextHtml).ok()?;
    let app = d.get_element_by_id("app")?;
    let body = d.body()?;
    Some(Parsed { title: d.title(), app: app.inner_html(), live: body.get_attribute("data-live") })
}

fn live_total(sig: &str) -> i64 {
    sig.split('-').next().and_then(|x| x.parse().ok()).unwrap_or(0)
}

fn apply(p: &Parsed) {
    let d = doc();
    d.set_title(&p.title);
    if let Some(body) = d.body() {
        match &p.live {
            Some(l) => {
                let _ = body.set_attribute("data-live", l);
            }
            None => {
                let _ = body.remove_attribute("data-live");
            }
        }
    }
    if let Some(app) = by_id("app") {
        app.set_inner_html(&p.app);
        let cl = app.class_list();
        let _ = cl.remove_1("swap");
        let _ = app.dyn_ref::<HtmlElement>().map(|h| h.offset_width());
        let _ = cl.add_1("swap");
    }
    after_render();
}

fn navigate(url: String, push: bool) {
    if BUSY.with(|b| b.replace(true)) {
        return;
    }
    set_loading(true);
    spawn_local(async move {
        let res = fetch_html(&url).await;
        BUSY.with(|b| b.set(false));
        set_loading(false);
        match res.ok().and_then(|(t, final_url)| parse(&t).map(|p| (p, final_url))) {
            Some((p, final_url)) => {
                if push {
                    let target = if final_url.is_empty() { url.clone() } else { final_url };
                    let _ = win().history().and_then(|h| h.push_state_with_url(&JsValue::NULL, "", Some(&target)));
                }
                apply(&p);
                if push {
                    let hash = same_origin(&url).map(|u| u.hash()).unwrap_or_default();
                    match hash.strip_prefix('#').and_then(by_id) {
                        Some(el) => el.scroll_into_view(),
                        None => win().scroll_to_with_x_and_y(0.0, 0.0),
                    }
                    if let Some(app) = by_id("app").and_then(|a| a.dyn_into::<HtmlElement>().ok()) {
                        let _ = app.focus();
                    }
                }
            }
            // gagal: biarkan browser memuat halaman biasa
            None => {
                let _ = win().location().assign(&url);
            }
        }
    });
}

fn on_click(e: MouseEvent) {
    if e.default_prevented() || e.button() != 0 || e.meta_key() || e.ctrl_key() || e.shift_key() || e.alt_key() {
        return;
    }
    let t = e.target();
    // urut kolom tabel
    if let Some(th) = closest(&t, "th[data-sort]") {
        sort_by(&th);
        return;
    }
    let Some(a) = closest(&t, "a[data-nav]") else { return };
    if a.has_attribute("download") || a.get_attribute("target").is_some_and(|x| x != "_self") {
        return;
    }
    let Some(href) = a.get_attribute("href") else { return };
    let Some(u) = same_origin(&href) else { return };
    let loc = win().location();
    // hanya pindah anchor di halaman yang sama
    if u.pathname() == loc.pathname().unwrap_or_default() && u.search() == loc.search().unwrap_or_default() && !u.hash().is_empty() {
        return;
    }
    e.prevent_default();
    navigate(u.href(), true);
}

fn form_url(f: &HtmlFormElement) -> Option<String> {
    if f.method().to_lowercase() != "get" {
        return None;
    }
    let fd = web_sys::FormData::new_with_form(f).ok()?;
    let sp = web_sys::UrlSearchParams::new_with_str_sequence_sequence(&fd).ok()?;
    // buang parameter kosong supaya URL rapi
    let keys: Vec<String> = js_sys::Array::from(&sp.keys()).iter().filter_map(|k| k.as_string()).collect();
    for k in keys {
        if sp.get(&k).is_some_and(|v| v.is_empty() || (k == "w" && v == "0")) {
            sp.delete(&k);
        }
    }
    let action = f.get_attribute("action").unwrap_or_else(|| win().location().pathname().unwrap_or_default());
    let u = same_origin(&action)?;
    let qs: String = sp.to_string().into();
    u.set_search(&qs);
    Some(u.href())
}

fn on_submit(e: Event) {
    let Some(f) = e.target().and_then(|t| t.dyn_into::<HtmlFormElement>().ok()) else { return };
    if !f.has_attribute("data-nav") {
        return;
    }
    if let Some(url) = form_url(&f) {
        e.prevent_default();
        navigate(url, true);
    }
}

fn on_change(e: Event) {
    let Some(s) = e.target().and_then(|t| t.dyn_into::<HtmlSelectElement>().ok()) else { return };
    if !s.has_attribute("data-autosubmit") {
        return;
    }
    if let Some(f) = s.form() {
        if f.has_attribute("data-nav") {
            if let Some(url) = form_url(&f) {
                navigate(url, true);
                return;
            }
        }
        let _ = f.submit();
    }
}

fn on_input(e: Event) {
    let Some(i) = e.target().and_then(|t| t.dyn_into::<HtmlInputElement>().ok()) else { return };
    let Some(id) = i.get_attribute("data-filter") else { return };
    filter_table(&id, &i.value());
}

fn filter_table(id: &str, q: &str) {
    let q = q.trim().to_lowercase();
    let Some(t) = by_id(id) else { return };
    let Ok(rows) = t.query_selector_all("tbody tr[data-s]") else { return };
    let mut shown = 0;
    for i in 0..rows.length() {
        if let Some(r) = rows.item(i).and_then(|n| n.dyn_into::<Element>().ok()) {
            let s = r.get_attribute("data-s").unwrap_or_default();
            let hit = q.is_empty() || s.contains(&q);
            let _ = if hit { r.class_list().remove_1("hide") } else { r.class_list().add_1("hide") };
            if hit {
                shown += 1;
            }
        }
    }
    if let Ok(Some(note)) = t.query_selector("tbody tr.nores") {
        note.remove();
    }
    if shown == 0 && rows.length() > 0 {
        if let (Ok(Some(tb)), Ok(tr)) = (t.query_selector("tbody"), doc().create_element("tr")) {
            let _ = tr.set_attribute("class", "nores");
            if let Ok(td) = doc().create_element("td") {
                let _ = td.set_attribute("colspan", "12");
                let _ = td.set_attribute("class", "muted");
                td.set_text_content(Some("Tidak ada yang cocok."));
                let _ = tr.append_child(&td);
            }
            let _ = tb.append_child(&tr);
        }
    }
}

fn sort_by(th: &Element) {
    let Some(row) = th.parent_element() else { return };
    let Some(table) = th.closest("table").ok().flatten() else { return };
    let Ok(Some(tbody)) = table.query_selector("tbody") else { return };
    let cells = row.children();
    let mut idx = 0;
    for i in 0..cells.length() {
        if cells.item(i).as_ref() == Some(th) {
            idx = i;
        }
    }
    let numeric = th.get_attribute("data-sort").as_deref() == Some("n");
    let cur = th.get_attribute("data-dir");
    // klik pertama: angka besar dulu (atau kecil dulu kalau data-asc), teks A-Z
    let first_asc = !numeric || th.has_attribute("data-asc");
    let asc = match cur.as_deref() {
        Some("asc") => false,
        Some("desc") => true,
        _ => first_asc,
    };
    for i in 0..cells.length() {
        if let Some(c) = cells.item(i) {
            let _ = c.remove_attribute("data-dir");
        }
    }
    let _ = th.set_attribute("data-dir", if asc { "asc" } else { "desc" });
    let trs = tbody.children();
    let mut rows: Vec<(Element, f64, String)> = vec![];
    for i in 0..trs.length() {
        let Some(tr) = trs.item(i) else { continue };
        if !tr.has_attribute("data-s") {
            continue;
        }
        let v = tr.children().item(idx).and_then(|td| td.get_attribute("data-v").or_else(|| td.text_content())).unwrap_or_default();
        let n = v.trim().parse::<f64>().unwrap_or(f64::NAN);
        rows.push((tr, n, v.to_lowercase()));
    }
    rows.sort_by(|a, b| {
        let o = if numeric {
            let (x, y) = (if a.1.is_nan() { f64::MAX } else { a.1 }, if b.1.is_nan() { f64::MAX } else { b.1 });
            x.partial_cmp(&y).unwrap_or(std::cmp::Ordering::Equal)
        } else {
            a.2.cmp(&b.2)
        };
        if asc {
            o
        } else {
            o.reverse()
        }
    });
    for (tr, _, _) in rows {
        let _ = tbody.append_child(&tr);
    }
}

fn after_render() {
    // terapkan isi kotak cari yang sudah ada (mis. setelah navigasi kembali)
    if let Ok(list) = doc().query_selector_all("input[data-filter]") {
        for i in 0..list.length() {
            if let Some(inp) = list.item(i).and_then(|n| n.dyn_into::<HtmlInputElement>().ok()) {
                if let Some(id) = inp.get_attribute("data-filter") {
                    if !inp.value().is_empty() {
                        filter_table(&id, &inp.value());
                    }
                }
            }
        }
    }
    if let Some(n) = by_id("livenote") {
        let live = doc().body().is_some_and(|b| b.has_attribute("data-live"));
        n.set_text_content(Some(if live { "Diperbarui otomatis tiap 30 detik" } else { "Data diperbarui otomatis" }));
    }
}

// ---------------- toast & konfeti ----------------

fn toast(msg: &str) {
    let Some(host) = by_id("toast") else { return };
    host.set_inner_html("");
    let Ok(div) = doc().create_element("div") else { return };
    div.set_class_name("panel toast");
    div.set_text_content(Some(msg));
    let _ = host.append_child(&div);
    let host2 = host.clone();
    let cb = Closure::once_into_js(move || host2.set_inner_html(""));
    let _ = win().set_timeout_with_callback_and_timeout_and_arguments_0(cb.unchecked_ref(), 4500);
}

fn reduced_motion() -> bool {
    win().match_media("(prefers-reduced-motion: reduce)").ok().flatten().is_some_and(|m| m.matches())
}

struct P {
    x: f64,
    y: f64,
    vx: f64,
    vy: f64,
    r: f64,
    c: &'static str,
    a: f64,
    va: f64,
}
fn confetti() {
    if reduced_motion() {
        return;
    }
    let Some(cv) = by_id("confetti").and_then(|c| c.dyn_into::<web_sys::HtmlCanvasElement>().ok()) else { return };
    let w = win();
    let (iw, ih) = (w.inner_width().ok().and_then(|v| v.as_f64()).unwrap_or(800.0), w.inner_height().ok().and_then(|v| v.as_f64()).unwrap_or(600.0));
    cv.set_width(iw as u32);
    cv.set_height(ih as u32);
    let Some(cx) = cv.get_context("2d").ok().flatten().and_then(|c| c.dyn_into::<web_sys::CanvasRenderingContext2d>().ok()) else { return };
    let cols = ["#ffecc4", "#e2ba70", "#966c30", "#faf3e4"];
    let ps: Vec<P> = (0..140)
        .map(|_| P {
            x: iw / 2.0,
            y: ih * 0.55,
            vx: (Math::random() - 0.5) * 14.0,
            vy: -Math::random() * 14.0 - 4.0,
            r: Math::random() * 6.0 + 3.0,
            c: cols[(Math::random() * 4.0) as usize % 4],
            a: Math::random() * 6.0,
            va: (Math::random() - 0.5) * 0.3,
        })
        .collect();
    let ps = Rc::new(RefCell::new(ps));
    let frame = Rc::new(Cell::new(0u32));
    let f: Rc<RefCell<Option<Closure<dyn FnMut()>>>> = Rc::new(RefCell::new(None));
    let g = f.clone();
    *g.borrow_mut() = Some(Closure::wrap(Box::new(move || {
        cx.clear_rect(0.0, 0.0, iw, ih);
        let n = frame.get();
        for p in ps.borrow_mut().iter_mut() {
            p.vy += 0.35;
            p.vx *= 0.99;
            p.x += p.vx;
            p.y += p.vy;
            p.a += p.va;
            cx.save();
            let _ = cx.translate(p.x, p.y);
            let _ = cx.rotate(p.a);
            cx.set_fill_style_str(p.c);
            cx.set_global_alpha((1.0 - n as f64 / 150.0).max(0.0));
            cx.fill_rect(-p.r / 2.0, -p.r / 4.0, p.r, p.r / 2.0);
            cx.restore();
        }
        frame.set(n + 1);
        if n + 1 < 150 {
            if let Some(cb) = f.borrow().as_ref() {
                let _ = win().request_animation_frame(cb.as_ref().unchecked_ref());
            }
        } else {
            cx.clear_rect(0.0, 0.0, iw, ih);
            f.borrow_mut().take();
        }
    }) as Box<dyn FnMut()>));
    let started = g.borrow().as_ref().map(|cb| win().request_animation_frame(cb.as_ref().unchecked_ref()));
    drop(started);
}

// ---------------- auto-refresh ----------------

fn typing() -> bool {
    doc().active_element().is_some_and(|e| matches!(e.tag_name().as_str(), "INPUT" | "SELECT" | "TEXTAREA"))
}

fn tick() {
    let d = doc();
    let Some(body) = d.body() else { return };
    let Some(old) = body.get_attribute("data-live") else { return };
    if d.visibility_state() != web_sys::VisibilityState::Visible || typing() || BUSY.with(|b| b.get()) {
        return;
    }
    let url = win().location().href().unwrap_or_default();
    spawn_local(async move {
        let Ok((html, _)) = fetch_html(&url).await else {
            set_live(false);
            return;
        };
        set_live(true);
        let Some(p) = parse(&html) else { return };
        let Some(new) = p.live.clone() else { return };
        if new != old && !typing() {
            let diff = live_total(&new) - live_total(&old);
            let y = win().scroll_y().unwrap_or(0.0);
            apply(&p);
            win().scroll_to_with_x_and_y(0.0, y);
            if diff > 0 {
                confetti();
                toast(&format!("🏆 {diff} sesi baru masuk!"));
            } else {
                toast("Data diperbarui");
            }
        }
    });
}

fn set_live(ok: bool) {
    if let Some(el) = by_id("live") {
        let cl = el.class_list();
        let _ = cl.toggle_with_force("on", ok);
        let _ = cl.toggle_with_force("off", !ok);
        let txt = if ok { "Live" } else { "Offline" };
        if let Some(last) = el.last_child() {
            if last.node_type() == web_sys::Node::TEXT_NODE {
                last.set_text_content(Some(txt));
            }
        }
    }
}

#[wasm_bindgen(start)]
pub fn start() {
    let d = doc();
    let _ = d.document_element().map(|e| e.class_list().add_1("js"));
    let on_click = Closure::<dyn FnMut(MouseEvent)>::new(on_click);
    let _ = d.add_event_listener_with_callback("click", on_click.as_ref().unchecked_ref());
    on_click.forget();
    let on_submit = Closure::<dyn FnMut(Event)>::new(on_submit);
    let _ = d.add_event_listener_with_callback("submit", on_submit.as_ref().unchecked_ref());
    on_submit.forget();
    let on_change = Closure::<dyn FnMut(Event)>::new(on_change);
    let _ = d.add_event_listener_with_callback("change", on_change.as_ref().unchecked_ref());
    on_change.forget();
    let on_input = Closure::<dyn FnMut(Event)>::new(on_input);
    let _ = d.add_event_listener_with_callback("input", on_input.as_ref().unchecked_ref());
    on_input.forget();
    let on_pop = Closure::<dyn FnMut(Event)>::new(|_e: Event| {
        if let Ok(h) = win().location().href() {
            navigate(h, false);
        }
    });
    let _ = win().add_event_listener_with_callback("popstate", on_pop.as_ref().unchecked_ref());
    on_pop.forget();
    let t = Closure::<dyn FnMut()>::new(tick);
    let _ = win().set_interval_with_callback_and_timeout_and_arguments_0(t.as_ref().unchecked_ref(), REFRESH_MS);
    t.forget();
    after_render();
}
