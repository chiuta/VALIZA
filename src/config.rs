//! Optional user defaults in Data/config.json. Command-line flags always win.

use crate::catalog::{Paths, write_atomic};
use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Config {
    /// parallel downloads when --jobs is not given (1–8)
    pub jobs: usize,
    pub require_signed: bool,
    pub extract_installers: bool,
    /// pause between page fetches while indexing (min 500)
    pub index_delay_ms: u64,
    /// tray: run `update` in the background every N hours (0 = off)
    pub auto_update_hours: u64,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            jobs: 3,
            require_signed: false,
            extract_installers: false,
            index_delay_ms: 2000,
            auto_update_hours: 0,
        }
    }
}

fn file(p: &Paths) -> std::path::PathBuf {
    p.data().join("config.json")
}

pub fn load(p: &Paths) -> Config {
    std::fs::read_to_string(file(p))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save(p: &Paths, c: &Config) -> Result<()> {
    std::fs::create_dir_all(p.data())?;
    write_atomic(&file(p), &serde_json::to_vec_pretty(c)?)
}

/// Seconds until the next background update is due (None = disabled).
pub fn auto_update_due_in(c: &Config, last_unix: u64, now: u64) -> Option<u64> {
    if c.auto_update_hours == 0 {
        return None;
    }
    Some((last_unix + c.auto_update_hours * 3600).saturating_sub(now))
}

pub fn set(c: &mut Config, key: &str, val: &str) -> Result<()> {
    let b = |v: &str| match v.to_lowercase().as_str() {
        "1" | "true" | "da" | "yes" | "on" => Ok(true),
        "0" | "false" | "nu" | "no" | "off" => Ok(false),
        _ => bail!("valoare booleană așteptată (da/nu): {v}"),
    };
    match key {
        "jobs" => c.jobs = val.parse::<usize>()?.clamp(1, 8),
        "require_signed" => c.require_signed = b(val)?,
        "extract_installers" => c.extract_installers = b(val)?,
        "index_delay_ms" => c.index_delay_ms = val.parse::<u64>()?.max(500),
        "auto_update_hours" => c.auto_update_hours = val.parse::<u64>()?.min(24 * 30),
        _ => bail!(
            "cheie necunoscută: {key} (jobs, require_signed, extract_installers, index_delay_ms, auto_update_hours)"
        ),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_validates_and_clamps() {
        let mut c = Config::default();
        set(&mut c, "jobs", "99").unwrap();
        set(&mut c, "require_signed", "da").unwrap();
        set(&mut c, "index_delay_ms", "10").unwrap();
        assert_eq!((c.jobs, c.require_signed, c.index_delay_ms), (8, true, 500));
        assert!(set(&mut c, "jobs", "x").is_err());
        assert!(set(&mut c, "nope", "1").is_err());
        assert_eq!(auto_update_due_in(&c, 0, 10), None);
        set(&mut c, "auto_update_hours", "2").unwrap();
        assert_eq!(auto_update_due_in(&c, 1000, 1000 + 3600), Some(3600));
        assert_eq!(auto_update_due_in(&c, 0, 99999), Some(0));
        // partial files fall back to defaults
        let p: Config = serde_json::from_str(r#"{"jobs":5}"#).unwrap();
        assert_eq!((p.jobs, p.index_delay_ms), (5, 2000));
    }
}
