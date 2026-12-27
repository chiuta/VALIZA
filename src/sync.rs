//! Declarative setup: a manifest says which bundles/apps should be present; `sync` makes the
//! installed set match (installs missing, updates outdated, optionally prunes extras).

use crate::bundle::{self, Filter};
use crate::catalog::{Catalog, Paths};
use crate::install::Installed;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct BundleRef {
    pub id: String,
    pub filter: Filter,
}

#[derive(Serialize, Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct Manifest {
    pub bundles: Vec<BundleRef>,
    /// extra apps by name or id
    pub apps: Vec<String>,
    /// apps never wanted, even if a bundle contains them
    pub exclude: Vec<String>,
}

#[derive(Debug, Default, PartialEq)]
pub struct Plan {
    pub install: Vec<u32>,
    pub update: Vec<u32>,
    pub prune: Vec<u32>,
    /// manifest entries that match nothing in the catalog
    pub missing: Vec<String>,
}

pub fn plan(cat: &Catalog, p: &Paths, m: &Manifest, inst: &[Installed]) -> Plan {
    let mut plan = Plan::default();
    let mut want: Vec<u32> = Vec::new();
    for b in &m.bundles {
        match bundle::find_bundle(cat, p, &b.id) {
            Ok(bd) => want.extend(bundle::resolve(cat, &bd, &b.filter).iter().map(|a| a.id)),
            Err(_) => plan.missing.push(format!("pachet {}", b.id)),
        }
    }
    for n in &m.apps {
        match cat.find(n) {
            Ok(a) => want.push(a.id),
            Err(_) => {
                // an id missing from the catalog is still wanted
                if let Ok(id) = n.trim().parse::<u32>() {
                    want.push(id);
                }
                plan.missing.push(n.clone());
            }
        }
    }
    let excluded: Vec<u32> = m
        .exclude
        .iter()
        .filter_map(|n| cat.find(n).ok().map(|a| a.id))
        .collect();
    want.retain(|id| !excluded.contains(id));
    want.sort_unstable();
    want.dedup();
    for id in &want {
        match inst.iter().find(|i| i.id == *id) {
            None => plan.install.push(*id),
            Some(i) if !i.pinned && cat.by_id(*id).is_some_and(|a| a.version != i.version) => {
                plan.update.push(*id)
            }
            _ => {}
        }
    }
    plan.prune = inst
        .iter()
        .filter(|i| !want.contains(&i.id) && !i.pinned)
        .map(|i| i.id)
        .collect();
    plan
}

/// A manifest describing what is installed right now.
pub fn from_installed(inst: &[Installed]) -> Manifest {
    Manifest {
        apps: inst.iter().map(|i| i.id.to_string()).collect(),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::*;

    fn app(id: u32, name: &str, top: &str, v: &str) -> App {
        App {
            id,
            name: name.into(),
            version: v.into(),
            categories: vec![Category {
                sc: Some(1),
                top: top.into(),
                sub: "x".into(),
            }],
            downloads: vec![Download {
                label: "d".into(),
                url: "http://x/".into(),
                arch: Arch::Any,
            }],
            ..Default::default()
        }
    }

    fn rec(id: u32, v: &str, pinned: bool) -> Installed {
        Installed {
            id,
            slug: format!("a-{id}"),
            name: format!("A{id}"),
            version: v.into(),
            exe: None,
            sha256: String::new(),
            source_url: String::new(),
            installed_unix: 0,
            cats: vec![],
            signature: None,
            pinned,
        }
    }

    #[test]
    fn plans_install_update_prune() {
        let cat = Catalog {
            categories: vec![CatInfo {
                sc: 1,
                top: "Internet".into(),
                sub: "x".into(),
                count: 3,
            }],
            apps: vec![
                app(1, "One", "Internet", "2"),
                app(2, "Two", "Internet", "1"),
                app(3, "Three", "Games", "1"),
                app(4, "Four", "Games", "1"),
            ],
            ..Default::default()
        };
        let p = Paths::new(std::env::temp_dir().join("valiza-sync-none"));
        let m = Manifest {
            bundles: vec![BundleRef {
                id: "internet".into(),
                ..Default::default()
            }],
            apps: vec!["Three".into(), "Nope".into()],
            exclude: vec!["Two".into()],
        };
        // installed: 1 (old version), 4 (not wanted), 3 pinned+not wanted
        let inst = vec![rec(1, "1", false), rec(4, "1", false), rec(3, "0", true)];
        let pl = plan(&cat, &p, &m, &inst);
        assert_eq!(pl.install, Vec::<u32>::new()); // Three is installed (pinned) -> nothing to install
        assert_eq!(pl.update, vec![1]);
        assert_eq!(pl.prune, vec![4]);
        assert_eq!(pl.missing, vec!["Nope".to_string()]);
        // a numeric id gone from the catalog is not pruned
        let m = Manifest {
            apps: vec!["99".into()],
            ..Default::default()
        };
        assert!(plan(&cat, &p, &m, &[rec(99, "1", false)]).prune.is_empty());
    }
}
