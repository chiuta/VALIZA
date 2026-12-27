//! Settings backup/restore for portable apps.
//!
//! Portable apps keep their settings inside their own folder. At install time Valiza records a
//! manifest (relative path → SHA-256) of the files that came from the archive; anything that is
//! new or changed afterwards is *user data*. `backup` zips exactly that, `restore` puts it back,
//! and reinstall/update does both automatically so an update never wipes settings.

use crate::catalog::{Paths, now_unix, write_atomic};
use crate::install;
use anyhow::{Context, Result};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

pub(crate) fn manifest_path(p: &Paths, slug: &str) -> PathBuf {
    p.data().join("manifests").join(format!("{slug}.json"))
}

pub(crate) fn hash_file(path: &Path) -> Result<String> {
    let mut f = File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex::encode(h.finalize()))
}

fn walk(dir: &Path) -> Vec<(String, PathBuf)> {
    walkdir::WalkDir::new(dir)
        .follow_links(false)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file())
        .filter_map(|e| {
            let rel = e
                .path()
                .strip_prefix(dir)
                .ok()?
                .to_string_lossy()
                .replace('\\', "/");
            Some((rel, e.path().to_path_buf()))
        })
        .collect()
}

pub fn write_manifest(p: &Paths, slug: &str, dir: &Path) -> Result<()> {
    let m: BTreeMap<String, String> = walk(dir)
        .into_iter()
        .filter_map(|(rel, abs)| hash_file(&abs).ok().map(|h| (rel, h)))
        .collect();
    let f = manifest_path(p, slug);
    std::fs::create_dir_all(f.parent().unwrap())?;
    write_atomic(&f, &serde_json::to_vec(&m)?)
}

/// Files created or modified since install (empty when there is no manifest).
pub fn user_files(p: &Paths, slug: &str, dir: &Path) -> Vec<String> {
    let Some(m): Option<BTreeMap<String, String>> = std::fs::read_to_string(manifest_path(p, slug))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
    else {
        return vec![];
    };
    walk(dir)
        .into_iter()
        .filter(|(rel, abs)| {
            m.get(rel)
                .is_none_or(|h| hash_file(abs).map(|x| &x != h).unwrap_or(true))
        })
        .map(|(rel, _)| rel)
        .collect()
}

/// Zip the user data of an installed app into Backups/. Returns None when there is nothing to save.
pub fn backup(p: &Paths, id: u32) -> Result<Option<PathBuf>> {
    let inst = install::load_installed(p)
        .into_iter()
        .find(|i| i.id == id)
        .context("aplicația nu este instalată")?;
    let dir = p.apps().join(&inst.slug);
    let files = user_files(p, &inst.slug, &dir);
    if files.is_empty() {
        return Ok(None);
    }
    std::fs::create_dir_all(p.backups())?;
    let out = p
        .backups()
        .join(format!("{}-{}.zip", inst.slug, now_unix()));
    // write under a temporary name so a failed backup is never taken for the latest one
    let part = out.with_extension("part");
    let write = || -> Result<()> {
        let mut w = zip::ZipWriter::new(File::create(&part)?);
        let opt = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            .large_file(true);
        for rel in &files {
            w.start_file(rel.as_str(), opt)?;
            let mut f = File::open(dir.join(rel)).with_context(|| format!("nu pot citi {rel}"))?;
            std::io::copy(&mut f, &mut w)?;
        }
        w.finish()?.flush()?;
        Ok(())
    };
    if let Err(e) = write() {
        let _ = std::fs::remove_file(&part);
        return Err(e);
    }
    std::fs::rename(&part, &out)?;
    Ok(Some(out))
}

/// Extract a backup zip over an app folder (path-safe). Returns the number of files restored.
pub fn restore_file(zip_path: &Path, dir: &Path) -> Result<usize> {
    let n = zip::ZipArchive::new(File::open(zip_path)?)?.len();
    install::extract_zip(zip_path, dir)?;
    Ok(n)
}

pub fn latest_backup(p: &Paths, slug: &str) -> Option<PathBuf> {
    let prefix = format!("{slug}-");
    let mut v: Vec<(u64, PathBuf)> = std::fs::read_dir(p.backups())
        .ok()?
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let n = e.file_name().to_string_lossy().to_string();
            let ts = n
                .strip_prefix(&prefix)?
                .strip_suffix(".zip")?
                .parse::<u64>()
                .ok()?;
            Some((ts, e.path()))
        })
        .collect();
    v.sort();
    v.pop().map(|(_, p)| p)
}

pub fn restore(p: &Paths, id: u32, file: Option<PathBuf>) -> Result<usize> {
    let inst = install::load_installed(p)
        .into_iter()
        .find(|i| i.id == id)
        .context("aplicația nu este instalată")?;
    let z = file
        .or_else(|| latest_backup(p, &inst.slug))
        .context("nu există niciun backup")?;
    restore_file(&z, &p.apps().join(&inst.slug))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_user_files_and_roundtrips() {
        let root = std::env::temp_dir().join(format!("valiza-bk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let p = Paths::new(&root);
        p.ensure().unwrap();
        let dir = p.apps().join("demo-1");
        std::fs::create_dir_all(dir.join("Data")).unwrap();
        std::fs::write(dir.join("demo.exe"), b"MZ").unwrap();
        std::fs::write(dir.join("demo.ini"), b"a=1").unwrap();
        write_manifest(&p, "demo-1", &dir).unwrap();
        assert!(user_files(&p, "demo-1", &dir).is_empty());
        std::fs::write(dir.join("demo.ini"), b"a=2").unwrap(); // modified setting
        std::fs::write(dir.join("Data/profile.db"), b"x").unwrap(); // new user data
        let mut u = user_files(&p, "demo-1", &dir);
        u.sort();
        assert_eq!(u, vec!["Data/profile.db", "demo.ini"]);
        // zip them, wipe, restore
        let z = root.join("t.zip");
        let mut w = zip::ZipWriter::new(File::create(&z).unwrap());
        for rel in &u {
            w.start_file(rel, zip::write::SimpleFileOptions::default())
                .unwrap();
            w.write_all(&std::fs::read(dir.join(rel)).unwrap()).unwrap();
        }
        w.finish().unwrap();
        std::fs::remove_dir_all(dir.join("Data")).unwrap();
        std::fs::write(dir.join("demo.ini"), b"a=1").unwrap();
        assert_eq!(restore_file(&z, &dir).unwrap(), 2);
        assert_eq!(std::fs::read(dir.join("demo.ini")).unwrap(), b"a=2");
        assert!(dir.join("Data/profile.db").exists());
        // large files are user data too
        File::create(dir.join("Data/big.bin"))
            .unwrap()
            .set_len(201 * 1024 * 1024)
            .unwrap();
        assert!(user_files(&p, "demo-1", &dir).contains(&"Data/big.bin".to_string()));
        let _ = std::fs::remove_dir_all(&root);
    }
}
