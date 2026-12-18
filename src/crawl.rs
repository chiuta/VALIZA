//! Polite, resumable indexer for PortableFreeware.com.
//!
//! * identifies itself, honours robots.txt, one request at a time with a delay
//! * every page is cached on disk, so an interrupted run resumes without re-downloading
//! * only builds a *local* catalog (links + metadata); it never mirrors files from the site

use crate::catalog::{Catalog, Paths, now_unix};
use crate::model::App;
use crate::parse;
use anyhow::{Context, Result};
use regex::Regex;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use url::Url;

pub const BASE: &str = "https://www.portablefreeware.com/";
pub const USER_AGENT: &str = "Valiza/0.1 (personal portable-app index; +https://github.com/chiuta/valiza; contact alexio@trom.tf)";

#[derive(Serialize, Clone, Debug)]
pub struct IndexProgress {
    pub done: usize,
    pub total: usize,
    pub label: String,
}

static IDX: std::sync::Mutex<Option<IndexProgress>> = std::sync::Mutex::new(None);

/// Live state of a running index job (for the web UI).
pub fn index_progress() -> Option<IndexProgress> {
    IDX.lock().ok().and_then(|g| g.clone())
}

fn idx_set(done: usize, total: usize, label: String) {
    if let Ok(mut g) = IDX.lock() {
        *g = Some(IndexProgress { done, total, label });
    }
}

struct IdxGuard;
impl Drop for IdxGuard {
    fn drop(&mut self) {
        if let Ok(mut g) = IDX.lock() {
            *g = None;
        }
    }
}

pub struct Options {
    pub delay: Duration,
    pub max_age: Duration,
    pub only_sc: Option<u32>,
    /// re-crawl only categories that are new or whose app count changed since the saved catalog
    pub changed_only: bool,
}

pub struct Crawler {
    client: reqwest::blocking::Client,
    cache: PathBuf,
    delay: Duration,
    max_age: Duration,
    last: Option<Instant>,
    robots: Vec<(bool, Regex)>, // (allow, pattern)
}

pub fn http_client() -> Result<reqwest::blocking::Client> {
    Ok(reqwest::blocking::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(Duration::from_secs(120))
        .build()?)
}

impl Crawler {
    pub fn new(paths: &Paths, o: &Options) -> Result<Crawler> {
        paths.ensure()?;
        let mut c = Crawler {
            client: http_client()?,
            cache: paths.cache().join("html"),
            delay: o.delay,
            max_age: o.max_age,
            last: None,
            robots: vec![],
        };
        let robots = c
            .get_fresh(&format!("{BASE}robots.txt"), false)
            .unwrap_or_default();
        c.robots = parse_robots(&robots, "valiza");
        Ok(c)
    }

    fn allowed(&self, url: &str) -> bool {
        let Ok(u) = Url::parse(url) else { return false };
        let mut path = u.path().to_string();
        if let Some(q) = u.query() {
            path.push('?');
            path.push_str(q);
        }
        // longest matching rule wins; on a tie Allow wins
        let mut best: Option<(usize, bool)> = None;
        for (allow, re) in &self.robots {
            if re.is_match(&path) {
                let len = re.as_str().len();
                if best.is_none_or(|(l, a)| len > l || (len == l && *allow && !a)) {
                    best = Some((len, *allow));
                }
            }
        }
        best.is_none_or(|(_, a)| a)
    }

    fn throttle(&mut self) {
        if let Some(t) = self.last {
            let el = t.elapsed();
            if el < self.delay {
                std::thread::sleep(self.delay - el);
            }
        }
        self.last = Some(Instant::now());
    }

    fn get_fresh(&mut self, url: &str, use_cache: bool) -> Result<String> {
        let name = format!(
            "{}.html",
            &hex::encode(Sha256::digest(url.as_bytes()))[..20]
        );
        let file = self.cache.join(name);
        if use_cache && let Ok(meta) = std::fs::metadata(&file) {
            let fresh = meta
                .modified()
                .ok()
                .and_then(|m| m.elapsed().ok())
                .is_some_and(|e| e < self.max_age);
            if fresh {
                return Ok(std::fs::read_to_string(&file)?);
            }
        }
        self.throttle();
        let mut last_err = None;
        for attempt in 0..3 {
            match self
                .client
                .get(url)
                .send()
                .and_then(|r| r.error_for_status())
                .and_then(|r| r.text())
            {
                Ok(body) => {
                    if use_cache {
                        let _ = std::fs::write(&file, &body);
                    }
                    return Ok(body);
                }
                Err(e) => {
                    last_err = Some(e);
                    std::thread::sleep(Duration::from_secs(5 * (attempt + 1)));
                }
            }
        }
        Err(anyhow::anyhow!("GET {url}: {}", last_err.unwrap()))
    }

    pub fn get(&mut self, url: &str) -> Result<String> {
        if !self.allowed(url) {
            anyhow::bail!("robots.txt disallows {url}");
        }
        self.get_fresh(url, true)
    }
}

/// Minimal robots.txt parser: rules of the group naming `ua`, else of `*`.
pub fn parse_robots(txt: &str, ua: &str) -> Vec<(bool, Regex)> {
    type Group = (Vec<String>, Vec<(bool, String)>);
    let mut groups: Vec<Group> = vec![];
    let mut in_agents = false;
    for line in txt.lines() {
        let line = line.split('#').next().unwrap_or("").trim();
        let Some((k, v)) = line.split_once(':') else {
            continue;
        };
        let (k, v) = (k.trim().to_lowercase(), v.trim());
        match k.as_str() {
            "user-agent" => {
                if !in_agents {
                    groups.push((vec![], vec![]));
                }
                in_agents = true;
                groups.last_mut().unwrap().0.push(v.to_lowercase());
            }
            "allow" | "disallow" => {
                in_agents = false;
                if let Some(g) = groups.last_mut()
                    && !v.is_empty()
                {
                    g.1.push((k == "allow", v.to_string()));
                }
            }
            _ => {}
        }
    }
    let pick = groups
        .iter()
        .find(|g| g.0.iter().any(|a| a != "*" && ua.contains(a.as_str())))
        .or_else(|| groups.iter().find(|g| g.0.iter().any(|a| a == "*")));
    let Some(g) = pick else { return vec![] };
    g.1.iter()
        .filter_map(|(allow, pat)| {
            let mut re = String::from("^");
            for ch in pat.chars() {
                match ch {
                    '*' => re.push_str(".*"),
                    '$' => re.push('$'),
                    c => re.push_str(&regex::escape(&c.to_string())),
                }
            }
            Regex::new(&re).ok().map(|r| (*allow, r))
        })
        .collect()
}

pub const NOTICE: &str = "\
Notă: robots.txt al PortableFreeware.com declară Content-Signal: search=yes, ai-train=no, use=reference.
Catalogul local este un index personal (metadate + linkuri către pagina sursă); nu îl redistribui
și nu îl folosi pentru antrenarea modelelor AI. Fișierele se descarcă de la autori, nu de la site.";

/// Crawl the whole site (or one category) into a catalog.
pub fn build_index(paths: &Paths, o: &Options, log: &mut dyn FnMut(String)) -> Result<Catalog> {
    log(NOTICE.to_string());
    let mut cr = Crawler::new(paths, o)?;
    let base = Url::parse(BASE)?;
    let all = cr
        .get(&format!("{BASE}all.php"))
        .context("fetching category list (all.php)")?;
    let mut cats = parse::parse_all_categories(&all);
    anyhow::ensure!(
        !cats.is_empty(),
        "all.php contained no categories — has the site layout changed?"
    );
    if let Some(sc) = o.only_sc {
        cats.retain(|c| c.sc == sc);
    }
    let old = if o.changed_only {
        Catalog::load(paths).ok()
    } else {
        None
    };
    let mut apps: Vec<App> = old.as_ref().map(|c| c.apps.clone()).unwrap_or_default();
    let mut seen: std::collections::HashSet<u32> = std::collections::HashSet::new();
    let total = cats.len();
    let _ig = IdxGuard;
    for (i, c) in cats.iter().enumerate() {
        idx_set(i, total, format!("{} › {}", c.top, c.sub));
        if old.as_ref().is_some_and(|oc| {
            oc.categories
                .iter()
                .any(|x| x.sc == c.sc && x.count == c.count)
        }) {
            continue;
        }
        let url1 = format!("{BASE}index.php?sc={}", c.sc);
        let html = match cr.get(&url1) {
            Ok(h) => h,
            Err(e) => {
                log(format!("! {} — {e}", c.sub));
                continue;
            }
        };
        let pages = parse::max_page(&html, c.sc);
        let mut found = parse::parse_listing(&html, &base);
        for p in 2..=pages {
            match cr.get(&format!("{BASE}index.php?p={p}&sc={}", c.sc)) {
                Ok(h) => found.extend(parse::parse_listing(&h, &base)),
                Err(e) => log(format!("! {} p{p} — {e}", c.sub)),
            }
        }
        for a in found {
            let first_time = seen.insert(a.id);
            match apps.iter_mut().find(|x| x.id == a.id) {
                // already refreshed in this run (app listed in several categories): merge categories
                Some(ex) if !first_time => {
                    for cat in a.categories {
                        if !ex.categories.contains(&cat) {
                            ex.categories.push(cat);
                        }
                    }
                }
                // present in the old catalog: replace with fresh data
                Some(ex) => *ex = a,
                None => apps.push(a),
            }
        }
        log(format!(
            "[{}/{}] {} › {} — {} aplicații în total",
            i + 1,
            total,
            c.top,
            c.sub,
            apps.len()
        ));
    }
    apps.sort_by_key(|a| a.name.to_lowercase());
    Ok(Catalog {
        generated_unix: now_unix(),
        source: BASE.to_string(),
        categories: cats,
        apps,
    })
}

/// Offline mode: parse saved .html listing pages from a directory (debugging / air-gapped use).
pub fn index_from_dir(dir: &std::path::Path) -> Result<Catalog> {
    let base = Url::parse(BASE)?;
    let mut apps: Vec<App> = Vec::new();
    for e in walkdir::WalkDir::new(dir)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        if e.path()
            .extension()
            .is_some_and(|x| x == "html" || x == "htm")
        {
            let html = std::fs::read_to_string(e.path())?;
            for a in parse::parse_listing(&html, &base) {
                if !apps.iter().any(|x| x.id == a.id) {
                    apps.push(a);
                }
            }
        }
    }
    apps.sort_by_key(|a| a.name.to_lowercase());
    let mut cats: Vec<crate::model::CatInfo> = Vec::new();
    for a in &apps {
        for c in &a.categories {
            if let Some(sc) = c.sc
                && !cats.iter().any(|x| x.sc == sc)
            {
                cats.push(crate::model::CatInfo {
                    sc,
                    top: c.top.clone(),
                    sub: c.sub.clone(),
                    count: 0,
                });
            }
        }
    }
    for c in &mut cats {
        c.count = apps
            .iter()
            .filter(|a| a.categories.iter().any(|x| x.sc == Some(c.sc)))
            .count() as u32;
    }
    Ok(Catalog {
        generated_unix: now_unix(),
        source: format!("dir:{}", dir.display()),
        categories: cats,
        apps,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn robots_rules() {
        let txt = "User-agent: *\nContent-Signal: search=yes\nAllow: /\n\nUser-agent: ClaudeBot\nDisallow: /\n\nUser-agent: valiza\nDisallow: /private\n";
        let r = parse_robots(txt, "valiza");
        assert_eq!(r.len(), 1);
        assert!(r[0].1.is_match("/private/x"));
        let r = parse_robots(txt, "someone");
        assert!(r.iter().all(|(a, _)| *a));
    }
}
