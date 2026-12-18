//! On-disk layout and the catalog file.
//!
//! root/
//!   Data/catalog.json  Data/installed.json  Data/bundles.json
//!   Cache/html/  Cache/downloads/
//!   Apps/<slug>/

use crate::model::{App, CatInfo};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct Paths {
    pub root: PathBuf,
}

impl Paths {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Paths { root: root.into() }
    }
    pub fn data(&self) -> PathBuf {
        self.root.join("Data")
    }
    pub fn apps(&self) -> PathBuf {
        self.root.join("Apps")
    }
    pub fn cache(&self) -> PathBuf {
        self.root.join("Cache")
    }
    pub fn backups(&self) -> PathBuf {
        self.root.join("Backups")
    }
    pub fn catalog_file(&self) -> PathBuf {
        self.data().join("catalog.json")
    }
    pub fn installed_file(&self) -> PathBuf {
        self.data().join("installed.json")
    }
    pub fn bundles_file(&self) -> PathBuf {
        self.data().join("bundles.json")
    }
    pub fn ensure(&self) -> Result<()> {
        for d in [
            self.data(),
            self.apps(),
            self.backups(),
            self.cache().join("html"),
            self.cache().join("downloads"),
        ] {
            std::fs::create_dir_all(&d).with_context(|| format!("creating {}", d.display()))?;
        }
        Ok(())
    }
}

#[derive(Serialize, Deserialize, Default, Clone)]
pub struct Catalog {
    pub generated_unix: u64,
    pub source: String,
    pub categories: Vec<CatInfo>,
    pub apps: Vec<App>,
}

impl Catalog {
    pub fn load(p: &Paths) -> Result<Catalog> {
        let f = p.catalog_file();
        let s = std::fs::read_to_string(&f)
            .with_context(|| format!("no catalog at {} — run `valiza index` first", f.display()))?;
        Ok(serde_json::from_str(&s)?)
    }

    pub fn save(&self, p: &Paths) -> Result<()> {
        p.ensure()?;
        write_atomic(&p.catalog_file(), &serde_json::to_vec(self)?)
    }

    pub fn by_id(&self, id: u32) -> Option<&App> {
        self.apps.iter().find(|a| a.id == id)
    }

    /// Find by numeric id, slug, exact name, or a unique substring of the name.
    pub fn find(&self, q: &str) -> Result<&App> {
        let ql = q.trim().to_lowercase();
        if let Ok(id) = ql.parse::<u32>()
            && let Some(a) = self.by_id(id)
        {
            return Ok(a);
        }
        if let Some(a) = self
            .apps
            .iter()
            .find(|a| a.slug() == ql || a.name.to_lowercase() == ql)
        {
            return Ok(a);
        }
        let hits: Vec<&App> = self
            .apps
            .iter()
            .filter(|a| a.name.to_lowercase().contains(&ql))
            .collect();
        match hits.len() {
            0 => anyhow::bail!("no app matches '{q}'"),
            1 => Ok(hits[0]),
            _ => anyhow::bail!(
                "'{q}' is ambiguous: {}",
                hits.iter()
                    .take(8)
                    .map(|a| format!("{} ({})", a.name, a.id))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        }
    }

    pub fn search<'a>(&'a self, q: &str, top: Option<&str>, sub: Option<&str>) -> Vec<&'a App> {
        let ql = q.to_lowercase();
        self.apps
            .iter()
            .filter(|a| {
                (ql.is_empty()
                    || a.name.to_lowercase().contains(&ql)
                    || a.description.to_lowercase().contains(&ql))
                    && top
                        .is_none_or(|t| a.categories.iter().any(|c| c.top.eq_ignore_ascii_case(t)))
                    && sub
                        .is_none_or(|s| a.categories.iter().any(|c| c.sub.eq_ignore_ascii_case(s)))
            })
            .collect()
    }

    pub fn top_categories(&self) -> Vec<String> {
        let mut v: Vec<String> = Vec::new();
        for c in &self.categories {
            if !v.contains(&c.top) {
                v.push(c.top.clone());
            }
        }
        v
    }
}

pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

pub fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}
