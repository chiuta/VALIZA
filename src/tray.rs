//! Windows tray launcher (build with `--features tray`): right-click the icon for the
//! category menu of installed apps; click an app to start it.

use crate::catalog::{Paths, now_unix};
use crate::config;
use crate::{install, menu};
use anyhow::Result;
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{Icon, TrayIconBuilder};

fn icon() -> Result<Icon> {
    let (w, h) = (32u32, 32u32);
    let mut px = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let edge = x < 2 || y < 2 || x >= w - 2 || y >= h - 2;
            let (r, g, b) = if edge {
                (255, 255, 255)
            } else {
                (42, 109, 244)
            };
            px.extend_from_slice(&[r, g, b, 255]);
        }
    }
    Icon::from_rgba(px, w, h).map_err(|e| anyhow::anyhow!("{e}"))
}

fn build(paths: &Paths) -> Result<Menu> {
    let m = Menu::new();
    let inst = install::load_installed(paths);
    let groups = menu::group(&inst);
    if groups.is_empty() {
        m.append(&MenuItem::with_id(
            "none",
            "(nicio aplicație instalată)",
            false,
            None,
        ))?;
    }
    for (cat, apps) in groups {
        let sub = Submenu::new(&cat, true);
        for a in apps {
            sub.append(&MenuItem::with_id(
                format!("run:{}", a.id),
                &a.name,
                true,
                None,
            ))?;
        }
        m.append(&sub)?;
    }
    m.append(&PredefinedMenuItem::separator())?;
    m.append(&MenuItem::with_id(
        "web",
        "Deschide interfața web",
        true,
        None,
    ))?;
    m.append(&MenuItem::with_id(
        "update",
        "Actualizează acum",
        true,
        None,
    ))?;
    m.append(&MenuItem::with_id("reload", "Reîncarcă meniul", true, None))?;
    m.append(&MenuItem::with_id("quit", "Ieșire", true, None))?;
    Ok(m)
}

fn stamp(paths: &Paths) -> std::path::PathBuf {
    paths.data().join("last_auto_update.txt")
}

/// Start `valiza update` without a console window; pinned apps are skipped by the CLI itself.
fn spawn_update(paths: &Paths) {
    use std::os::windows::process::CommandExt;
    if let Some(exe) = std::env::current_exe()
        .ok()
        .map(|p| p.with_file_name("valiza.exe"))
    {
        let _ = std::process::Command::new(exe)
            .arg("--root")
            .arg(&paths.root)
            .arg("update")
            .creation_flags(0x0800_0000)
            .spawn();
    }
    let _ = std::fs::write(stamp(paths), now_unix().to_string());
}

pub fn run(paths: Paths) -> Result<()> {
    let event_loop = EventLoopBuilder::new().build();
    let tray = TrayIconBuilder::new()
        .with_menu(Box::new(build(&paths)?))
        .with_tooltip("VALIZA")
        .with_icon(icon()?)
        .build()?;
    let rx = MenuEvent::receiver();
    event_loop.run(move |_e, _t, cf| {
        *cf = ControlFlow::WaitUntil(
            std::time::Instant::now() + std::time::Duration::from_millis(250),
        );
        // timed background update (settings are re-read so `valiza config set` takes effect live)
        let last = std::fs::read_to_string(stamp(&paths))
            .ok()
            .and_then(|t| t.trim().parse().ok())
            .unwrap_or(0);
        if config::auto_update_due_in(&config::load(&paths), last, now_unix()) == Some(0) {
            spawn_update(&paths);
        }
        while let Ok(ev) = rx.try_recv() {
            let id = ev.id.0.as_str();
            if let Some(n) = id.strip_prefix("run:").and_then(|x| x.parse().ok()) {
                let _ = install::run(&paths, n);
            } else if id == "web" {
                // the CLI sits next to this launcher; run it without a console window
                use std::os::windows::process::CommandExt;
                if let Some(exe) = std::env::current_exe()
                    .ok()
                    .map(|p| p.with_file_name("valiza.exe"))
                {
                    let _ = std::process::Command::new(exe)
                        .arg("--root")
                        .arg(&paths.root)
                        .arg("serve")
                        .creation_flags(0x0800_0000)
                        .spawn();
                }
            } else if id == "update" {
                spawn_update(&paths);
            } else if id == "reload" {
                if let Ok(m) = build(&paths) {
                    tray.set_menu(Some(Box::new(m)));
                }
            } else if id == "quit" {
                *cf = ControlFlow::Exit;
            }
        }
    })
}
