//! What changed between two catalog snapshots (written after every `index`), and an
//! integrity check of installed program files against the hashes recorded at install time.

use crate::backup;
use crate::catalog::{Catalog, Paths, now_unix, write_atomic};
use crate::install::Installed;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

#[derive(Serialize, Deserialize, Default, Clone, Debug, PartialEq)]
pub struct Item {
    pub id: u32,
    pub name: String,
    pub version: String,
}

#[derive(Serialize, Deserialize, Default, Clone, Debug, PartialEq)]
pub struct Upd {
    pub id: u32,
    pub name: String,
    pub from: String,
    pub to: String,
}

#[derive(Serialize, Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct Changes {
    pub generated_unix: u64,
    pub added: Vec<Item>,
    pub updated: Vec<Upd>,
    pub removed: Vec<Item>,
}

impl Changes {
    pub fn is_empty(&self) -> bool {
        self.added.is_empty() && self.updated.is_empty() && self.removed.is_empty()
    }
}

pub fn diff(old: &Catalog, new: &Catalog) -> Changes {
    let o: HashMap<u32, _> = old.apps.iter().map(|a| (a.id, a)).collect();
    let n: HashMap<u32, _> = new.apps.iter().map(|a| (a.id, a)).collect();
    let item = |a: &crate::model::App| Item {
        id: a.id,
        name: a.name.clone(),
        version: a.version.clone(),
    };
    let mut c = Changes {
        generated_unix: now_unix(),
        ..Default::default()
    };
    for a in &new.apps {
        match o.get(&a.id) {
            None => c.added.push(item(a)),
            Some(b) if b.version != a.version => c.updated.push(Upd {
                id: a.id,
                name: a.name.clone(),
                from: b.version.clone(),
                to: a.version.clone(),
            }),
            _ => {}
        }
    }
    c.removed = old
        .apps
        .iter()
        .filter(|a| !n.contains_key(&a.id))
        .map(item)
        .collect();
    c
}

fn file(p: &Paths) -> std::path::PathBuf {
    p.data().join("changes.json")
}

pub fn save(p: &Paths, c: &Changes) -> anyhow::Result<()> {
    write_atomic(&file(p), &serde_json::to_vec_pretty(c)?)
}

pub fn load(p: &Paths) -> Option<Changes> {
    serde_json::from_str(&std::fs::read_to_string(file(p)).ok()?).ok()
}

#[derive(Debug, Default, PartialEq)]
pub struct Report {
    pub modified: Vec<String>,
    pub missing: Vec<String>,
    /// false when no manifest was recorded (nothing to compare against)
    pub checked: bool,
}

fn is_program_file(rel: &str) -> bool {
    let ext = rel.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    matches!(
        ext.as_str(),
        "exe"
            | "dll"
            | "sys"
            | "ocx"
            | "com"
            | "scr"
            | "bat"
            | "cmd"
            | "ps1"
            | "jar"
            | "so"
            | "msi"
    )
}

/// Compare program files (exe, dll, scripts…) with the hashes taken right after install.
/// Documents and settings are ignored on purpose: those are expected to change.
pub fn check(p: &Paths, inst: &Installed) -> Report {
    let dir = p.apps().join(&inst.slug);
    let Some(m): Option<BTreeMap<String, String>> =
        std::fs::read_to_string(backup::manifest_path(p, &inst.slug))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
    else {
        return Report::default();
    };
    let mut r = Report {
        checked: true,
        ..Default::default()
    };
    for (rel, h) in m.iter().filter(|(rel, _)| is_program_file(rel)) {
        let f = dir.join(rel);
        if !f.exists() {
            r.missing.push(rel.clone());
        } else if backup::hash_file(&f).map(|x| &x != h).unwrap_or(true) {
            r.modified.push(rel.clone());
        }
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::App;

    fn cat(v: &[(u32, &str, &str)]) -> Catalog {
        Catalog {
            apps: v
                .iter()
                .map(|(id, n, ver)| App {
                    id: *id,
                    name: n.to_string(),
                    version: ver.to_string(),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        }
    }

    #[test]
    fn diff_finds_added_updated_removed() {
        let c = diff(
            &cat(&[(1, "A", "1"), (2, "B", "1"), (3, "C", "1")]),
            &cat(&[(1, "A", "2"), (2, "B", "1"), (4, "D", "1")]),
        );
        assert_eq!(c.added.len(), 1);
        assert_eq!(c.added[0].name, "D");
        assert_eq!(
            c.updated,
            vec![Upd {
                id: 1,
                name: "A".into(),
                from: "1".into(),
                to: "2".into()
            }]
        );
        assert_eq!(c.removed[0].name, "C");
    }

    #[test]
    fn check_flags_changed_program_files_only() {
        let root = std::env::temp_dir().join(format!("valiza-chk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let p = Paths::new(&root);
        p.ensure().unwrap();
        let dir = p.apps().join("x-1");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.exe"), b"1").unwrap();
        std::fs::write(dir.join("b.dll"), b"1").unwrap();
        std::fs::write(dir.join("c.ini"), b"1").unwrap();
        backup::write_manifest(&p, "x-1", &dir).unwrap();
        let inst = Installed {
            id: 1,
            slug: "x-1".into(),
            name: "X".into(),
            version: "1".into(),
            exe: None,
            sha256: String::new(),
            source_url: String::new(),
            installed_unix: 0,
            cats: vec![],
            signature: None,
            pinned: false,
        };
        assert_eq!(
            check(&p, &inst),
            Report {
                checked: true,
                ..Default::default()
            }
        );
        std::fs::write(dir.join("a.exe"), b"tampered").unwrap();
        std::fs::remove_file(dir.join("b.dll")).unwrap();
        std::fs::write(dir.join("c.ini"), b"changed").unwrap();
        let r = check(&p, &inst);
        assert_eq!(
            (r.modified, r.missing),
            (vec!["a.exe".to_string()], vec!["b.dll".to_string()])
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
