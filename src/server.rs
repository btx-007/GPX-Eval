//! Local web server behind the app window. Listens on 127.0.0.1 only.

use crate::analysis::Options;
use crate::classify::Activity;
use crate::i18n::Lang;
use crate::http::{self, Request, Response};
use crate::library::Library;
use crate::output::{self, Units};
use crate::store::{self, Settings};
use serde::Deserialize;
use serde_json::json;
use std::net::TcpListener;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

const DEFAULT_PORT: u16 = 47620;

pub struct State {
    pub library: Library,
    pub settings: Settings,
    /// Settings given on the command line are not written to disk.
    pub persist: bool,
    /// Files that could not be read at the start, with the reason.
    pub skipped: Vec<String>,
}

fn reply(code: u16, kind: &str, body: impl Into<Vec<u8>>) -> Response {
    Response::new(code, kind, body)
}

fn json_reply(v: &impl serde::Serialize) -> Response {
    match serde_json::to_vec(v) {
        Ok(b) => reply(200, "application/json", b),
        Err(e) => error(500, &e.to_string()),
    }
}

fn error(code: u16, text: &str) -> Response {
    reply(code, "application/json", json!({ "error": text }).to_string())
}

fn download(name: &str, kind: &str, body: String) -> Response {
    let safe: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || "-_.".contains(c) { c } else { '_' }).collect();
    reply(200, kind, body).with("Content-Disposition", format!("attachment; filename=\"{safe}\""))
}

/// Other web pages must not be able to talk to this server, neither directly
/// (Origin) nor through a DNS name that points to 127.0.0.1 (Host).
fn allowed(r: &Request, port: u16) -> bool {
    let hosts = [format!("127.0.0.1:{port}"), format!("localhost:{port}")];
    let host_ok = r.header("Host").is_some_and(|h| hosts.iter().any(|x| x == h));
    let origin_ok = r.header("Origin").is_none_or(|o| hosts.iter().any(|x| o == format!("http://{x}")));
    host_ok && origin_ok
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let (mut out, mut i) = (Vec::new(), 0);
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| b.get(i + 1..i + 3)).flatten();
        let val = hex.and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok());
        if let Some(v) = val {
            out.push(v);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[derive(Deserialize)]
struct NewSettings {
    units: Units,
    lang: Option<Lang>,
    options: Options,
}
#[derive(Deserialize)]
struct NewActivity {
    activity: Option<Activity>,
}

fn overview(s: &State) -> serde_json::Value {
    let tracks: Vec<_> = s
        .library
        .entries
        .iter()
        .map(|e| {
            let a = &e.analysis;
            json!({ "id": e.id, "file": e.file, "name": a.name, "activity": a.activity, "start": a.start,
                    "utc_offset": a.utc_offset, "summary": a.summary, "kcal": a.kcal })
        })
        .collect();
    let lang = s.settings.lang();
    let strings: serde_json::Value = serde_json::from_str(lang.json()).unwrap_or_default();
    json!({ "lang": lang, "lang_choice": s.settings.lang, "strings": strings, "tracks": tracks, "units": s.settings.units, "options": s.settings.options, "skipped": s.skipped })
}

fn route(r: &Request, state: &Mutex<State>) -> Response {
    let lock = || -> MutexGuard<State> { state.lock().unwrap_or_else(|e| e.into_inner()) };
    let parts: Vec<&str> = r.path.trim_matches('/').split('/').collect();
    let id = parts.last().and_then(|p| p.parse::<usize>().ok()).unwrap_or(0);

    match (r.method.as_str(), parts.as_slice()) {
        ("GET", [""]) => reply(200, "text/html; charset=utf-8", output::index()).with(
            "Content-Security-Policy",
            "default-src 'self'; connect-src 'self' https: data: blob:; img-src 'self' https: data: blob:; \
             style-src 'self' 'unsafe-inline'; script-src 'self'; font-src 'self'; worker-src blob:; frame-ancestors 'none'",
        ),
        ("GET", ["style.css"]) => reply(200, "text/css; charset=utf-8", output::STYLE),
        ("GET", ["overpass.woff2"]) => reply(200, "font/woff2", output::FONT),
        ("GET", ["overpass-ext.woff2"]) => reply(200, "font/woff2", output::FONT_EXT),
        ("GET", ["app.js"]) => reply(200, "text/javascript; charset=utf-8", output::SCRIPT),
        ("GET", ["maplibre-gl.js"]) => reply(200, "text/javascript; charset=utf-8", output::MAP_JS),
        ("GET", ["maplibre-gl.css"]) => reply(200, "text/css; charset=utf-8", output::MAP_CSS),
        ("GET", ["maplibre-contour.min.js"]) => reply(200, "text/javascript; charset=utf-8", output::CONTOUR_JS),

        ("GET", ["api", "tracks"]) => json_reply(&overview(&lock())),
        ("GET", ["api", "track", _]) => match lock().library.get(id) {
            Some(e) => json_reply(&e.analysis),
            None => error(404, "this track is no longer loaded"),
        },
        ("GET", ["api", "html", _]) => {
            let mut s = lock();
            let (units, lang) = (s.settings.units, s.settings.lang());
            let Some(e) = s.library.get(id) else { return error(404, "this track is no longer loaded") };
            match output::html(std::slice::from_ref(&e.analysis), units, lang) {
                Ok(h) => download(&format!("{}.html", e.analysis.name), "text/html; charset=utf-8", h),
                Err(e) => error(500, &e),
            }
        }
        ("GET", ["api", "json", _]) => match lock().library.get(id) {
            Some(e) => download(
                &format!("{}.json", e.analysis.name),
                "application/json",
                serde_json::to_string_pretty(&e.analysis).unwrap_or_default(),
            ),
            None => error(404, "this track is no longer loaded"),
        },
        ("GET", ["api", "csv"]) => {
            let list: Vec<_> = lock().library.entries.iter().map(|e| e.analysis.clone()).collect();
            download("activities.csv", "text/csv; charset=utf-8", format!("\u{feff}{}", output::csv(&list)))
        }

        ("POST", ["api", "upload"]) => {
            let name = r.header("X-File-Name").map(percent_decode).unwrap_or_else(|| "upload.gpx".into());
            let mut s = lock();
            let settings = s.settings.clone();
            match s.library.add(&name, &r.body, &settings) {
                Ok(id) => json_reply(&json!({ "id": id })),
                Err(e) => error(422, &format!("{name}: {e}")),
            }
        }
        ("POST", ["api", "settings"]) => match serde_json::from_slice::<NewSettings>(&r.body) {
            Ok(n) => {
                let mut s = lock();
                s.settings.units = n.units;
                s.settings.lang = n.lang;
                s.settings.options = Options { activity: s.settings.options.activity, ..n.options.sane() };
                let settings = s.settings.clone();
                s.library.refresh(&settings);
                if s.persist {
                    store::save(&settings);
                }
                json_reply(&overview(&s))
            }
            Err(e) => error(400, &e.to_string()),
        },
        ("POST", ["api", "activity", _]) => match serde_json::from_slice::<NewActivity>(&r.body) {
            Ok(n) => {
                let mut guard = lock();
                let s = &mut *guard;
                let Some(e) = s.library.get(id) else { return error(404, "this track is no longer loaded") };
                match n.activity {
                    Some(a) => s.settings.overrides.insert(e.hash.clone(), a),
                    None => s.settings.overrides.remove(&e.hash),
                };
                e.refresh(&s.settings);
                if s.persist {
                    store::save(&s.settings);
                }
                json_reply(&json!({ "ok": true }))
            }
            Err(e) => error(400, &e.to_string()),
        },
        ("POST", ["api", "surface", _]) => {
            let mut guard = lock();
            let s = &mut *guard;
            let Some(e) = s.library.get(id) else { return error(404, "this track is no longer loaded") };
            let text = String::from_utf8_lossy(&r.body).into_owned();
            let old = e.osm.replace(text);
            e.refresh(&s.settings);
            if e.analysis.surface.is_none() {
                e.osm = old;
                return error(422, "OpenStreetMap has no roads or paths near this track");
            }
            store::save_osm(&e.hash, e.osm.as_deref().unwrap_or(""));
            json_reply(&json!({ "ok": true }))
        }
        ("POST", ["api", "remove", _]) => {
            lock().library.entries.retain(|e| e.id != id);
            json_reply(&json!({ "ok": true }))
        }
        _ => error(404, "not found"),
    }
}

/// Every open window holds one connection. The program ends after the last.
struct Windows {
    open: usize,
    ever: bool,
    since: Instant,
}

impl Windows {
    fn change(&mut self, open: bool) {
        self.open = if open { self.open + 1 } else { self.open - 1 };
        self.ever |= open;
        self.since = Instant::now();
    }
    fn finished(&self) -> bool {
        // Reloading the page closes and reopens it, so wait a little. A
        // browser that starts cold may take long for its first visit.
        let patience = if self.ever { 6 } else { 180 };
        self.open == 0 && self.since.elapsed() > Duration::from_secs(patience)
    }
}

pub fn run(state: State, port: Option<u16>, keep: bool, open: impl FnOnce(&str)) -> Result<(), String> {
    let bind = |p: u16| TcpListener::bind(("127.0.0.1", p)).map_err(|e| format!("cannot start on port {p}: {e}"));
    let listener = match port {
        Some(p) => bind(p)?,
        // A fixed port lets the browser keep map choices between runs.
        None => bind(DEFAULT_PORT).or_else(|_| bind(0))?,
    };
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let url = format!("http://127.0.0.1:{port}/");
    let state = Mutex::new(state);
    let windows = Arc::new(Mutex::new(Windows { open: 0, ever: false, since: Instant::now() }));

    println!("GPX Eval is running at {url}");
    println!("{}", if keep { "Press Ctrl+C to stop it." } else { "It ends when you close its window, or with Ctrl+C." });

    let shared = windows.clone();
    std::thread::spawn(move || {
        http::serve(listener, move |r, stream| {
            if !allowed(&r, port) {
                return Some(error(403, "this address may only be used by GPX Eval itself"));
            }
            if r.path == "/api/window" {
                let note = |open| shared.lock().unwrap_or_else(|e| e.into_inner()).change(open);
                note(true);
                http::hold(stream);
                note(false);
                return None;
            }
            // A bug in one analysis must not take the server down.
            let answer = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| route(&r, &state)));
            Some(answer.unwrap_or_else(|_| error(500, "the analysis failed, please report this file")))
        })
    });
    open(&url);
    loop {
        std::thread::sleep(Duration::from_millis(500));
        if !keep && windows.lock().unwrap_or_else(|e| e.into_inner()).finished() {
            return Ok(());
        }
    }
}
