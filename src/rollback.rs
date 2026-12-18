//! One-step rollback: when an app is replaced by a different version, the old folder, its
//! install record and its file manifest are kept (Apps/.prev/<slug>, Data/prev/<slug>.json).
//! `rollback` swaps the two, carrying the user's current settings back to the old version,
//! so running it twice rolls forward again.

use crate::backup;
use crate::catalog::{Paths, write_atomic};
use crate::install::{self, Installed};
use anyhow::{Context, Result};
use std::path::{Path, PathBuf};

pub fn prev_dir(p: &Paths, slug: &str) -> PathBuf {
    p.apps().join(".prev").join(slug)
}

fn prev_rec_path(p: &Paths, slug: &str) -> PathBuf {
    p.data().join("prev").join(format!("{slug}.json"))
}

fn manifest(p: &Paths, slug: &str, prev: bool) -> PathBuf {
    p.data().join("manifests").join(if prev {
        format!("{slug}.prev.json")
    } else {
        format!("{slug}.json")
    })
}

/// The record of the version that a rollback would restore.
pub fn previous(p: &Paths, slug: &str) -> Option<Installed> {
    if !prev_dir(p, slug).is_dir() {
        return None;
    }
    serde_json::from_str(&std::fs::read_to_string(prev_rec_path(p, slug)).ok()?).ok()
}

/// Move the current app folder aside as the "previous version".
pub fn save_prev(p: &Paths, rec: &Installed, final_dir: &Path) -> Result<()> {
    let pd = prev_dir(p, &rec.slug);
    std::fs::create_dir_all(pd.parent().unwrap())?;
    let _ = std::fs::remove_dir_all(&pd);
    std::fs::rename(final_dir, &pd)?;
    let rp = prev_rec_path(p, &rec.slug);
    std::fs::create_dir_all(rp.parent().unwrap())?;
    write_atomic(&rp, &serde_json::to_vec_pretty(rec)?)?;
    let m = manifest(p, &rec.slug, false);
    if m.exists() {
        let _ = std::fs::copy(&m, manifest(p, &rec.slug, true));
    }
    Ok(())
}

pub fn drop_prev(p: &Paths, slug: &str) {
    let _ = std::fs::remove_dir_all(prev_dir(p, slug));
    let _ = std::fs::remove_file(prev_rec_path(p, slug));
    let _ = std::fs::remove_file(manifest(p, slug, true));
}

/// Remove every kept previous version. Returns the freed bytes.
pub fn drop_all(p: &Paths) -> u64 {
    let size: u64 = walkdir::WalkDir::new(p.apps().join(".prev"))
        .into_iter()
        .filter_map(|e| e.ok())
        .filter_map(|e| e.metadata().ok())
        .filter(|m| m.is_file())
        .map(|m| m.len())
        .sum();
    let _ = std::fs::remove_dir_all(p.apps().join(".prev"));
    let _ = std::fs::remove_dir_all(p.data().join("prev"));
    if let Ok(rd) = std::fs::read_dir(p.data().join("manifests")) {
        for e in rd.filter_map(|e| e.ok()) {
            if e.file_name().to_string_lossy().ends_with(".prev.json") {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    size
}

/// Swap current and previous version. Returns (version rolled back from, version now active).
pub fn rollback(p: &Paths, id: u32) -> Result<(String, String)> {
    let cur = install::load_installed(p)
        .into_iter()
        .find(|i| i.id == id)
        .context("aplicația nu este instalată")?;
    let prev = previous(p, &cur.slug).context("nu există o versiune anterioară păstrată")?;
    let saved = backup::backup(p, id)?; // the user's current settings
    let dir = p.apps().join(&cur.slug);
    let pd = prev_dir(p, &cur.slug);
    let tmp = p.apps().join(format!(".rollback-{}", cur.slug));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::rename(&dir, &tmp)?;
    if let Err(e) = std::fs::rename(&pd, &dir) {
        let _ = std::fs::rename(&tmp, &dir);
        return Err(e.into());
    }
    std::fs::rename(&tmp, &pd)?;
    write_atomic(
        &prev_rec_path(p, &cur.slug),
        &serde_json::to_vec_pretty(&cur)?,
    )?;
    let restored = Installed {
        pinned: cur.pinned,
        ..prev.clone()
    };
    install::with_installed(p, |v| {
        v.retain(|i| i.id != id);
        v.push(restored);
        v.sort_by_key(|i| i.name.to_lowercase());
    })?;
    // manifests follow their versions
    let (m, mp) = (manifest(p, &cur.slug, false), manifest(p, &cur.slug, true));
    if mp.exists() {
        let t = m.with_extension("swap");
        if m.exists() {
            std::fs::rename(&m, &t)?;
        }
        std::fs::rename(&mp, &m)?;
        if t.exists() {
            std::fs::rename(&t, &mp)?;
        }
    }
    if let Some(z) = saved {
        backup::restore_file(&z, &dir)?;
    }
    Ok((cur.version, prev.version))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(v: &str) -> Installed {
        Installed {
            id: 1,
            slug: "demo-1".into(),
            name: "Demo".into(),
            version: v.into(),
            exe: None,
            sha256: String::new(),
            source_url: String::new(),
            installed_unix: 0,
            cats: vec![],
            signature: None,
            pinned: false,
        }
    }

    #[test]
    fn rollback_and_forward_keep_settings() {
        let root = std::env::temp_dir().join(format!("valiza-rb-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let p = Paths::new(&root);
        p.ensure().unwrap();
        let dir = p.apps().join("demo-1");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("app.bin"), b"v1").unwrap();
        backup::write_manifest(&p, "demo-1", &dir).unwrap();
        // "update": v1 goes aside, v2 takes its place
        save_prev(&p, &rec("1"), &dir).unwrap();
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("app.bin"), b"v2").unwrap();
        backup::write_manifest(&p, "demo-1", &dir).unwrap();
        std::fs::write(
            p.installed_file(),
            serde_json::to_vec(&vec![rec("2")]).unwrap(),
        )
        .unwrap();
        std::fs::write(dir.join("my.ini"), b"mine").unwrap(); // user setting made on v2

        assert_eq!(rollback(&p, 1).unwrap(), ("2".into(), "1".into()));
        assert_eq!(std::fs::read(dir.join("app.bin")).unwrap(), b"v1");
        assert_eq!(std::fs::read(dir.join("my.ini")).unwrap(), b"mine"); // settings travelled back
        assert_eq!(install::load_installed(&p)[0].version, "1");
        // and forward again
        assert_eq!(rollback(&p, 1).unwrap(), ("1".into(), "2".into()));
        assert_eq!(std::fs::read(dir.join("app.bin")).unwrap(), b"v2");
        drop_prev(&p, "demo-1");
        assert!(previous(&p, "demo-1").is_none());
        let _ = std::fs::remove_dir_all(&root);
    }
}
