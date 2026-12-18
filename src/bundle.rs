//! Category bundles: "Internet", "Jocuri", "Grafică", "Utilitare" … generated from the catalog,
//! plus user-defined bundles in Data/bundles.json.

use crate::catalog::{Catalog, Paths};
use crate::model::{App, ro_name, slugify};
use anyhow::Result;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Default, Debug)]
#[serde(default)]
pub struct Filter {
    /// only apps whose license looks open source
    pub open_source: bool,
    /// only apps that leave no traces on the host ("Stealth: Yes")
    pub stealth: bool,
    /// skip apps larger than this (MB, uncompressed)
    pub max_mb: Option<f64>,
    /// keep at most N apps
    pub limit: Option<usize>,
    /// restrict to these sub-categories (case-insensitive)
    pub subs: Vec<String>,
    /// app names to leave out
    pub exclude: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Default, Debug)]
#[serde(default)]
pub struct Bundle {
    pub id: String,
    pub name: String,
    /// top-level site categories included
    pub top: Vec<String>,
    /// extra apps by name or id, regardless of category
    pub names: Vec<String>,
    pub filter: Filter,
}

/// One bundle per top-level category.
pub fn auto_bundles(cat: &Catalog) -> Vec<Bundle> {
    cat.top_categories()
        .into_iter()
        .map(|t| Bundle {
            id: slugify(&t),
            name: ro_name(&t),
            top: vec![t],
            ..Default::default()
        })
        .collect()
}

const CURATED: &str = include_str!("curated.json");

/// Hand-picked "recommended" bundles, matched by app name against the catalog (names that the
/// catalog does not contain are simply skipped — see `unmatched`).
pub fn curated_bundles() -> Vec<Bundle> {
    serde_json::from_str(CURATED).unwrap_or_default()
}

/// Names of a bundle that match no app in the catalog.
pub fn unmatched(cat: &Catalog, b: &Bundle) -> Vec<String> {
    b.names
        .iter()
        .filter(|n| !cat.apps.iter().any(|a| name_matches(n, a)))
        .cloned()
        .collect()
}

fn name_matches(n: &str, a: &App) -> bool {
    let (n, an) = (n.to_lowercase(), a.name.to_lowercase());
    an == n || an.starts_with(&format!("{n} ")) || n.parse::<u32>() == Ok(a.id)
}

pub fn custom_bundles(p: &Paths) -> Vec<Bundle> {
    std::fs::read_to_string(p.bundles_file())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_custom(p: &Paths, v: &[Bundle]) -> Result<()> {
    p.ensure()?;
    crate::catalog::write_atomic(&p.bundles_file(), &serde_json::to_vec_pretty(v)?)
}

pub fn all_bundles(cat: &Catalog, p: &Paths) -> Vec<Bundle> {
    let mut v = auto_bundles(cat);
    v.extend(
        curated_bundles()
            .into_iter()
            .filter(|b| !unmatched(cat, b).len().eq(&b.names.len())),
    );
    for c in custom_bundles(p) {
        v.retain(|b| b.id != c.id); // a custom bundle overrides the automatic one with the same id
        v.push(c);
    }
    v
}

pub fn find_bundle(cat: &Catalog, p: &Paths, id: &str) -> Result<Bundle> {
    let idl = slugify(id);
    all_bundles(cat, p)
        .into_iter()
        .find(|b| b.id == idl || b.name.to_lowercase() == id.to_lowercase())
        .ok_or_else(|| anyhow::anyhow!("no bundle '{id}' (see `valiza bundles`)"))
}

fn passes(a: &App, f: &Filter) -> bool {
    !a.downloads.is_empty()
        && (!f.open_source || a.is_open_source())
        && (!f.stealth || a.stealth == Some(true))
        && f.max_mb.is_none_or(|m| a.size_mb().is_none_or(|s| s <= m))
        && (f.subs.is_empty()
            || a.categories
                .iter()
                .any(|c| f.subs.iter().any(|s| s.eq_ignore_ascii_case(&c.sub))))
        && !f.exclude.iter().any(|e| e.eq_ignore_ascii_case(&a.name))
}

/// Apps of a bundle after applying the bundle's own filter and the caller's extra filter.
pub fn resolve<'a>(cat: &'a Catalog, b: &Bundle, extra: &Filter) -> Vec<&'a App> {
    let mut v: Vec<&App> = cat
        .apps
        .iter()
        .filter(|a| {
            let in_cat = a
                .categories
                .iter()
                .any(|c| b.top.iter().any(|t| t.eq_ignore_ascii_case(&c.top)));
            let named = b.names.iter().any(|n| name_matches(n, a));
            (in_cat || named) && passes(a, &b.filter) && passes(a, extra)
        })
        .collect();
    v.sort_by_key(|a| a.name.to_lowercase());
    if let Some(n) = extra.limit.or(b.filter.limit) {
        v.truncate(n);
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::*;

    fn app(id: u32, name: &str, top: &str, lic: &str, mb: &str) -> App {
        App {
            id,
            name: name.into(),
            license: lic.into(),
            size: mb.into(),
            categories: vec![Category {
                sc: Some(1),
                top: top.into(),
                sub: "X".into(),
            }],
            downloads: vec![Download {
                label: "Download".into(),
                url: "https://x/".into(),
                arch: Arch::Any,
            }],
            ..Default::default()
        }
    }

    #[test]
    fn bundles_and_filters() {
        let cat = Catalog {
            categories: vec![
                CatInfo {
                    sc: 1,
                    top: "Internet".into(),
                    sub: "X".into(),
                    count: 2,
                },
                CatInfo {
                    sc: 2,
                    top: "Games".into(),
                    sub: "X".into(),
                    count: 1,
                },
            ],
            apps: vec![
                app(1, "Alpha", "Internet", "GPL", "10MB"),
                app(2, "Beta", "Internet", "Freeware", "500MB"),
                app(3, "Gamma", "Games", "MIT", "1MB"),
            ],
            ..Default::default()
        };
        let bs = auto_bundles(&cat);
        assert_eq!(bs.len(), 2);
        assert_eq!(bs[1].name, "Jocuri");
        let none = Filter::default();
        assert_eq!(resolve(&cat, &bs[0], &none).len(), 2);
        let f = Filter {
            open_source: true,
            ..Default::default()
        };
        assert_eq!(resolve(&cat, &bs[0], &f)[0].name, "Alpha");
        let f = Filter {
            max_mb: Some(100.0),
            ..Default::default()
        };
        assert_eq!(resolve(&cat, &bs[0], &f).len(), 1);
    }
}
