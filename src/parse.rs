//! HTML parsers for PortableFreeware.com pages.
//!
//! Structure (verified against the live site, Dec 2026):
//! * all.php:           <h2>Top</h2> … <div class="subcategory"><ul><li><h3><a href="index.php?sc=N">Name (count)</a>
//! * index.php?sc=N:    <div class="entry"> … <h2><a class="appName" href="/index.php?id=ID">Name</a>
//!   <span class="version">v1.2</span></h2>, <ul class="subinfo"><li>size</li><li>Released on …</li>,
//!   <ul class="app-links"><li class="website"><a>, <li class="download"><a href="download.php?dd64=ID">,
//!   <div class="synopsis">, <table class="properties"><tr><th>Label</th><td>Value</td></tr>
//! * pagination:        index.php?p=2&sc=N (10 entries per page)

use crate::model::*;
use regex::Regex;
use scraper::{ElementRef, Html, Selector};
use std::sync::LazyLock;
use url::Url;

fn sel(s: &str) -> Selector {
    Selector::parse(s).expect("valid selector")
}

fn text(e: ElementRef) -> String {
    collapse(&e.text().collect::<Vec<_>>().join(" "))
}

fn collapse(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

static ID_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[?&]id=(\d+)").unwrap());
static SC_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[?&]sc=(\d+)").unwrap());
static COUNT_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s*\((\d+)\)\s*$").unwrap());
static SIZE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^\d+(?:[.,]\d+)?\s*(KB|MB|GB)\b").unwrap());

fn key(label: &str) -> String {
    label
        .chars()
        .filter(|c| c.is_ascii_alphabetic())
        .collect::<String>()
        .to_lowercase()
}

fn yes_no(v: &str) -> Option<bool> {
    let l = v.trim().to_lowercase();
    if l.starts_with("yes") {
        Some(true)
    } else if l.starts_with("no") {
        Some(false)
    } else {
        None
    }
}

fn split_category(label: &str, sc: Option<u32>) -> Category {
    let name = COUNT_RE.replace(label, "").to_string();
    match name.split_once(" - ") {
        Some((t, s)) => Category {
            sc,
            top: t.trim().into(),
            sub: s.trim().into(),
        },
        None => Category {
            sc,
            top: name.trim().into(),
            sub: String::new(),
        },
    }
}

/// Parse every `div.entry` on a listing page (category page, home page or single-app page).
pub fn parse_listing(html: &str, base: &Url) -> Vec<App> {
    let doc = Html::parse_document(html);
    let (s_entry, s_name, s_ver, s_sub, s_site, s_dl, s_syn, s_row, s_cell, s_a) = (
        sel("div.entry"),
        sel("a.appName"),
        sel("span.version"),
        sel("ul.subinfo li"),
        sel("ul.app-links li.website a"),
        sel("ul.app-links li.download a"),
        sel("div.synopsis"),
        sel("table.properties tr"),
        sel("th, td"),
        sel("a"),
    );
    let mut out = Vec::new();
    for e in doc.select(&s_entry) {
        let Some(a) = e.select(&s_name).next() else {
            continue;
        };
        let href = a.value().attr("href").unwrap_or("");
        let Some(id) = ID_RE.captures(href).and_then(|c| c[1].parse::<u32>().ok()) else {
            continue;
        };
        let mut app = App {
            id,
            name: text(a),
            ..Default::default()
        };
        app.page_url = format!(
            "{}index.php?id={}",
            base.join("/").map(|u| u.to_string()).unwrap_or_default(),
            id
        );
        if let Some(v) = e.select(&s_ver).next() {
            let v = text(v);
            app.version = v.strip_prefix(['v', 'V']).unwrap_or(&v).to_string();
        }
        for li in e.select(&s_sub) {
            let t = text(li);
            if app.size.is_empty() && SIZE_RE.is_match(&t) {
                app.size = t;
            } else if let Some(r) = t.strip_prefix("Released on") {
                app.released = r.trim().to_string();
            }
        }
        app.website = e
            .select(&s_site)
            .next()
            .and_then(|a| a.value().attr("href"))
            .and_then(|h| base.join(h).ok())
            .map(|u| u.to_string());
        for d in e.select(&s_dl) {
            let Some(h) = d.value().attr("href") else {
                continue;
            };
            let Ok(u) = base.join(h) else { continue };
            let label = text(d);
            let l = label.to_lowercase();
            let hs = h.to_lowercase();
            let arch = if l.contains("64") || hs.contains("dd64") {
                Arch::X64
            } else if l.contains("32") || l.contains("86") {
                Arch::X86
            } else {
                Arch::Any
            };
            app.downloads.push(Download {
                label,
                url: u.to_string(),
                arch,
            });
        }
        if let Some(s) = e.select(&s_syn).next() {
            let d = text(s);
            app.description = d.chars().take(700).collect();
        }
        for tr in e.select(&s_row) {
            let cells: Vec<ElementRef> = tr.select(&s_cell).collect();
            if cells.len() < 2 {
                continue;
            }
            let k = key(&text(cells[0]));
            let v = text(cells[1]);
            match k.as_str() {
                "category" => {
                    for ca in cells[1].select(&s_a) {
                        let sc = ca
                            .value()
                            .attr("href")
                            .and_then(|h| SC_RE.captures(h))
                            .and_then(|c| c[1].parse().ok());
                        let c = split_category(&text(ca), sc);
                        if !app.categories.contains(&c) {
                            app.categories.push(c);
                        }
                    }
                    if app.categories.is_empty() && !v.is_empty() {
                        app.categories.push(split_category(&v, None));
                    }
                }
                "runson" => app.runs_on = v,
                "writessettingsto" => app.writes_settings_to = v,
                "dependencies" => app.dependencies = v,
                "stealth" => app.stealth = yes_no(&v),
                "unicodesupport" => app.unicode = yes_no(&v),
                "pathportability" => app.path_portability = v,
                "license" => app.license = v,
                "howtoextract" => app.how_to_extract = v,
                k if k.starts_with("similar") => {
                    app.similar = v
                        .split(',')
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect()
                }
                _ => {}
            }
        }
        out.push(app);
    }
    out
}

/// Parse all.php: the full category tree with per-category app counts.
pub fn parse_all_categories(html: &str) -> Vec<CatInfo> {
    let doc = Html::parse_document(html);
    let s = sel("h2, h3 a");
    let mut top = String::new();
    let mut out: Vec<CatInfo> = Vec::new();
    for el in doc.select(&s) {
        if el.value().name() == "h2" {
            top = COUNT_RE.replace(&text(el), "").to_string();
            continue;
        }
        let Some(sc) = el
            .value()
            .attr("href")
            .and_then(|h| SC_RE.captures(h))
            .and_then(|c| c[1].parse::<u32>().ok())
        else {
            continue;
        };
        if top.is_empty() || out.iter().any(|c| c.sc == sc) {
            continue;
        }
        let t = text(el);
        let count = COUNT_RE
            .captures(&t)
            .and_then(|c| c[1].parse().ok())
            .unwrap_or(0);
        out.push(CatInfo {
            sc,
            top: top.clone(),
            sub: COUNT_RE.replace(&t, "").to_string(),
            count,
        });
    }
    out
}

/// Highest page number linked from a category page (1 when there is no pagination).
pub fn max_page(html: &str, sc: u32) -> u32 {
    static A: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"[?&;]p=(\d+)&(?:amp;)?sc=(\d+)").unwrap());
    static B: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"[?&;]sc=(\d+)&(?:amp;)?p=(\d+)").unwrap());
    let mut m = 1;
    for c in A.captures_iter(html) {
        if c[2].parse() == Ok(sc) {
            m = m.max(c[1].parse().unwrap_or(1));
        }
    }
    for c in B.captures_iter(html) {
        if c[1].parse() == Ok(sc) {
            m = m.max(c[2].parse().unwrap_or(1));
        }
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENTRY: &str = r#"<html><body>
<div class="entry group nomargin first">
 <div class="entry-sidebar group"><a class="entry-icon" href="/index.php?id=2639"><span class="entry-icon"></span></a></div>
 <div class="entry-main group">
  <h2><a class="appName" href="/index.php?id=2639">RSS Guard</a> <span class="version">v5.3.0</span> <span class="tag update">Updated</span></h2>
  <ul class="inline italic group subinfo"><li>232MB (uncompressed)</li><li>Released on 12 Nov 2026</li><li>Suggested by <a>smaragdus</a></li></ul>
  <ul class="inline app-links group">
   <li class="website"><a class="external" href="https://github.com/martinrotter/rssguard">Website</a></li>
   <li class="download"><a class="external" href="download.php?dd32=2639">Download 32-bit</a></li>
   <li class="download"><a class="external" href="download.php?dd64=2639">Download 64-bit</a></li>
   <li class="permalink"><a href="/index.php?id=2639">p</a></li>
  </ul>
  <div class="KonaBody"><div class="synopsis"><p>RSS Guard is a customizable feed reader.</p></div></div>
  <div class="table-wrap"><table class="properties">
   <tr><th>Category: <a>?</a></th><td><a href="index.php?sc=1">Internet - RSS Readers (13)</a><a href="index.php?sc=141">Productivity - Project Managers (5)</a></td></tr>
   <tr><th>Runs on: <a>?</a></th><td>Vista / Win7 / Win8 / Win10</td></tr>
   <tr><th>Stealth: <a>?</a></th><td>No</td></tr>
   <tr><th>Unicode support: <a>?</a></th><td>Yes</td></tr>
   <tr><th>License: <a>?</a></th><td>GNU GPLv3</td></tr>
   <tr><th>How to extract: <a>?</a></th><td>Download the 7z package and extract to a folder of your choice.</td></tr>
   <tr><th>Similar/alternative apps: <a>?</a></th><td>QuiteRSS, GreatNews, FeedReader</td></tr>
  </table></div>
 </div>
</div></body></html>"#;

    #[test]
    fn parses_entry() {
        let base = Url::parse("https://www.portablefreeware.com/index.php?sc=1").unwrap();
        let apps = parse_listing(ENTRY, &base);
        assert_eq!(apps.len(), 1);
        let a = &apps[0];
        assert_eq!(
            (a.id, a.name.as_str(), a.version.as_str()),
            (2639, "RSS Guard", "5.3.0")
        );
        assert_eq!(a.categories.len(), 2);
        assert_eq!(a.categories[0].top, "Internet");
        assert_eq!(a.categories[0].sub, "RSS Readers");
        assert_eq!(a.categories[0].sc, Some(1));
        assert_eq!(a.downloads.len(), 2);
        assert_eq!(a.downloads[1].arch, Arch::X64);
        assert_eq!(
            a.downloads[1].url,
            "https://www.portablefreeware.com/download.php?dd64=2639"
        );
        assert_eq!(a.stealth, Some(false));
        assert!(a.is_open_source());
        assert_eq!(a.size_mb(), Some(232.0));
        assert_eq!(a.released, "12 Nov 2026");
        assert_eq!(a.similar.len(), 3);
        assert_eq!(
            a.website.as_deref(),
            Some("https://github.com/martinrotter/rssguard")
        );
    }

    #[test]
    fn parses_category_tree_and_pages() {
        let html = r#"<h2>All categories (2873)</h2><h2>Audio</h2><div class="subcategory"><ul><li><h3><a href="index.php?sc=255">Catalogers (5)</a></h3></li>
        <li><h3><a href="index.php?sc=39">Conversion (17)</a></h3></li></ul></div><h2>Internet</h2><div class="subcategory"><ul><li><h3><a href="index.php?sc=1">RSS Readers (13)</a></h3></li></ul></div>"#;
        let c = parse_all_categories(html);
        assert_eq!(c.len(), 3);
        assert_eq!(
            (c[0].top.as_str(), c[0].sub.as_str(), c[0].count),
            ("Audio", "Catalogers", 5)
        );
        assert_eq!(c[2].top, "Internet");
        let p = r#"<a href="index.php?p=2&amp;sc=1">2</a><a href="index.php?p=3&amp;sc=1">3</a><a href="index.php?p=9&amp;sc=7">x</a>"#;
        assert_eq!(max_page(p, 1), 3);
        assert_eq!(max_page("", 1), 1);
    }

    #[test]
    fn license_detection_is_word_aware() {
        let mut a = App {
            license: "Freeware (limited)".into(),
            ..Default::default()
        };
        assert!(!a.is_open_source());
        a.license = "MIT".into();
        assert!(a.is_open_source());
    }
}
