//! VALIZA — portable-software platform (library part; CLI in main.rs, tray launcher in bin/valiza-tray.rs).

pub mod backup;
pub mod bundle;
pub mod catalog;
pub mod changes;
pub mod config;
pub mod crawl;
pub mod install;
pub mod menu;
pub mod model;
pub mod pack;
pub mod parse;
pub mod rollback;
pub mod selfupdate;
pub mod sig;
pub mod sync;
#[cfg(all(windows, feature = "tray"))]
pub mod tray;
pub mod ui;

use catalog::Paths;
use model::App;
use std::time::Duration;

pub struct Summary {
    pub ok: usize,
    pub manual: usize,
    pub failed: usize,
}

/// Install a list of apps with `jobs` parallel workers; a failure never stops the rest of the bundle.
/// On a terminal, a live progress line is shown on stderr.
pub fn install_many(
    paths: &Paths,
    apps: &[&App],
    jobs: usize,
    log: &(dyn Fn(String) + Sync),
) -> Summary {
    use std::io::{IsTerminal, Write};
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
    let next = AtomicUsize::new(0);
    let (ok, manual, failed) = (
        AtomicUsize::new(0),
        AtomicUsize::new(0),
        AtomicUsize::new(0),
    );
    let workers = jobs.clamp(1, 8).min(apps.len().max(1));
    let done = AtomicBool::new(false);
    let tty = std::io::stderr().is_terminal();
    std::thread::scope(|sc| {
        let hs: Vec<_> = (0..workers)
            .map(|_| {
                sc.spawn(|| {
                    loop {
                        let i = next.fetch_add(1, SeqCst);
                        let Some(a) = apps.get(i) else { break };
                        log(format!("[{}/{}] {}", i + 1, apps.len(), a.name));
                        let mut l = |s: String| {
                            log(if workers > 1 {
                                format!("[{}] {s}", a.name)
                            } else {
                                s
                            })
                        };
                        match install::install_app(paths, a, &mut l) {
                            Ok(_) => ok.fetch_add(1, SeqCst),
                            Err(e) => match e.downcast_ref::<install::Manual>() {
                                Some(m) => {
                                    log(format!("☞ {} — manual: {} → {}", a.name, m.reason, m.url));
                                    manual.fetch_add(1, SeqCst)
                                }
                                None => {
                                    log(format!("✗ {} — {e:#}", a.name));
                                    failed.fetch_add(1, SeqCst)
                                }
                            },
                        };
                    }
                })
            })
            .collect();
        if tty {
            sc.spawn(|| {
                while !done.load(SeqCst) {
                    let parts: Vec<String> = install::progress_snapshot()
                        .iter()
                        .filter(|p| p.total > 0)
                        .map(|p| {
                            format!(
                                "{} {}% ({:.1}/{:.1} MB)",
                                p.name,
                                p.done * 100 / p.total,
                                p.done as f64 / 1048576.0,
                                p.total as f64 / 1048576.0
                            )
                        })
                        .collect();
                    if !parts.is_empty() {
                        eprint!("\r\x1b[2K{}", parts.join(" | "));
                        let _ = std::io::stderr().flush();
                    }
                    std::thread::sleep(Duration::from_millis(400));
                }
                eprint!("\r\x1b[2K");
            });
        }
        for h in hs {
            let _ = h.join();
        }
        done.store(true, SeqCst);
    });
    Summary {
        ok: ok.load(SeqCst),
        manual: manual.load(SeqCst),
        failed: failed.load(SeqCst),
    }
}
