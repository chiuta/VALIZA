//! `valiza self-update`: replace the running binaries with the latest GitHub release.
//! Refuses to install anything whose SHA-256 it cannot verify from the release itself.

use crate::crawl::http_client;
use crate::install::asset_sha256;
use anyhow::{Context, Result};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};

pub const REPO: &str = "chiuta/valiza";
const MAX_BYTES: u64 = 300 * 1024 * 1024;

fn api_url() -> String {
    // VALIZA_UPDATE_API lets tests (or a mirror) point somewhere else
    std::env::var("VALIZA_UPDATE_API")
        .unwrap_or_else(|_| format!("https://api.github.com/repos/{REPO}/releases/latest"))
}

pub fn parse_version(s: &str) -> Vec<u64> {
    s.trim_start_matches(['v', 'V'])
        .split(|c: char| !c.is_ascii_digit())
        .filter(|x| !x.is_empty())
        .filter_map(|x| x.parse().ok())
        .collect()
}

pub fn is_newer(remote: &str, local: &str) -> bool {
    let (mut r, mut l) = (parse_version(remote), parse_version(local));
    let n = r.len().max(l.len());
    r.resize(n, 0);
    l.resize(n, 0);
    r > l
}

fn platform_keyword() -> &'static str {
    if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "linux"
    }
}

pub struct Release {
    pub tag: String,
    pub name: String,
    pub url: String,
    pub sha256: Option<String>,
}

pub fn latest() -> Result<Option<Release>> {
    let client = http_client()?;
    let rel: serde_json::Value = client
        .get(api_url())
        .header("Accept", "application/vnd.github+json")
        .send()?
        .error_for_status()
        .context("nu pot citi ultimul release")?
        .json()?;
    let tag = rel["tag_name"].as_str().unwrap_or_default().to_string();
    let assets = rel["assets"].as_array().cloned().unwrap_or_default();
    let key = platform_keyword();
    let pick = assets.iter().find(|a| {
        let n = a["name"].as_str().unwrap_or("").to_lowercase();
        n.contains(key) && (n.ends_with(".zip") || n.ends_with(".exe") || !n.contains('.'))
    });
    Ok(pick.map(|a| Release {
        tag,
        name: a["name"].as_str().unwrap_or_default().to_string(),
        url: a["browser_download_url"]
            .as_str()
            .unwrap_or_default()
            .to_string(),
        sha256: asset_sha256(&client, &assets, a),
    }))
}

fn bin_names() -> [&'static str; 2] {
    if cfg!(windows) {
        ["valiza.exe", "valiza-tray.exe"]
    } else {
        ["valiza", "valiza-tray"]
    }
}

/// Swap `new` into `cur`, keeping the old file as `<cur>.old` (rolled back on failure).
fn swap(cur: &Path, new: &Path) -> Result<()> {
    let old = PathBuf::from(format!("{}.old", cur.display()));
    let _ = std::fs::remove_file(&old);
    std::fs::rename(cur, &old).with_context(|| format!("renaming {}", cur.display()))?;
    if let Err(e) = std::fs::rename(new, cur) {
        let _ = std::fs::rename(&old, cur);
        return Err(e.into());
    }
    Ok(())
}

pub fn run(check_only: bool, log: &dyn Fn(String)) -> Result<()> {
    let local = env!("CARGO_PKG_VERSION");
    let Some(r) = latest()? else {
        log("Nu există un release pentru acest sistem.".into());
        return Ok(());
    };
    if !is_newer(&r.tag, local) {
        log(format!("Ești la zi (v{local})."));
        return Ok(());
    }
    log(format!(
        "Versiune nouă: {} (acum v{local}) — {}",
        r.tag, r.name
    ));
    if check_only {
        return Ok(());
    }
    let expected = r
        .sha256
        .clone()
        .context("release fără sumă SHA-256 publicată — refuz să instalez ceva neverificabil")?;
    let client = http_client()?;
    let mut resp = client.get(&r.url).send()?.error_for_status()?;
    let mut bytes = Vec::new();
    resp.by_ref().take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
    anyhow::ensure!(bytes.len() as u64 <= MAX_BYTES, "fișier prea mare");
    let got = hex::encode(Sha256::digest(&bytes));
    anyhow::ensure!(
        got.eq_ignore_ascii_case(&expected),
        "SHA-256 nu corespunde (așteptat {expected}, primit {got}) — actualizare oprită"
    );
    log("✓ SHA-256 verificat".into());

    let cur = std::env::current_exe()?;
    let dir = cur.parent().context("director necunoscut")?.to_path_buf();
    let mut staged: Vec<(PathBuf, PathBuf)> = Vec::new(); // (target, new file)
    if bytes.starts_with(b"PK") {
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(&bytes))?;
        for i in 0..z.len() {
            let mut e = z.by_index(i)?;
            let Some(file) = e
                .enclosed_name()
                .and_then(|p| p.file_name().map(|f| f.to_string_lossy().to_string()))
            else {
                continue;
            };
            if bin_names().contains(&file.as_str()) && dir.join(&file).exists() {
                let tmp = dir.join(format!("{file}.new"));
                std::io::copy(&mut e, &mut std::fs::File::create(&tmp)?)?;
                staged.push((dir.join(&file), tmp));
            }
        }
    } else {
        let tmp = dir.join(format!(
            "{}.new",
            cur.file_name().unwrap_or_default().to_string_lossy()
        ));
        std::fs::write(&tmp, &bytes)?;
        staged.push((cur.clone(), tmp));
    }
    anyhow::ensure!(!staged.is_empty(), "arhiva nu conține executabilul curent");
    for (target, tmp) in &staged {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(tmp, std::fs::Permissions::from_mode(0o755))?;
        }
        swap(target, tmp)?;
        log(format!("↻ {}", target.display()));
    }
    log(format!("Actualizat la {}. Repornește VALIZA.", r.tag));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_compare() {
        assert!(is_newer("v0.6.0", "0.5.0"));
        assert!(is_newer("1.0", "0.9.9"));
        assert!(!is_newer("v0.5.0", "0.5.0"));
        assert!(!is_newer("0.5", "0.5.0"));
        assert!(is_newer("0.5.0.1", "0.5.0"));
    }
}
