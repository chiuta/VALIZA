//! Local web UI: `valiza serve` → http://127.0.0.1:PORT/?t=TOKEN
//!
//! Security: bound to loopback only; every API call needs a per-run random token in a custom header
//! (so other websites cannot drive it through the browser) and the Host header must be loopback
//! (DNS-rebinding protection). All data coming from the web is rendered with textContent only.

use crate::bundle::{self, Filter};
use crate::catalog::{Catalog, Paths};
use crate::changes;
use crate::crawl;
use crate::install;
use anyhow::Result;
use serde::Deserialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::io::Read;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use tiny_http::{Header, Method, Request, Response, Server};

const INDEX_HTML: &str = include_str!("ui.html");

struct State {
    paths: Paths,
    catalog: RwLock<Arc<Catalog>>,
    log: Mutex<Vec<String>>,
    busy: AtomicBool,
    token: String,
}

impl State {
    fn say(&self, s: String) {
        if let Ok(mut l) = self.log.lock() {
            l.push(s);
            let n = l.len();
            if n > 5000 {
                l.drain(..n - 4000);
            }
        }
    }
    fn cat(&self) -> Arc<Catalog> {
        self.catalog.read().unwrap().clone()
    }
}

fn make_token() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0),
    );
    h.write_u32(std::process::id());
    let r = h.finish();
    let mut s = Sha256::new();
    s.update(r.to_le_bytes());
    s.update(std::time::Instant::now().elapsed().as_nanos().to_le_bytes());
    s.update(format!("{:p}", &s as *const _));
    hex::encode(&s.finalize()[..16])
}

fn json_resp(v: serde_json::Value, code: u16) -> Response<std::io::Cursor<Vec<u8>>> {
    Response::from_string(v.to_string())
        .with_status_code(code)
        .with_header(Header::from_bytes("Content-Type", "application/json; charset=utf-8").unwrap())
        .with_header(Header::from_bytes("Cache-Control", "no-store").unwrap())
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct InstallReq {
    ids: Vec<u32>,
    bundle: Option<String>,
    filter: Filter,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct IdReq {
    id: u32,
}

fn query_param(url: &str, key: &str) -> Option<String> {
    let q = url.split_once('?')?.1;
    url::form_urlencoded::parse(q.as_bytes())
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.into_owned())
}

fn resolve_apps(st: &State, req: &InstallReq) -> Result<Vec<u32>> {
    let cat = st.cat();
    let mut ids = req.ids.clone();
    if let Some(b) = &req.bundle {
        let b = bundle::find_bundle(&cat, &st.paths, b)?;
        ids.extend(bundle::resolve(&cat, &b, &req.filter).iter().map(|a| a.id));
    }
    ids.sort_unstable();
    ids.dedup();
    Ok(ids)
}

fn spawn_install(st: &Arc<State>, ids: Vec<u32>) -> bool {
    if st.busy.swap(true, Ordering::SeqCst) {
        return false;
    }
    let st = st.clone();
    std::thread::spawn(move || {
        let cat = st.cat();
        let apps: Vec<&crate::model::App> = ids.iter().filter_map(|i| cat.by_id(*i)).collect();
        let s = crate::install_many(&st.paths, &apps, 3, &|l| st.say(l));
        st.say(format!(
            "— gata: {} instalate, {} manuale, {} eșuate",
            s.ok, s.manual, s.failed
        ));
        st.busy.store(false, Ordering::SeqCst);
    });
    true
}

fn handle(st: &Arc<State>, mut rq: Request, port: u16) {
    let host_ok = rq
        .headers()
        .iter()
        .find(|h| h.field.equiv("Host"))
        .map(|h| {
            let v = h.value.as_str();
            v == format!("127.0.0.1:{port}") || v == format!("localhost:{port}")
        })
        .unwrap_or(false);
    if !host_ok {
        let _ = rq.respond(Response::from_string("forbidden").with_status_code(403));
        return;
    }
    let url = rq.url().to_string();
    let path = url.split('?').next().unwrap_or("/").to_string();
    let method = rq.method().clone();

    if method == Method::Get && path == "/" {
        let ok = query_param(&url, "t").as_deref() == Some(st.token.as_str());
        let body = if ok {
            INDEX_HTML.replace("__TOKEN__", &st.token)
        } else {
            "Deschide adresa completă afișată în consolă (cu ?t=…).".to_string()
        };
        let r = Response::from_string(body)
            .with_header(Header::from_bytes("Content-Type", "text/html; charset=utf-8").unwrap())
            .with_header(Header::from_bytes("Cache-Control", "no-store").unwrap())
            .with_header(Header::from_bytes("Referrer-Policy", "no-referrer").unwrap())
            .with_header(
                Header::from_bytes(
                    "Content-Security-Policy",
                    "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; connect-src 'self'",
                )
                .unwrap(),
            );
        let _ = rq.respond(r);
        return;
    }

    let tok_ok = rq
        .headers()
        .iter()
        .any(|h| h.field.equiv("X-Valiza-Token") && h.value.as_str() == st.token);
    if !tok_ok || !path.starts_with("/api/") {
        let _ = rq.respond(json_resp(json!({"error":"unauthorized"}), 401));
        return;
    }
    let mut body = String::new();
    if method == Method::Post {
        let _ = rq.as_reader().take(1 << 20).read_to_string(&mut body);
    }

    let resp = match (method, path.as_str()) {
        (Method::Get, "/api/state") => {
            let cat = st.cat();
            let inst = install::load_installed(&st.paths);
            let bundles: Vec<_> = bundle::all_bundles(&cat, &st.paths)
                .into_iter()
                .map(|b| {
                    let n = bundle::resolve(&cat, &b, &Filter::default()).len();
                    json!({"id": b.id, "name": b.name, "count": n})
                })
                .collect();
            let outdated: Vec<u32> = inst
                .iter()
                .filter(|i| !i.pinned && cat.by_id(i.id).is_some_and(|a| a.version != i.version))
                .map(|i| i.id)
                .collect();
            json_resp(
                json!({
                    "outdated": outdated, "generated": cat.generated_unix, "apps": cat.apps.len(), "categories": cat.categories,
                    "bundles": bundles, "installed": inst, "busy": st.busy.load(Ordering::SeqCst)
                }),
                200,
            )
        }
        (Method::Get, "/api/apps") => {
            let cat = st.cat();
            let q = query_param(&url, "q").unwrap_or_default();
            let top = query_param(&url, "top").filter(|s| !s.is_empty());
            let sub = query_param(&url, "sub").filter(|s| !s.is_empty());
            let off: usize = query_param(&url, "off")
                .and_then(|s| s.parse().ok())
                .unwrap_or(0);
            let only_os = query_param(&url, "os").as_deref() == Some("1");
            let only_stealth = query_param(&url, "stealth").as_deref() == Some("1");
            let hits: Vec<&crate::model::App> = cat
                .search(&q, top.as_deref(), sub.as_deref())
                .into_iter()
                .filter(|a| {
                    (!only_os || a.is_open_source()) && (!only_stealth || a.stealth == Some(true))
                })
                .collect();
            let inst = install::load_installed(&st.paths);
            let list: Vec<_> = hits
                .iter()
                .skip(off)
                .take(100)
                .map(|a| {
                    json!({
                        "id": a.id, "name": a.name, "version": a.version,
                        "desc": a.description.chars().take(220).collect::<String>(),
                        "size": a.size, "license": a.license, "stealth": a.stealth,
                        "cats": a.categories.iter().map(|c| format!("{} › {}", c.top, c.sub)).collect::<Vec<_>>(),
                        "dl": !a.downloads.is_empty(), "page": a.page_url,
                        "installed": inst.iter().any(|i| i.id == a.id)
                    })
                })
                .collect();
            json_resp(json!({"total": hits.len(), "apps": list}), 200)
        }
        (Method::Post, "/api/preview") => match serde_json::from_str::<InstallReq>(&body)
            .map_err(Into::into)
            .and_then(|r| resolve_apps(st, &r))
        {
            Ok(ids) => {
                let cat = st.cat();
                let mb: f64 = ids
                    .iter()
                    .filter_map(|i| cat.by_id(*i))
                    .filter_map(|a| a.size_mb())
                    .sum::<f64>()
                    + 0.0;
                let names: Vec<_> = ids
                    .iter()
                    .filter_map(|i| cat.by_id(*i))
                    .take(40)
                    .map(|a| a.name.clone())
                    .collect();
                json_resp(
                    json!({"count": ids.len(), "mb": mb.round(), "names": names}),
                    200,
                )
            }
            Err(e) => json_resp(json!({"error": e.to_string()}), 400),
        },
        (Method::Post, "/api/install") => match serde_json::from_str::<InstallReq>(&body)
            .map_err(Into::into)
            .and_then(|r| resolve_apps(st, &r))
        {
            Ok(ids) if ids.is_empty() => json_resp(json!({"error": "nimic de instalat"}), 400),
            Ok(ids) => {
                let n = ids.len();
                if spawn_install(st, ids) {
                    json_resp(json!({"queued": n}), 200)
                } else {
                    json_resp(json!({"error": "o operație este deja în curs"}), 409)
                }
            }
            Err(e) => json_resp(json!({"error": e.to_string()}), 400),
        },
        (Method::Post, "/api/uninstall") => {
            let r: IdReq = serde_json::from_str(&body).unwrap_or_default();
            match install::uninstall(&st.paths, r.id) {
                Ok(()) => json_resp(json!({"ok": true}), 200),
                Err(e) => json_resp(json!({"error": e.to_string()}), 400),
            }
        }
        (Method::Get, "/api/news") => {
            json_resp(json!(changes::load(&st.paths).unwrap_or_default()), 200)
        }
        (Method::Get, "/api/app") => {
            let id: u32 = query_param(&url, "id")
                .and_then(|s| s.parse().ok())
                .unwrap_or(0);
            match st.cat().by_id(id) {
                Some(a) => {
                    let inst = install::load_installed(&st.paths)
                        .into_iter()
                        .find(|i| i.id == id);
                    json_resp(json!({"app": a, "installed": inst}), 200)
                }
                None => json_resp(json!({"error": "necunoscut"}), 404),
            }
        }
        (Method::Post, "/api/rollback") => {
            let r: IdReq = serde_json::from_str(&body).unwrap_or_default();
            match crate::rollback::rollback(&st.paths, r.id) {
                Ok((from, to)) => json_resp(json!({"msg": format!("{from} → {to}")}), 200),
                Err(e) => json_resp(json!({"error": e.to_string()}), 400),
            }
        }
        (Method::Post, "/api/check") => {
            let r: IdReq = serde_json::from_str(&body).unwrap_or_default();
            match install::load_installed(&st.paths)
                .into_iter()
                .find(|i| i.id == r.id)
            {
                Some(i) => {
                    let c = changes::check(&st.paths, &i);
                    json_resp(
                        json!({"checked": c.checked, "modified": c.modified, "missing": c.missing}),
                        200,
                    )
                }
                None => json_resp(json!({"error": "aplicația nu este instalată"}), 400),
            }
        }
        (Method::Post, "/api/pin") => {
            let r: IdReq = serde_json::from_str(&body).unwrap_or_default();
            let res = install::with_installed(&st.paths, |v| {
                v.iter_mut().find(|i| i.id == r.id).map(|i| {
                    i.pinned = !i.pinned;
                    i.pinned
                })
            });
            match res {
                Ok(Some(p)) => json_resp(json!({"pinned": p}), 200),
                _ => json_resp(json!({"error": "aplicația nu este instalată"}), 400),
            }
        }
        (Method::Post, "/api/backup") => {
            let r: IdReq = serde_json::from_str(&body).unwrap_or_default();
            match crate::backup::backup(&st.paths, r.id) {
                Ok(Some(z)) => json_resp(json!({"msg": format!("Salvat: {}", z.display())}), 200),
                Ok(None) => json_resp(
                    json!({"msg": "Nimic de salvat (nicio setare modificată)."}),
                    200,
                ),
                Err(e) => json_resp(json!({"error": e.to_string()}), 400),
            }
        }
        (Method::Post, "/api/run") => {
            let r: IdReq = serde_json::from_str(&body).unwrap_or_default();
            match install::run(&st.paths, r.id) {
                Ok(()) => json_resp(json!({"ok": true}), 200),
                Err(e) => json_resp(json!({"error": e.to_string()}), 400),
            }
        }
        (Method::Post, "/api/index") => {
            if st.busy.swap(true, Ordering::SeqCst) {
                json_resp(json!({"error": "o operație este deja în curs"}), 409)
            } else {
                let st2 = st.clone();
                std::thread::spawn(move || {
                    let o = crawl::Options {
                        delay: std::time::Duration::from_millis(2000),
                        max_age: std::time::Duration::from_secs(7 * 86400),
                        only_sc: None,
                        changed_only: false,
                    };
                    let st3 = st2.clone();
                    match crawl::build_index(&st2.paths, &o, &mut |l| st3.say(l))
                        .and_then(|c| c.save(&st2.paths).map(|_| c))
                    {
                        Ok(c) => {
                            st2.say(format!("— catalog actualizat: {} aplicații", c.apps.len()));
                            *st2.catalog.write().unwrap() = Arc::new(c);
                        }
                        Err(e) => st2.say(format!("! indexare eșuată: {e}")),
                    }
                    st2.busy.store(false, Ordering::SeqCst);
                });
                json_resp(json!({"started": true}), 200)
            }
        }
        (Method::Get, "/api/progress") => json_resp(
            json!({"items": install::progress_snapshot(), "index": crawl::index_progress()}),
            200,
        ),
        (Method::Get, "/api/log") => {
            let since: usize = query_param(&url, "since")
                .and_then(|s| s.parse().ok())
                .unwrap_or(0);
            let l = st.log.lock().unwrap();
            let since = since.min(l.len());
            json_resp(
                json!({"lines": &l[since..], "next": l.len(), "busy": st.busy.load(Ordering::SeqCst)}),
                200,
            )
        }
        _ => json_resp(json!({"error": "not found"}), 404),
    };
    let _ = rq.respond(resp);
}

pub fn serve(paths: Paths, port: u16, open: bool) -> Result<()> {
    paths.ensure()?;
    let catalog = Catalog::load(&paths).unwrap_or_default();
    let st = Arc::new(State {
        paths,
        catalog: RwLock::new(Arc::new(catalog)),
        log: Mutex::new(vec![]),
        busy: AtomicBool::new(false),
        token: make_token(),
    });
    let server = Server::http(format!("127.0.0.1:{port}")).map_err(|e| anyhow::anyhow!("{e}"))?;
    let url = format!("http://127.0.0.1:{port}/?t={}", st.token);
    println!("VALIZA rulează la:\n  {url}\n(Ctrl+C pentru oprire)");
    if open {
        open_browser(&url);
    }
    for rq in server.incoming_requests() {
        handle(&st, rq, port);
    }
    Ok(())
}

fn open_browser(url: &str) {
    #[cfg(windows)]
    let _ = std::process::Command::new("cmd")
        .args(["/C", "start", "", url])
        .spawn();
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(url).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let _ = std::process::Command::new("xdg-open").arg(url).spawn();
}
