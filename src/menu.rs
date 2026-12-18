//! Start-menu equivalents that stay portable:
//!  * `shortcuts` → Menu/<Category>/<App>.bat (relative paths, so the whole folder can move between drives)
//!  * `interactive` → a numbered terminal menu grouped by category

use crate::catalog::Paths;
use crate::install::{self, Installed};
use crate::model::ro_name;
use anyhow::Result;
use std::io::{BufRead, Write};

fn file_safe(s: &str) -> String {
    let t: String = s
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || " ._-".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    t.trim().trim_matches('.').to_string()
}

pub(crate) fn group(v: &[Installed]) -> Vec<(String, Vec<&Installed>)> {
    let mut g: Vec<(String, Vec<&Installed>)> = Vec::new();
    for i in v.iter().filter(|i| i.exe.is_some()) {
        let cat = i
            .cats
            .first()
            .map(|c| ro_name(c))
            .unwrap_or_else(|| "Altele".to_string());
        match g.iter_mut().find(|(c, _)| *c == cat) {
            Some((_, l)) => l.push(i),
            None => g.push((cat, vec![i])),
        }
    }
    g.sort_by_key(|a| a.0.to_lowercase());
    g
}

/// Write one .bat per installed app under Menu/<Category>/. Returns how many were written.
pub fn shortcuts(paths: &Paths) -> Result<usize> {
    let inst = install::load_installed(paths);
    let mut n = 0;
    for (cat, apps) in group(&inst) {
        let dir = paths.root.join("Menu").join(file_safe(&cat));
        std::fs::create_dir_all(&dir)?;
        for a in apps {
            let exe = a.exe.as_deref().unwrap_or_default().replace('/', "\\");
            let (sub, file) = match exe.rsplit_once('\\') {
                Some((d, f)) => (format!("\\{d}"), f.to_string()),
                None => (String::new(), exe.clone()),
            };
            let bat = format!(
                "@echo off\r\ncd /d \"%~dp0..\\..\\Apps\\{}{}\"\r\nstart \"\" \"{}\"\r\n",
                a.slug, sub, file
            );
            std::fs::write(dir.join(format!("{}.bat", file_safe(&a.name))), bat)?;
            n += 1;
        }
    }
    Ok(n)
}

fn ask(prompt: &str) -> Option<String> {
    print!("{prompt}");
    std::io::stdout().flush().ok();
    let mut l = String::new();
    std::io::stdin().lock().read_line(&mut l).ok()?;
    if l.is_empty() {
        None
    } else {
        Some(l.trim().to_string())
    }
}

pub fn interactive(paths: &Paths) -> Result<()> {
    loop {
        let inst = install::load_installed(paths);
        let groups = group(&inst);
        if groups.is_empty() {
            println!("Nicio aplicație instalată (încearcă `valiza install --bundle …`).");
            return Ok(());
        }
        println!("\n=== VALIZA ===");
        for (i, (c, l)) in groups.iter().enumerate() {
            println!("{:>3}. {c} ({})", i + 1, l.len());
        }
        let Some(a) = ask("Categorie (număr, q = ieșire): ") else {
            return Ok(());
        };
        if a.eq_ignore_ascii_case("q") {
            return Ok(());
        }
        let Some((cat, apps)) = a
            .parse::<usize>()
            .ok()
            .and_then(|n| groups.get(n.wrapping_sub(1)))
        else {
            continue;
        };
        println!("\n--- {cat} ---");
        for (i, x) in apps.iter().enumerate() {
            println!("{:>3}. {} {}", i + 1, x.name, x.version);
        }
        let Some(b) = ask("Aplicație (număr, Enter = înapoi): ") else {
            return Ok(());
        };
        if let Some(x) = b
            .parse::<usize>()
            .ok()
            .and_then(|n| apps.get(n.wrapping_sub(1)))
        {
            match install::run(paths, x.id) {
                Ok(()) => println!("Pornit: {}", x.name),
                Err(e) => println!("Eroare: {e:#}"),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_relative_bat() {
        let root = std::env::temp_dir().join(format!("valiza-menu-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let p = Paths::new(&root);
        p.ensure().unwrap();
        let rec = vec![Installed {
            id: 1,
            slug: "demo-1".into(),
            name: "Demo: App".into(),
            version: "1".into(),
            exe: Some("bin/demo.exe".into()),
            sha256: String::new(),
            source_url: String::new(),
            installed_unix: 0,
            cats: vec!["Internet".into()],
            signature: None,
            pinned: false,
        }];
        std::fs::write(p.installed_file(), serde_json::to_vec(&rec).unwrap()).unwrap();
        assert_eq!(shortcuts(&p).unwrap(), 1);
        let bat = std::fs::read_to_string(root.join("Menu/Internet/Demo_ App.bat")).unwrap();
        assert!(
            bat.contains("..\\..\\Apps\\demo-1\\bin") && bat.contains("start \"\" \"demo.exe\"")
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
