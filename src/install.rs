//! Automatic installation: resolve → download → verify → extract (safely) → register.
//!
//! PortableFreeware.com does not host binaries; `download.php?dd64=ID` redirects to the author's
//! file or page. Valiza follows that redirect and then:
//!   * archive (zip / 7z / self-extracting zip or 7z .exe)  → extracted into Apps/<slug>/
//!   * GitHub releases page                                  → latest release asset picked via the GitHub API
//!   * anything else (HTML landing page, installer needing   → reported as "manual" with the final URL;
//!     special switches, MSI …)                                nothing is executed without the user

use crate::catalog::{Paths, now_unix, write_atomic};
use crate::crawl::http_client;
use crate::model::{App, Arch};
use anyhow::{Context, Result};
use regex::Regex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::LazyLock;

const MAX_DOWNLOAD: u64 = 2 * 1024 * 1024 * 1024;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Installed {
    pub id: u32,
    pub slug: String,
    pub name: String,
    pub version: String,
    /// main executable relative to Apps/<slug>/
    pub exe: Option<String>,
    pub sha256: String,
    pub source_url: String,
    pub installed_unix: u64,
    /// top-level categories (used for the Menu/ shortcuts)
    #[serde(default)]
    pub cats: Vec<String>,
    /// code-signature summary of the main executable at install time
    #[serde(default)]
    pub signature: Option<String>,
    /// pinned apps are skipped by `update` / `sync`
    #[serde(default)]
    pub pinned: bool,
}

/// The automatic path is not possible for this app; the user finishes it by hand.
#[derive(Debug)]
pub struct Manual {
    pub reason: String,
    pub url: String,
}
impl std::fmt::Display for Manual {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} → {}", self.reason, self.url)
    }
}
impl std::error::Error for Manual {}

#[derive(Serialize, Clone, Debug)]
pub struct Progress {
    pub id: u32,
    pub name: String,
    pub done: u64,
    pub total: u64,
}

static PROG: std::sync::Mutex<Vec<Progress>> = std::sync::Mutex::new(Vec::new());

/// Live download progress (for the CLI ticker and the web UI).
pub fn progress_snapshot() -> Vec<Progress> {
    PROG.lock().map(|g| g.clone()).unwrap_or_default()
}

fn prog_set(id: u32, done: u64, total: u64) {
    if let Ok(mut g) = PROG.lock()
        && let Some(p) = g.iter_mut().find(|p| p.id == id)
    {
        p.done = done;
        p.total = total;
    }
}

struct ProgGuard(u32);
impl Drop for ProgGuard {
    fn drop(&mut self) {
        if let Ok(mut g) = PROG.lock() {
            g.retain(|p| p.id != self.0);
        }
    }
}

fn prog_begin(id: u32, name: &str) -> ProgGuard {
    if let Ok(mut g) = PROG.lock() {
        g.retain(|p| p.id != id);
        g.push(Progress {
            id,
            name: name.into(),
            done: 0,
            total: 0,
        });
    }
    ProgGuard(id)
}

static REQUIRE_SIGNED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Refuse apps whose main executable is not (validly) code-signed.
pub fn require_signed(on: bool) {
    REQUIRE_SIGNED.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub fn load_installed(p: &Paths) -> Vec<Installed> {
    std::fs::read_to_string(p.installed_file())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

/// Load installed.json, run `f` on it under the global lock, save it back.
pub fn with_installed<R>(p: &Paths, f: impl FnOnce(&mut Vec<Installed>) -> R) -> Result<R> {
    let _g = INSTALLED_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut v = load_installed(p);
    let r = f(&mut v);
    save_installed(p, &v)?;
    Ok(r)
}

fn save_installed(p: &Paths, v: &[Installed]) -> Result<()> {
    p.ensure()?;
    write_atomic(&p.installed_file(), &serde_json::to_vec_pretty(v)?)
}

#[derive(Debug, PartialEq, Eq)]
pub enum Kind {
    Zip,
    SevenZ,
    Exe,
    Msi,
    Html,
    Other,
}

pub fn sniff(path: &Path) -> Result<Kind> {
    let mut f = File::open(path)?;
    let mut b = [0u8; 512];
    let n = f.read(&mut b)?;
    let b = &b[..n];
    Ok(
        if b.starts_with(b"PK\x03\x04") || b.starts_with(b"PK\x05\x06") {
            Kind::Zip
        } else if b.starts_with(&[0x37, 0x7A, 0xBC, 0xAF, 0x27, 0x1C]) {
            Kind::SevenZ
        } else if b.starts_with(b"MZ") {
            Kind::Exe
        } else if b.starts_with(&[0xD0, 0xCF, 0x11, 0xE0]) {
            Kind::Msi
        } else if String::from_utf8_lossy(b)
            .trim_start()
            .to_lowercase()
            .starts_with("<!doctype html")
            || String::from_utf8_lossy(b).to_lowercase().contains("<html")
        {
            Kind::Html
        } else {
            Kind::Other
        },
    )
}

struct Fetched {
    path: PathBuf,
    final_url: String,
    sha256: String,
}

fn sanitize_name(s: &str) -> String {
    let n: String = s
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || "._-".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    let n = n.trim_matches('.').to_string();
    if n.is_empty() {
        "download.bin".into()
    } else {
        n
    }
}

static CD_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?i)filename\*?=(?:UTF-8'')?"?([^";]+)"?"#).unwrap());

/// Download to `<dir>/<id>-<name>`. An interrupted transfer leaves a `.part` file and the next
/// attempt resumes it with an HTTP Range request (falling back to a fresh download when the
/// server ignores ranges).
fn fetch_file(
    client: &reqwest::blocking::Client,
    url: &str,
    dir: &Path,
    id: u32,
) -> Result<Fetched> {
    let part = dir.join(format!(
        "{id}-{}.part",
        &hex::encode(Sha256::digest(url.as_bytes()))[..12]
    ));
    let have = std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
    let mut req = client.get(url);
    if have > 0 {
        req = req.header(reqwest::header::RANGE, format!("bytes={have}-"));
    }
    let resp = req.send()?;
    if resp.status().as_u16() == 416 && have > 0 {
        let _ = std::fs::remove_file(&part);
        return fetch_file(client, url, dir, id);
    }
    let mut resp = resp
        .error_for_status()
        .with_context(|| format!("GET {url}"))?;
    let resumed = have > 0 && resp.status().as_u16() == 206;
    let final_url = resp.url().to_string();
    let from_cd = resp
        .headers()
        .get(reqwest::header::CONTENT_DISPOSITION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| CD_RE.captures(v))
        .map(|c| c[1].to_string());
    let name = from_cd
        .or_else(|| {
            resp.url()
                .path_segments()
                .and_then(|mut s| s.next_back())
                .map(String::from)
        })
        .unwrap_or_default();
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut total = 0u64;
    let mut out = if resumed {
        let mut ex = File::open(&part)?;
        loop {
            let n = ex.read(&mut buf)?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
            total += n as u64;
        }
        std::fs::OpenOptions::new().append(true).open(&part)?
    } else {
        File::create(&part)?
    };
    let expected = resp.content_length().map(|l| total + l).unwrap_or(0);
    anyhow::ensure!(
        expected <= MAX_DOWNLOAD,
        "file too large ({expected} bytes)"
    );
    prog_set(id, total, expected);
    loop {
        let n = resp.read(&mut buf)?;
        if n == 0 {
            break;
        }
        total += n as u64;
        prog_set(id, total, expected);
        anyhow::ensure!(
            total <= MAX_DOWNLOAD,
            "download exceeded {MAX_DOWNLOAD} bytes"
        );
        hasher.update(&buf[..n]);
        out.write_all(&buf[..n])?;
    }
    drop(out);
    let path = dir.join(format!("{id}-{}", sanitize_name(&name)));
    let _ = std::fs::remove_file(&path);
    std::fs::rename(&part, &path)?;
    Ok(Fetched {
        path,
        final_url,
        sha256: hex::encode(hasher.finalize()),
    })
}

pub struct GhAsset {
    pub url: String,
    /// SHA-256 published by the author (GitHub `digest` field or a checksums file in the release)
    pub sha256: Option<String>,
}

/// Find `<64 hex>  filename` in a checksums file.
pub fn hash_from_sums(text: &str, filename: &str) -> Option<String> {
    text.lines().find_map(|l| {
        let mut it = l.split_whitespace();
        let h = it.next()?;
        let f = it.next()?.trim_start_matches('*');
        (h.len() == 64
            && h.chars().all(|c| c.is_ascii_hexdigit())
            && f.eq_ignore_ascii_case(filename))
        .then(|| h.to_lowercase())
    })
}

/// SHA-256 published for a release asset: GitHub's `digest` field, or a checksums file in the same release.
pub fn asset_sha256(
    client: &reqwest::blocking::Client,
    assets: &[serde_json::Value],
    a: &serde_json::Value,
) -> Option<String> {
    let fname = a["name"].as_str()?.to_string();
    if let Some(h) = a["digest"]
        .as_str()
        .and_then(|d| d.strip_prefix("sha256:"))
        .map(|h| h.to_lowercase())
        .filter(|h| h.len() == 64)
    {
        return Some(h);
    }
    for c in assets {
        let n = c["name"].as_str().unwrap_or("").to_lowercase();
        let small = c["size"].as_u64().is_some_and(|s| s < 1_000_000);
        if !(small
            && (n.contains("sha256") || n.contains("checksum"))
            && !n.ends_with(".sig")
            && !n.ends_with(".asc"))
        {
            continue;
        }
        let Some(cu) = c["browser_download_url"].as_str() else {
            continue;
        };
        let Ok(txt) = client.get(cu).send().and_then(|r| r.text()) else {
            continue;
        };
        let found = hash_from_sums(&txt, &fname).or_else(|| {
            // a single-file "<name>.sha256" holding just the hash
            let t = txt.split_whitespace().next()?;
            (n.contains(&fname.to_lowercase()) && t.len() == 64).then(|| t.to_lowercase())
        });
        if found.is_some() {
            return found;
        }
    }
    None
}

/// Ask the GitHub API for the latest release of github.com/<owner>/<repo>/… and pick a Windows archive.
fn github_asset(
    client: &reqwest::blocking::Client,
    page_url: &str,
    arch: Arch,
) -> Result<Option<GhAsset>> {
    let u = url::Url::parse(page_url)?;
    if u.host_str() != Some("github.com") {
        return Ok(None);
    }
    let seg: Vec<&str> = u.path_segments().map(|s| s.collect()).unwrap_or_default();
    if seg.len() < 2 {
        return Ok(None);
    }
    let api = format!(
        "https://api.github.com/repos/{}/{}/releases/latest",
        seg[0], seg[1]
    );
    let rel: serde_json::Value = client
        .get(api)
        .header("Accept", "application/vnd.github+json")
        .send()?
        .error_for_status()?
        .json()?;
    let assets = rel["assets"].as_array().cloned().unwrap_or_default();
    let mut best: Option<(i32, serde_json::Value)> = None;
    for a in &assets {
        let name = a["name"].as_str().unwrap_or("").to_lowercase();
        if a["browser_download_url"].as_str().is_none()
            || !(name.ends_with(".zip") || name.ends_with(".7z"))
        {
            continue;
        }
        let mut score = 0;
        if name.contains("portable") {
            score += 10;
        }
        if name.contains("win") {
            score += 4;
        }
        let is64 = name.contains("x64") || name.contains("64") || name.contains("amd64");
        let is32 = name.contains("x86") || name.contains("32") || name.contains("ia32");
        match (arch, is64, is32) {
            (Arch::X64, true, _) | (Arch::X86, _, true) => score += 5,
            (Arch::X64, _, true) | (Arch::X86, true, _) => score -= 8,
            _ => {}
        }
        for bad in ["linux", "mac", "darwin", "arm", "android", "source", "src"] {
            if name.contains(bad) {
                score -= 20;
            }
        }
        if best.as_ref().is_none_or(|(s, _)| score > *s) {
            best = Some((score, a.clone()));
        }
    }
    let Some((score, a)) = best else {
        return Ok(None);
    };
    if score <= -10 {
        return Ok(None);
    }
    let url = a["browser_download_url"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let sha256 = asset_sha256(client, &assets, &a);
    Ok(Some(GhAsset { url, sha256 }))
}

/// Reject absolute paths and `..` — returns a safe relative path.
pub(crate) fn safe_rel(name: &str) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    for c in Path::new(&name.replace('\\', "/")).components() {
        match c {
            Component::Normal(p) => out.push(p),
            Component::CurDir => {}
            _ => return None,
        }
    }
    if out.as_os_str().is_empty() {
        None
    } else {
        Some(out)
    }
}

fn extract_7z(archive: &Path, dest: &Path) -> Result<()> {
    let mut r = sevenz_rust2::ArchiveReader::open(archive, sevenz_rust2::Password::empty())
        .map_err(|e| anyhow::anyhow!("7z: {e}"))?;
    r.for_each_entries(|entry, rd| {
        let Some(rel) = safe_rel(entry.name()) else {
            return Ok(true);
        };
        let target = dest.join(rel);
        if entry.is_directory() {
            std::fs::create_dir_all(&target)?;
        } else {
            if let Some(p) = target.parent() {
                std::fs::create_dir_all(p)?;
            }
            let mut f = File::create(&target)?;
            std::io::copy(rd, &mut f)?;
        }
        Ok(true)
    })
    .map_err(|e| anyhow::anyhow!("7z: {e}"))?;
    Ok(())
}

pub(crate) fn extract_zip(archive: &Path, dest: &Path) -> Result<()> {
    let mut z = zip::ZipArchive::new(File::open(archive)?)?;
    for i in 0..z.len() {
        let mut e = z.by_index(i)?;
        let Some(rel) = e
            .enclosed_name()
            .and_then(|n| safe_rel(&n.to_string_lossy()))
        else {
            continue;
        };
        if e.is_symlink() {
            continue;
        }
        let target = dest.join(rel);
        if e.is_dir() {
            std::fs::create_dir_all(&target)?;
        } else {
            if let Some(p) = target.parent() {
                std::fs::create_dir_all(p)?;
            }
            let mut f = File::create(&target)?;
            std::io::copy(&mut e, &mut f)?;
        }
    }
    Ok(())
}

/// Extract a downloaded file into `dest`. Self-extracting .exe files are handled when they carry
/// a zip or 7z payload; any other .exe/.msi is left to the user.
pub fn extract(archive: &Path, dest: &Path, source_url: &str) -> Result<()> {
    std::fs::create_dir_all(dest)?;
    let manual = |reason: &str| Manual {
        reason: reason.into(),
        url: source_url.into(),
    };
    match sniff(archive)? {
        Kind::Zip => extract_zip(archive, dest),
        Kind::SevenZ => extract_7z(archive, dest),
        Kind::Exe => {
            if extract_zip(archive, dest).is_ok() && dir_has_files(dest) {
                return Ok(());
            }
            let _ = std::fs::remove_dir_all(dest);
            std::fs::create_dir_all(dest)?;
            let bytes = std::fs::read(archive)?;
            const SIG: [u8; 6] = [0x37, 0x7A, 0xBC, 0xAF, 0x27, 0x1C];
            if let Some(off) = bytes.windows(6).position(|w| w == SIG) {
                let tmp = archive.with_extension("payload.7z");
                std::fs::write(&tmp, &bytes[off..])?;
                let r = extract_7z(&tmp, dest);
                let _ = std::fs::remove_file(&tmp);
                if r.is_ok() && dir_has_files(dest) {
                    return Ok(());
                }
            }
            if extract_with_tools(archive, dest, &Kind::Exe) {
                return Ok(());
            }
            Err(manual("fișier .exe fără arhivă încorporată (instalator) — rulează-l manual sau folosește --extract-installers").into())
        }
        Kind::Msi => {
            if extract_with_tools(archive, dest, &Kind::Msi) {
                return Ok(());
            }
            Err(manual("pachet MSI — extragere manuală sau --extract-installers").into())
        }
        Kind::Html => Err(manual("linkul duce la o pagină web, nu la un fișier").into()),
        Kind::Other => {
            if extract_with_tools(archive, dest, &Kind::Other) {
                return Ok(());
            }
            Err(manual("format de arhivă necunoscut (.rar/.tar/…: încearcă --extract-installers cu 7z instalat)").into())
        }
    }
}

pub(crate) fn dir_has_files(d: &Path) -> bool {
    walkdir::WalkDir::new(d)
        .into_iter()
        .filter_map(|e| e.ok())
        .any(|e| e.file_type().is_file())
}

/// If the archive had a single top-level folder, move its contents up one level.
fn flatten(dir: &Path) -> Result<()> {
    let entries: Vec<_> = std::fs::read_dir(dir)?.filter_map(|e| e.ok()).collect();
    if entries.len() == 1 && entries[0].file_type()?.is_dir() {
        let inner = entries[0].path();
        let tmp = dir.join(".flatten-tmp");
        std::fs::rename(&inner, &tmp)?;
        for e in std::fs::read_dir(&tmp)? {
            let e = e?;
            std::fs::rename(e.path(), dir.join(e.file_name()))?;
        }
        std::fs::remove_dir(&tmp)?;
    }
    Ok(())
}

/// Remove symlinks (a hostile archive could point outside the app folder).
fn strip_symlinks(dir: &Path) {
    for e in walkdir::WalkDir::new(dir)
        .follow_links(false)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        if e.path_is_symlink() {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// Pick the most likely main executable of an extracted app.
pub fn find_main_exe(dir: &Path, app_name: &str) -> Option<String> {
    let norm = |s: &str| {
        s.chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .collect::<String>()
            .to_lowercase()
    };
    let want = norm(app_name);
    let mut best: Option<(i64, PathBuf)> = None;
    for e in walkdir::WalkDir::new(dir)
        .max_depth(3)
        .follow_links(false)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        let p = e.path();
        if !e.file_type().is_file() || p.extension().is_none_or(|x| !x.eq_ignore_ascii_case("exe"))
        {
            continue;
        }
        let stem = norm(&p.file_stem().unwrap_or_default().to_string_lossy());
        if [
            "unins",
            "uninstall",
            "setup",
            "update",
            "crash",
            "redist",
            "helper",
            "vcredist",
            "7z",
        ]
        .iter()
        .any(|b| stem.contains(b))
        {
            continue;
        }
        let mut score = -(e.depth() as i64) * 10;
        if !want.is_empty() && !stem.is_empty() {
            if stem == want {
                score += 100;
            } else if want.contains(&stem) || stem.contains(&want) {
                score += 50;
            }
        }
        score += (e.metadata().map(|m| m.len()).unwrap_or(0) / (256 * 1024)).min(40) as i64;
        if stem.ends_with("64") {
            score += 2;
        }
        if best.as_ref().is_none_or(|(s, _)| score > *s) {
            best = Some((score, p.to_path_buf()));
        }
    }
    best.and_then(|(_, p)| {
        p.strip_prefix(dir)
            .ok()
            .map(|r| r.to_string_lossy().replace('\\', "/"))
    })
}

/// Per-app manual fixes in Data/overrides.json: `{ "2639": { "url": "https://…/x.zip", "exe": "App/app.exe" } }`
/// (key = site id or lower-case name).
#[derive(Deserialize, Default, Clone)]
#[serde(default)]
pub struct Override {
    pub url: Option<String>,
    pub exe: Option<String>,
}

fn override_for(p: &Paths, app: &App) -> Option<Override> {
    let m: std::collections::HashMap<String, Override> =
        std::fs::read_to_string(p.data().join("overrides.json"))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())?;
    m.get(&app.id.to_string())
        .or_else(|| m.get(&app.name.to_lowercase()))
        .cloned()
}

static INSTALLED_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
static ALLOW_TOOLS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Opt in to extracting installers (.exe/.msi) with external *extractors* (innoextract, 7z, msiexec /a).
/// The installers themselves are never run.
pub fn allow_installer_tools(on: bool) {
    ALLOW_TOOLS.store(on, std::sync::atomic::Ordering::Relaxed);
}

fn run_tool(cmd: &str, args: &[std::ffi::OsString]) -> bool {
    std::process::Command::new(cmd)
        .args(args)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

fn extract_with_tools(archive: &Path, dest: &Path, kind: &Kind) -> bool {
    use std::ffi::OsString;
    if !ALLOW_TOOLS.load(std::sync::atomic::Ordering::Relaxed) {
        return false;
    }
    let fresh = || {
        let _ = std::fs::remove_dir_all(dest);
        let _ = std::fs::create_dir_all(dest);
    };
    let a: OsString = archive.into();
    let mut attempts: Vec<(&str, Vec<OsString>)> = vec![];
    if *kind == Kind::Exe {
        attempts.push((
            "innoextract",
            vec!["-s".into(), "-d".into(), dest.into(), a.clone()],
        ));
    }
    let mut o = OsString::from("-o");
    o.push(dest);
    for t in ["7z", "7zz", "7za"] {
        attempts.push((t, vec!["x".into(), "-y".into(), o.clone(), a.clone()]));
    }
    if cfg!(windows) && *kind == Kind::Msi {
        let mut t = OsString::from("TARGETDIR=");
        t.push(dest);
        attempts.push(("msiexec", vec!["/a".into(), a.clone(), "/qn".into(), t]));
    }
    for (cmd, args) in attempts {
        fresh();
        if run_tool(cmd, &args) && dir_has_files(dest) {
            return true;
        }
    }
    fresh();
    false
}

fn fetch_retry(
    client: &reqwest::blocking::Client,
    url: &str,
    dir: &Path,
    id: u32,
    log: &mut dyn FnMut(String),
) -> Result<Fetched> {
    let mut last = None;
    for n in 0..3u64 {
        match fetch_file(client, url, dir, id) {
            Ok(f) => return Ok(f),
            Err(e) => {
                log(format!("… încercarea {} a eșuat: {e:#}", n + 1));
                last = Some(e);
                std::thread::sleep(std::time::Duration::from_secs(3 * (n + 1)));
            }
        }
    }
    Err(last.unwrap())
}

/// Install one app. `log` receives progress lines.
pub fn install_app(paths: &Paths, app: &App, log: &mut dyn FnMut(String)) -> Result<Installed> {
    paths.ensure()?;
    let ov = override_for(paths, app);
    let (url, label) = match ov.as_ref().and_then(|o| o.url.clone()) {
        Some(u) => (u, "override".to_string()),
        None => {
            let dl = app
                .pick_download()
                .with_context(|| format!("{} nu are link de descărcare", app.name))?;
            (dl.url.clone(), dl.label.clone())
        }
    };
    let _pg = prog_begin(app.id, &app.name);
    let client = http_client()?;
    let arch = if cfg!(target_pointer_width = "64") {
        Arch::X64
    } else {
        Arch::X86
    };
    let dl_dir = paths.cache().join("downloads");

    if let Some(d) = app.external_deps() {
        log(format!("⚠ {} cere dependențe externe: {d}", app.name));
    }
    log(format!("↓ {} {} ({label})", app.name, app.version));
    let mut f = fetch_retry(&client, &url, &dl_dir, app.id, log)?;
    let mut source = f.final_url.clone();

    if sniff(&f.path)? == Kind::Html {
        // landing page: try the GitHub releases API for the page we ended up on, or the app's website
        let candidates = [f.final_url.clone(), app.website.clone().unwrap_or_default()];
        let mut resolved: Option<GhAsset> = None;
        for c in candidates.iter().filter(|c| !c.is_empty()) {
            if let Ok(Some(u)) = github_asset(&client, c, arch) {
                resolved = Some(u);
                break;
            }
        }
        let _ = std::fs::remove_file(&f.path);
        let Some(asset) = resolved else {
            return Err(Manual {
                reason: "pagina de descărcare nu oferă un fișier direct".into(),
                url: f.final_url,
            }
            .into());
        };
        log(format!("↳ GitHub release: {}", asset.url));
        f = fetch_retry(&client, &asset.url, &dl_dir, app.id, log)?;
        source = f.final_url.clone();
        match &asset.sha256 {
            Some(exp) if exp.eq_ignore_ascii_case(&f.sha256) => {
                log("✓ SHA-256 verificat față de release-ul GitHub".into())
            }
            Some(_) => {
                let _ = std::fs::remove_file(&f.path);
                anyhow::bail!(
                    "suma SHA-256 nu corespunde cu cea publicată de autor — instalare oprită"
                );
            }
            None => {
                log("ℹ release fără sumă de control publicată; nu pot verifica integritatea".into())
            }
        }
    }
    finish_install(
        paths,
        app,
        &f.path,
        source,
        f.sha256.clone(),
        ov.and_then(|o| o.exe),
        true,
        log,
    )
}

/// Install from a file the user downloaded by hand (for apps reported as "manual").
pub fn install_from_file(
    paths: &Paths,
    app: &App,
    file: &Path,
    log: &mut dyn FnMut(String),
) -> Result<Installed> {
    paths.ensure()?;
    let mut h = Sha256::new();
    let mut rd = File::open(file)?;
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = rd.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    let ov = override_for(paths, app).and_then(|o| o.exe);
    finish_install(
        paths,
        app,
        file,
        format!("file:{}", file.display()),
        hex::encode(h.finalize()),
        ov,
        false,
        log,
    )
}

#[allow(clippy::too_many_arguments)]
fn finish_install(
    paths: &Paths,
    app: &App,
    file: &Path,
    source: String,
    sha256: String,
    exe_override: Option<String>,
    delete_src: bool,
    log: &mut dyn FnMut(String),
) -> Result<Installed> {
    // refuse silent swaps: same version but different hash than before
    let prev_rec = load_installed(paths).into_iter().find(|i| i.id == app.id);
    let prev_pinned = prev_rec.as_ref().is_some_and(|p| p.pinned);
    if let Some(prev) = &prev_rec
        && prev.version == app.version
        && prev.sha256 != sha256
    {
        log(format!(
            "⚠ {}: aceeași versiune, dar hash diferit față de instalarea anterioară",
            app.name
        ));
    }
    let slug = app.slug();
    let final_dir = paths.apps().join(&slug);
    let tmp_dir = paths.apps().join(format!(".tmp-{slug}"));
    let _ = std::fs::remove_dir_all(&tmp_dir);
    log(format!("⇲ extrag în Apps/{slug}"));
    if let Err(e) = extract(file, &tmp_dir, &source) {
        let _ = std::fs::remove_dir_all(&tmp_dir);
        if delete_src {
            let _ = std::fs::remove_file(file);
        }
        return Err(e);
    }
    strip_symlinks(&tmp_dir);
    flatten(&tmp_dir)?;
    let exe = exe_override
        .and_then(|e| safe_rel(&e).map(|r| r.to_string_lossy().replace('\\', "/")))
        .filter(|e| tmp_dir.join(e).is_file())
        .or_else(|| find_main_exe(&tmp_dir, &app.name));
    let sig = exe
        .as_ref()
        .map(|e| crate::sig::SigInfo::of(&tmp_dir.join(e)));
    if let Some(si) = &sig {
        log(format!("🔏 {}", si.label()));
    }
    if REQUIRE_SIGNED.load(std::sync::atomic::Ordering::Relaxed)
        && !sig.as_ref().is_some_and(|s| s.trusted())
    {
        let _ = std::fs::remove_dir_all(&tmp_dir);
        if delete_src {
            let _ = std::fs::remove_file(file);
        }
        anyhow::bail!(
            "{}: executabil nesemnat sau semnătură invalidă (--require-signed)",
            app.name
        );
    }
    // keep the user's settings across reinstall/update; a failed backup stops here, old folder intact
    let had_manifest = prev_rec.is_some() && crate::backup::manifest_path(paths, &slug).is_file();
    let saved = if final_dir.exists() && prev_rec.is_some() {
        match crate::backup::backup(paths, app.id) {
            Ok(z) => {
                if let Some(z) = &z {
                    log(format!("⛁ setări salvate: {}", z.display()));
                }
                z
            }
            Err(e) => {
                let _ = std::fs::remove_dir_all(&tmp_dir);
                return Err(e.context("backup-ul setărilor a eșuat; instalarea veche e neatinsă"));
            }
        }
    } else {
        None
    };
    // keep the replaced version for `rollback` (only when it really is a different version)
    let kept = match &prev_rec {
        Some(pr) if pr.version != app.version && final_dir.exists() => {
            crate::rollback::save_prev(paths, pr, &final_dir).is_ok()
        }
        _ => false,
    };
    // never delete the old folder before the new one is in place: move it aside
    let old_dir = paths
        .apps()
        .join(".old")
        .join(format!("{slug}-{}", now_unix()));
    let moved = !kept && final_dir.exists();
    if moved {
        std::fs::create_dir_all(paths.apps().join(".old"))?;
        std::fs::rename(&final_dir, &old_dir).with_context(|| {
            format!("nu pot muta Apps/{slug}; închide aplicația și încearcă din nou")
        })?;
    }
    if let Err(e) = std::fs::rename(&tmp_dir, &final_dir) {
        if moved {
            let _ = std::fs::rename(&old_dir, &final_dir);
        }
        return Err(e.into());
    }
    if let Err(e) = crate::backup::write_manifest(paths, &slug, &final_dir) {
        log(format!("⚠ manifestul nu a putut fi scris: {e:#}"));
    }
    let mut restored = true;
    if let Some(z) = saved {
        match crate::backup::restore_file(&z, &final_dir) {
            Ok(n) => log(format!("⛁ {n} fișiere de setări restaurate")),
            Err(e) => {
                restored = false;
                log(format!("⚠ restaurarea setărilor a eșuat: {e:#}"));
            }
        }
    }
    if moved {
        // without a manifest we cannot tell which files are the user's: keep the old folder
        if had_manifest && restored {
            let _ = std::fs::remove_dir_all(&old_dir);
        } else {
            log(format!("⚠ folderul vechi e păstrat: {}", old_dir.display()));
        }
    }
    if delete_src {
        let _ = std::fs::remove_file(file);
    }
    let mut cats: Vec<String> = Vec::new();
    for c in &app.categories {
        if !cats.contains(&c.top) {
            cats.push(c.top.clone());
        }
    }
    let rec = Installed {
        id: app.id,
        slug,
        name: app.name.clone(),
        version: app.version.clone(),
        exe,
        sha256,
        source_url: source,
        installed_unix: now_unix(),
        cats,
        signature: sig.map(|s| s.label()),
        pinned: prev_pinned,
    };
    let _g = INSTALLED_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut all = load_installed(paths);
    all.retain(|i| i.id != app.id);
    all.push(rec.clone());
    all.sort_by_key(|i| i.name.to_lowercase());
    save_installed(paths, &all)?;
    log(format!(
        "✓ {} instalat{}",
        app.name,
        rec.exe
            .as_deref()
            .map(|e| format!(" ({e})"))
            .unwrap_or_default()
    ));
    Ok(rec)
}

pub fn uninstall(paths: &Paths, id: u32) -> Result<()> {
    let _g = INSTALLED_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut all = load_installed(paths);
    let Some(i) = all.iter().find(|i| i.id == id).cloned() else {
        anyhow::bail!("aplicația nu este instalată")
    };
    let dir = paths.apps().join(&i.slug);
    anyhow::ensure!(
        dir.starts_with(paths.apps()) && !i.slug.is_empty() && !i.slug.contains(['/', '\\']),
        "slug invalid"
    );
    let _ = std::fs::remove_dir_all(&dir);
    crate::rollback::drop_prev(paths, &i.slug);
    all.retain(|x| x.id != id);
    save_installed(paths, &all)
}

pub fn run(paths: &Paths, id: u32) -> Result<()> {
    let i = load_installed(paths)
        .into_iter()
        .find(|i| i.id == id)
        .context("aplicația nu este instalată")?;
    let exe = i.exe.context("nu am găsit un executabil principal")?;
    let dir = paths.apps().join(&i.slug);
    let full = dir.join(safe_rel(&exe).context("cale invalidă")?);
    let work = full.parent().unwrap_or(&dir).to_path_buf();
    std::process::Command::new(&full)
        .current_dir(work)
        .spawn()
        .with_context(|| format!("pornire {}", full.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmpdir(n: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("valiza-test-{n}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn checksum_file_parsing() {
        let t = format!(
            "{}  *app-win64.zip\n{}  other.zip\n",
            "a".repeat(64),
            "b".repeat(64)
        );
        assert_eq!(hash_from_sums(&t, "app-win64.zip"), Some("a".repeat(64)));
        assert_eq!(hash_from_sums(&t, "missing.zip"), None);
    }

    #[test]
    fn safe_paths() {
        assert!(safe_rel("a/b.txt").is_some());
        assert!(safe_rel("../x").is_none());
        assert!(safe_rel("/etc/passwd").is_none());
        assert!(safe_rel("a/../../x").is_none());
        assert_eq!(safe_rel("a\\b").unwrap(), PathBuf::from("a/b"));
    }

    #[test]
    fn zip_roundtrip_flatten_and_exe() {
        let d = tmpdir("zip");
        let zp = d.join("t.zip");
        {
            let mut w = zip::ZipWriter::new(File::create(&zp).unwrap());
            let o = zip::write::SimpleFileOptions::default();
            w.start_file("Top/MyApp.exe", o).unwrap();
            w.write_all(&[b'M', b'Z', 0, 0]).unwrap();
            w.start_file("Top/unins000.exe", o).unwrap();
            w.write_all(b"MZ").unwrap();
            w.start_file("Top/data/readme.txt", o).unwrap();
            w.write_all(b"hi").unwrap();
            w.finish().unwrap();
        }
        assert_eq!(sniff(&zp).unwrap(), Kind::Zip);
        let out = d.join("out");
        extract(&zp, &out, "http://x").unwrap();
        flatten(&out).unwrap();
        assert!(out.join("data/readme.txt").exists());
        assert_eq!(find_main_exe(&out, "My App").as_deref(), Some("MyApp.exe"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn html_is_manual() {
        let d = tmpdir("html");
        let p = d.join("page.html");
        std::fs::write(&p, "<!DOCTYPE html><html><body>download here</body></html>").unwrap();
        assert_eq!(sniff(&p).unwrap(), Kind::Html);
        let e = extract(&p, &d.join("o"), "http://x/page").unwrap_err();
        assert!(e.downcast_ref::<Manual>().is_some());
        let _ = std::fs::remove_dir_all(&d);
    }
}
