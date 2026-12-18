//! Data model of the catalog (what the indexer extracts from PortableFreeware.com).

use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Arch {
    X86,
    X64,
    #[default]
    Any,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Download {
    pub label: String,
    pub url: String,
    pub arch: Arch,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Category {
    pub sc: Option<u32>,
    pub top: String,
    pub sub: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct App {
    pub id: u32,
    pub name: String,
    pub version: String,
    pub page_url: String,
    pub description: String,
    pub categories: Vec<Category>,
    pub size: String,
    pub released: String,
    pub website: Option<String>,
    pub downloads: Vec<Download>,
    pub runs_on: String,
    pub writes_settings_to: String,
    pub dependencies: String,
    pub stealth: Option<bool>,
    pub unicode: Option<bool>,
    pub path_portability: String,
    pub license: String,
    pub how_to_extract: String,
    pub similar: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct CatInfo {
    pub sc: u32,
    pub top: String,
    pub sub: String,
    pub count: u32,
}

pub fn slugify(s: &str) -> String {
    let mut out = String::new();
    let mut dash = false;
    for c in s.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
            dash = false;
        } else if !dash && !out.is_empty() {
            out.push('-');
            dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    if out.is_empty() { "app".into() } else { out }
}

static SIZE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(\d+(?:[.,]\d+)?)\s*(KB|MB|GB)").unwrap());

impl App {
    /// Folder name under Apps/ — stable and unique thanks to the site id.
    pub fn slug(&self) -> String {
        format!("{}-{}", slugify(&self.name), self.id)
    }

    pub fn is_open_source(&self) -> bool {
        let l = self.license.to_lowercase();
        const KEYS: &[&str] = &[
            "gpl",
            "agpl",
            "lgpl",
            "mit",
            "bsd",
            "apache",
            "mpl",
            "mozilla",
            "open source",
            "opensource",
            "public domain",
            "zlib",
            "isc",
            "unlicense",
            "cc0",
            "artistic",
            "eclipse",
            "epl",
        ];
        KEYS.iter().any(|k| {
            // short keys match whole words, optionally followed by a version ("gplv3", "mpl2");
            // so "mit" does not match "limited"
            if k.len() <= 4 {
                l.split(|c: char| !c.is_ascii_alphanumeric()).any(|w| {
                    w.strip_prefix(k)
                        .is_some_and(|r| r.chars().all(|c| c.is_ascii_digit() || c == 'v'))
                })
            } else {
                l.contains(k)
            }
        })
    }

    /// Dependencies the app does NOT bring with it (Java, .NET, VC++ runtime …), if any.
    pub fn external_deps(&self) -> Option<String> {
        let d = self.dependencies.trim();
        let l = d.to_lowercase();
        let needs = [
            ".net",
            "java",
            "jre",
            "vc++",
            "visual c++",
            "vcredist",
            "runtime",
            "directx",
            "python",
            "wine",
        ]
        .iter()
        .any(|k| l.contains(k));
        let packed = [
            "included",
            "packed",
            "bundled",
            "portable",
            "embedded",
            "not required",
            "none",
        ]
        .iter()
        .any(|k| l.contains(k));
        (needs && !packed).then(|| d.to_string())
    }

    pub fn size_mb(&self) -> Option<f64> {
        let c = SIZE_RE.captures(&self.size)?;
        let n: f64 = c[1].replace(',', ".").parse().ok()?;
        Some(match c[2].to_uppercase().as_str() {
            "KB" => n / 1024.0,
            "GB" => n * 1024.0,
            _ => n,
        })
    }

    /// Best download for this machine: matching architecture first, then "any", then whatever exists.
    pub fn pick_download(&self) -> Option<&Download> {
        let want = if cfg!(target_pointer_width = "64") {
            Arch::X64
        } else {
            Arch::X86
        };
        self.downloads
            .iter()
            .find(|d| d.arch == want)
            .or_else(|| self.downloads.iter().find(|d| d.arch == Arch::Any))
            .or_else(|| self.downloads.first())
    }
}

/// Romanian display names for the top-level categories (falls back to the site's name).
pub fn ro_name(top: &str) -> String {
    let t = top.to_lowercase();
    let m = match t.as_str() {
        "audio" => "Audio",
        "graphics" | "graphic" => "Grafică",
        "internet" => "Internet",
        "games" | "game" => "Jocuri",
        "utilities" | "utility" => "Utilitare",
        "office" => "Birou",
        "security" => "Securitate",
        "system" => "Sistem",
        "video" => "Video",
        "development" | "programming" => "Dezvoltare",
        "education" => "Educație",
        "text" => "Text",
        "productivity" => "Productivitate",
        "files" | "file" => "Fișiere",
        "desktop" => "Desktop",
        "multimedia" => "Multimedia",
        _ => return top.to_string(),
    };
    m.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn external_deps_detection() {
        let mk = |d: &str| App {
            dependencies: d.into(),
            ..Default::default()
        };
        assert!(mk(".NET Framework 4.8").external_deps().is_some());
        assert!(mk("Java v13 (included)").external_deps().is_none());
        assert!(
            mk("All custom dependencies are packed in the archive.")
                .external_deps()
                .is_none()
        );
        assert!(mk("").external_deps().is_none());
        assert!(mk("Visual C++ 2015 runtime").external_deps().is_some());
    }
}
