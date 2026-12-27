//! Portable "pack": the list of installed apps plus the user's settings, in one zip.
//! `export` on one stick, `import-pack` on another: missing apps are installed from the catalog,
//! then the settings are put back.

use crate::backup;
use crate::catalog::{Paths, now_unix};
use crate::install;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;

#[derive(Serialize, Deserialize, Debug)]
pub struct PackApp {
    pub id: u32,
    pub slug: String,
    pub name: String,
    pub version: String,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct PackMeta {
    pub format: u32,
    pub created_unix: u64,
    pub apps: Vec<PackApp>,
}

/// Returns (apps, settings files).
pub fn export(p: &Paths, ids: &[u32], out: &Path) -> Result<(usize, usize)> {
    let inst = install::load_installed(p);
    let chosen: Vec<_> = inst
        .iter()
        .filter(|i| ids.is_empty() || ids.contains(&i.id))
        .collect();
    anyhow::ensure!(!chosen.is_empty(), "nicio aplicație instalată de exportat");
    let meta = PackMeta {
        format: 1,
        created_unix: now_unix(),
        apps: chosen
            .iter()
            .map(|i| PackApp {
                id: i.id,
                slug: i.slug.clone(),
                name: i.name.clone(),
                version: i.version.clone(),
            })
            .collect(),
    };
    let mut w = zip::ZipWriter::new(
        File::create(out).with_context(|| format!("creating {}", out.display()))?,
    );
    let opt = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .large_file(true);
    w.start_file("pack.json", opt)?;
    w.write_all(&serde_json::to_vec_pretty(&meta)?)?;
    let mut files = 0;
    for i in chosen {
        let dir = p.apps().join(&i.slug);
        for rel in backup::user_files(p, &i.slug, &dir) {
            w.start_file(format!("settings/{}/{rel}", i.slug), opt)?;
            std::io::copy(&mut File::open(dir.join(&rel))?, &mut w)?;
            files += 1;
        }
    }
    w.finish()?;
    Ok((meta.apps.len(), files))
}

pub fn read_meta(file: &Path) -> Result<PackMeta> {
    let mut z = zip::ZipArchive::new(File::open(file)?)?;
    let mut s = String::new();
    z.by_name("pack.json")
        .context("pack.json lipsește — nu este un pachet VALIZA")?
        .read_to_string(&mut s)?;
    let m: PackMeta = serde_json::from_str(&s)?;
    anyhow::ensure!(m.format == 1, "format de pachet necunoscut: {}", m.format);
    Ok(m)
}

/// Put the settings of a pack back into the matching installed apps. Returns files restored.
pub fn restore_settings(p: &Paths, file: &Path) -> Result<usize> {
    let installed = install::load_installed(p);
    let mut z = zip::ZipArchive::new(File::open(file)?)?;
    let mut n = 0;
    for k in 0..z.len() {
        let mut e = z.by_index(k)?;
        if e.is_dir() || e.is_symlink() {
            continue;
        }
        let Ok(name) = e.name().map(|n| n.to_string()) else {
            continue;
        };
        let Some(rest) = name.strip_prefix("settings/") else {
            continue;
        };
        let Some((slug, rel)) = rest.split_once('/') else {
            continue;
        };
        if !installed.iter().any(|i| i.slug == slug) {
            continue; // app not installed here
        }
        let Some(rel) = install::safe_rel(rel) else {
            continue;
        };
        let target = p.apps().join(slug).join(rel);
        if let Some(d) = target.parent() {
            std::fs::create_dir_all(d)?;
        }
        std::io::copy(&mut e, &mut File::create(&target)?)?;
        n += 1;
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::install::Installed;

    fn setup(name: &str) -> Paths {
        let root = std::env::temp_dir().join(format!("valiza-pack-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let p = Paths::new(&root);
        p.ensure().unwrap();
        let dir = p.apps().join("demo-1");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("demo.exe"), b"MZ").unwrap();
        let rec = vec![Installed {
            id: 1,
            slug: "demo-1".into(),
            name: "Demo".into(),
            version: "1".into(),
            exe: None,
            sha256: String::new(),
            source_url: String::new(),
            installed_unix: 0,
            cats: vec![],
            signature: None,
            pinned: false,
        }];
        std::fs::write(p.installed_file(), serde_json::to_vec(&rec).unwrap()).unwrap();
        backup::write_manifest(&p, "demo-1", &dir).unwrap();
        p
    }

    #[test]
    fn export_then_restore_on_another_root() {
        let a = setup("a");
        let b = setup("b");
        std::fs::write(a.apps().join("demo-1/demo.ini"), b"theme=dark").unwrap();
        let z = a.root.join("p.zip");
        assert_eq!(export(&a, &[], &z).unwrap(), (1, 1));
        let meta = read_meta(&z).unwrap();
        assert_eq!(meta.apps[0].name, "Demo");
        assert_eq!(restore_settings(&b, &z).unwrap(), 1);
        assert_eq!(
            std::fs::read(b.apps().join("demo-1/demo.ini")).unwrap(),
            b"theme=dark"
        );
        let _ = std::fs::remove_dir_all(&a.root);
        let _ = std::fs::remove_dir_all(&b.root);
    }
}
