//! VALIZA — a portable-software platform in the spirit of PortableApps.com / LiberKey / LupoPenSuite,
//! that indexes PortableFreeware.com and installs apps automatically, individually or as category bundles.

use anyhow::Result;
use bundle::Filter;
use catalog::{Catalog, Paths};
use clap::{Args, CommandFactory, Parser, Subcommand};
use model::App;
use std::path::PathBuf;
use std::time::Duration;
use valiza::{
    backup, bundle, catalog, changes, config, crawl, install, install_many, menu, model, pack,
    rollback, selfupdate, sig, sync, ui,
};

#[derive(Parser)]
#[command(
    name = "valiza",
    version,
    about = "Platformă de software portabil: indexează PortableFreeware.com și instalează pe bundle-uri de categorii"
)]
struct Cli {
    /// Rădăcina platformei (implicit: folderul executabilului, deci totul rămâne portabil)
    #[arg(long, global = true)]
    root: Option<PathBuf>,
    /// permite extragerea din instalatoare .exe/.msi cu unelte externe de *extragere* (innoextract, 7z, msiexec /a); instalatorul nu este rulat
    #[arg(long, global = true)]
    extract_installers: bool,
    /// refuză aplicațiile al căror executabil principal nu are semnătură de cod validă
    #[arg(long, global = true)]
    require_signed: bool,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Args, Clone, Default)]
struct Filt {
    /// doar aplicații open-source
    #[arg(long)]
    open_source: bool,
    /// doar aplicații fără urme pe gazdă (Stealth: Yes)
    #[arg(long)]
    stealth: bool,
    /// ignoră aplicațiile mai mari de N MB
    #[arg(long)]
    max_mb: Option<f64>,
    /// cel mult N aplicații
    #[arg(long)]
    limit: Option<usize>,
    /// doar aceste subcategorii (repetabil)
    #[arg(long = "sub")]
    subs: Vec<String>,
    /// exclude aplicații după nume (repetabil)
    #[arg(long = "exclude")]
    exclude: Vec<String>,
}

impl From<Filt> for Filter {
    fn from(f: Filt) -> Filter {
        Filter {
            open_source: f.open_source,
            stealth: f.stealth,
            max_mb: f.max_mb,
            limit: f.limit,
            subs: f.subs,
            exclude: f.exclude,
        }
    }
}

#[derive(Subcommand)]
enum Cmd {
    /// Construiește catalogul local din PortableFreeware.com (politicos, reia de unde a rămas)
    Index {
        /// pauză între cereri, în milisecunde
        #[arg(long)]
        delay_ms: Option<u64>,
        /// reutilizează paginile din cache mai noi de N zile
        #[arg(long, default_value_t = 7)]
        max_age_days: u64,
        /// doar o categorie (id-ul `sc` de pe site)
        #[arg(long)]
        only_sc: Option<u32>,
        /// reindexează doar categoriile noi sau cu număr schimbat de aplicații (nu detectează versiuni noi)
        #[arg(long)]
        changed_only: bool,
        /// parsează pagini .html salvate într-un director (offline / depanare)
        #[arg(long)]
        from_html: Option<PathBuf>,
    },
    /// Arată categoriile din catalog
    Categories,
    /// Arată pachetele (bundle-urile) disponibile
    Bundles,
    /// Caută / listează aplicații
    List {
        /// text de căutat în nume și descriere
        query: Option<String>,
        #[arg(long)]
        top: Option<String>,
        #[arg(long)]
        sub: Option<String>,
        /// arată doar aplicațiile instalate
        #[arg(long)]
        installed: bool,
        /// ieșire JSON (pentru scripturi)
        #[arg(long)]
        json: bool,
    },
    /// Instalează aplicații după nume/id sau un pachet întreg de categorie
    Install {
        /// nume sau id
        apps: Vec<String>,
        /// pachet (ex.: internet, jocuri, grafică — vezi `bundles`)
        #[arg(short, long)]
        bundle: Option<String>,
        #[command(flatten)]
        filt: Filt,
        /// doar arată ce s-ar instala
        #[arg(long)]
        dry_run: bool,
        /// descărcări în paralel (1–8; 0 = valoarea din config)
        #[arg(long, default_value_t = 0)]
        jobs: usize,
    },
    /// Reinstalează aplicațiile a căror versiune din catalog s-a schimbat
    Update {
        #[arg(long, default_value_t = 0)]
        jobs: usize,
    },
    /// Instalează dintr-un fișier descărcat manual (pentru aplicațiile raportate „manual”)
    Import { app: String, file: PathBuf },
    /// Generează Menu/<Categorie>/<App>.bat (scurtături portabile, căi relative)
    Shortcuts,
    /// Meniu interactiv în terminal, pe categorii
    Menu,
    /// Salvează setările aplicației (fișierele create/modificate de utilizator); fără argument: toate
    Backup { app: Option<String> },
    /// Restaurează setările dintr-un backup (ultimul, sau --file)
    Restore {
        app: String,
        #[arg(long)]
        file: Option<PathBuf>,
    },
    /// Șterge o aplicație instalată
    Uninstall { app: String },
    /// Pornește o aplicație instalată
    Run { app: String },
    /// Arată toate detaliile unei aplicații din catalog (și starea instalării)
    Info { app: String },
    /// Arată sau schimbă valorile implicite din Data/config.json (`config set jobs 5`)
    Config {
        /// `set`: urmat de cheie și valoare
        #[arg(num_args = 0..=3)]
        args: Vec<String>,
    },
    /// Programează actualizarea zilnică (Windows: Task Scheduler cu --apply; altfel afișează linia de cron)
    Schedule {
        /// ora zilnică, HH:MM
        #[arg(long, default_value = "10:30")]
        at: String,
        /// creează efectiv sarcina (doar Windows)
        #[arg(long)]
        apply: bool,
        /// șterge sarcina (doar Windows)
        #[arg(long)]
        remove: bool,
    },
    /// Statistici despre catalog
    Stats,
    /// Ce s-a schimbat în catalog la ultima indexare (aplicații noi, versiuni noi, dispărute)
    News,
    /// Arată folderul unei aplicații instalate
    Where { app: String },
    /// Verifică integritatea fișierelor program (exe/dll/scripturi) față de momentul instalării
    Check {
        /// o aplicație anume; fără argument: toate
        app: Option<String>,
    },
    /// Generează completări pentru shell (bash, zsh, fish, powershell, elvish)
    Completions { shell: clap_complete::Shell },
    /// Fixează o aplicație instalată: `update`/`sync` o sar
    Pin { app: String },
    /// Anulează fixarea
    Unpin { app: String },
    /// Revine la versiunea anterioară (păstrată la ultima actualizare); a doua oară merge înapoi la cea nouă
    Rollback { app: String },
    /// Aduce setul instalat în acord cu un manifest (bundle-uri + aplicații dorite)
    Sync {
        /// manifest JSON (implicit Data/manifest.json)
        #[arg(long)]
        file: Option<PathBuf>,
        /// scrie manifestul din ce este instalat acum și iese
        #[arg(long)]
        init: bool,
        #[arg(long)]
        dry_run: bool,
        /// șterge aplicațiile instalate care nu sunt în manifest (cere și --yes)
        #[arg(long)]
        prune: bool,
        #[arg(long)]
        yes: bool,
        #[arg(long, default_value_t = 0)]
        jobs: usize,
    },
    /// Listează aplicațiile instalate care au o versiune nouă în catalog
    Outdated,
    /// Verifică starea instalării (foldere lipsă, executabile, orfani, spațiu ocupat)
    Doctor,
    /// Șterge fișierele temporare (descărcări rămase); cu --html și cache-ul paginilor
    Clean {
        #[arg(long)]
        html: bool,
        /// șterge și versiunile anterioare păstrate pentru rollback
        #[arg(long)]
        prev: bool,
    },
    /// Gestionează pachetele proprii (Data/bundles.json)
    Bundle {
        #[command(subcommand)]
        cmd: BundleCmd,
    },
    /// Exportă lista aplicațiilor instalate + setările tale într-un singur .zip (pentru alt stick)
    Export {
        out: PathBuf,
        /// doar aceste aplicații (implicit: toate)
        apps: Vec<String>,
    },
    /// Importă un pachet exportat: instalează aplicațiile lipsă din catalog, apoi pune setările la loc
    ImportPack {
        file: PathBuf,
        #[arg(long, default_value_t = 0)]
        jobs: usize,
    },
    /// Arată starea semnăturii de cod pentru aplicațiile instalate
    Verify { app: Option<String> },
    /// Actualizează VALIZA din ultimul release GitHub (doar cu SHA-256 verificat)
    SelfUpdate {
        /// doar verifică dacă există o versiune nouă
        #[arg(long)]
        check: bool,
    },
    /// Pictogramă în tray cu meniul pe categorii (Windows; necesită build cu `--features tray`)
    Tray,
    /// Pornește interfața web locală
    Serve {
        #[arg(long, default_value_t = 7733)]
        port: u16,
        #[arg(long)]
        no_open: bool,
    },
}

#[derive(Subcommand)]
enum BundleCmd {
    /// Creează sau înlocuiește un pachet propriu
    New {
        id: String,
        #[arg(long)]
        name: Option<String>,
        /// categorii de nivel superior incluse (repetabil)
        #[arg(long = "top")]
        tops: Vec<String>,
        /// aplicații adăugate după nume/id (repetabil)
        #[arg(long = "app")]
        apps: Vec<String>,
        #[command(flatten)]
        filt: Filt,
    },
    /// Șterge un pachet propriu
    Rm { id: String },
    /// Arată aplicațiile unui pachet
    Show { id: String },
    /// Scrie un pachet (propriu sau automat) într-un fișier JSON, ca să-l poți da altcuiva
    Export { id: String, file: Option<PathBuf> },
    /// Importă un pachet dintr-un fișier JSON
    Import { file: PathBuf },
}

fn dir_size(d: &std::path::Path) -> u64 {
    walkdir::WalkDir::new(d)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter_map(|e| e.metadata().ok())
        .filter(|m| m.is_file())
        .map(|m| m.len())
        .sum()
}

static JOBS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(3);

fn jobs_eff(j: usize) -> usize {
    if j > 0 {
        j
    } else {
        JOBS.load(std::sync::atomic::Ordering::Relaxed)
    }
}

fn default_root() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|p| p.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."))
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let paths = Paths::new(cli.root.unwrap_or_else(default_root));
    let cfg = config::load(&paths);
    JOBS.store(cfg.jobs.clamp(1, 8), std::sync::atomic::Ordering::Relaxed);
    install::allow_installer_tools(cli.extract_installers || cfg.extract_installers);
    install::require_signed(cli.require_signed || cfg.require_signed);
    let mut say = |s: String| println!("{s}");
    match cli.cmd {
        Cmd::Index {
            delay_ms,
            max_age_days,
            only_sc,
            changed_only,
            from_html,
        } => {
            let old = Catalog::load(&paths).ok().filter(|c| !c.apps.is_empty());
            let cat = match from_html {
                Some(d) => crawl::index_from_dir(&d)?,
                None => crawl::build_index(
                    &paths,
                    &crawl::Options {
                        delay: Duration::from_millis(
                            delay_ms.unwrap_or(cfg.index_delay_ms).max(500),
                        ),
                        max_age: Duration::from_secs(max_age_days * 86400),
                        only_sc,
                        changed_only,
                    },
                    &mut say,
                )?,
            };
            cat.save(&paths)?;
            if let Some(old) = old.filter(|_| only_sc.is_none()) {
                let c = changes::diff(&old, &cat);
                changes::save(&paths, &c)?;
                println!(
                    "Schimbări: {} noi, {} cu versiune nouă, {} dispărute (vezi `valiza news`)",
                    c.added.len(),
                    c.updated.len(),
                    c.removed.len()
                );
            }
            println!(
                "Catalog salvat: {} aplicații, {} categorii → {}",
                cat.apps.len(),
                cat.categories.len(),
                paths.catalog_file().display()
            );
        }
        Cmd::Config { args } => {
            let mut c = config::load(&paths);
            if args.first().map(|s| s.as_str()) == Some("set") {
                anyhow::ensure!(args.len() == 3, "folosire: config set <cheie> <valoare>");
                config::set(&mut c, &args[1], &args[2])?;
                config::save(&paths, &c)?;
            }
            println!("{}", serde_json::to_string_pretty(&c)?);
        }
        Cmd::Schedule { at, apply, remove } => {
            let (h, m) = at
                .split_once(':')
                .and_then(|(h, m)| Some((h.parse::<u32>().ok()?, m.parse::<u32>().ok()?)))
                .filter(|(h, m)| *h < 24 && *m < 60)
                .ok_or_else(|| anyhow::anyhow!("ora trebuie să fie HH:MM"))?;
            let exe = std::env::current_exe()?;
            let root = paths.root.display().to_string();
            if cfg!(windows) {
                if remove {
                    let st = std::process::Command::new("schtasks")
                        .args(["/Delete", "/TN", "VALIZA-update", "/F"])
                        .status()?;
                    anyhow::ensure!(st.success(), "schtasks a eșuat");
                    println!("Sarcina a fost ștearsă.");
                    return Ok(());
                }
                let cmdline = format!("\"{}\" --root \"{}\" update", exe.display(), root);
                let t = format!("{h:02}:{m:02}");
                if apply {
                    let st = std::process::Command::new("schtasks")
                        .args([
                            "/Create",
                            "/SC",
                            "DAILY",
                            "/TN",
                            "VALIZA-update",
                            "/ST",
                            &t,
                            "/TR",
                            &cmdline,
                            "/F",
                        ])
                        .status()?;
                    anyhow::ensure!(st.success(), "schtasks a eșuat");
                    println!("Sarcina VALIZA-update creată, zilnic la {t}.");
                } else {
                    println!(
                        "Comandă (adaugă --apply ca să o creez eu):\nschtasks /Create /SC DAILY /TN VALIZA-update /ST {t} /TR '{cmdline}' /F"
                    );
                }
            } else {
                println!(
                    "Linie pentru `crontab -e`:\n{m} {h} * * * '{}' --root '{root}' update",
                    exe.display()
                );
                if apply || remove {
                    println!(
                        "(Pe acest sistem nu modific crontab-ul singur; copiază linia de mai sus.)"
                    );
                }
            }
        }
        Cmd::News => match changes::load(&paths) {
            Some(c) if !c.is_empty() => {
                for a in &c.added {
                    println!("  + {} {}", a.name, a.version);
                }
                for u in &c.updated {
                    println!("  ↑ {} {} → {}", u.name, u.from, u.to);
                }
                for r in &c.removed {
                    println!("  - {}", r.name);
                }
            }
            _ => println!(
                "Nicio schimbare înregistrată (rulează `valiza index` din nou mai târziu)."
            ),
        },
        Cmd::Where { app } => {
            let id = installed_id(&paths, &app)?;
            let i = install::load_installed(&paths)
                .into_iter()
                .find(|i| i.id == id)
                .unwrap();
            println!("{}", paths.apps().join(&i.slug).display());
        }
        Cmd::Check { app } => {
            let all = install::load_installed(&paths);
            let sel: Vec<_> = match &app {
                Some(a) => {
                    let id = installed_id(&paths, a)?;
                    all.into_iter().filter(|i| i.id == id).collect()
                }
                None => all,
            };
            let mut bad = 0;
            for i in &sel {
                let r = changes::check(&paths, i);
                if !r.checked {
                    println!("?  {:<30} fără amprentă de instalare", i.name);
                } else if r.modified.is_empty() && r.missing.is_empty() {
                    println!("✓  {}", i.name);
                } else {
                    bad += 1;
                    println!("✗  {}", i.name);
                    for f in &r.modified {
                        println!("     modificat: {f}");
                    }
                    for f in &r.missing {
                        println!("     lipsește:  {f}");
                    }
                }
            }
            if bad > 0 {
                println!(
                    "{bad} aplicații cu probleme. Reinstalează-le sau vezi `valiza rollback`."
                );
                std::process::exit(2);
            }
        }
        Cmd::Categories => {
            let cat = Catalog::load(&paths)?;
            for t in cat.top_categories() {
                println!("{} ({})", model::ro_name(&t), t);
                for c in cat.categories.iter().filter(|c| c.top == t) {
                    println!("   {:>4}  {}", c.count, c.sub);
                }
            }
        }
        Cmd::Bundles => {
            let cat = Catalog::load(&paths)?;
            for b in bundle::all_bundles(&cat, &paths) {
                let n = bundle::resolve(&cat, &b, &Filter::default()).len();
                println!("{:<18} {:<18} {n} aplicații", b.id, b.name);
            }
        }
        Cmd::List {
            query,
            top,
            sub,
            installed,
            json,
        } => {
            if installed {
                for i in install::load_installed(&paths) {
                    println!(
                        "{:>5}  {:<32} {:<12} {}",
                        i.id,
                        i.name,
                        i.version,
                        i.exe.unwrap_or_default()
                    );
                }
            } else {
                let cat = Catalog::load(&paths)?;
                let hits = cat.search(
                    query.as_deref().unwrap_or(""),
                    top.as_deref(),
                    sub.as_deref(),
                );
                if json {
                    let v: Vec<_> = hits
                        .iter()
                        .map(|a| serde_json::json!({
                            "id": a.id, "name": a.name, "version": a.version, "license": a.license, "size": a.size,
                            "open_source": a.is_open_source(), "stealth": a.stealth,
                            "categories": a.categories.iter().map(|c| format!("{} > {}", c.top, c.sub)).collect::<Vec<_>>(),
                            "downloads": a.downloads.len(),
                        }))
                        .collect();
                    println!("{}", serde_json::to_string_pretty(&v)?);
                } else {
                    for a in hits {
                        println!(
                            "{:>5}  {:<32} {:<12} {}",
                            a.id, a.name, a.version, a.license
                        );
                    }
                }
            }
        }
        Cmd::Install {
            apps,
            bundle: b,
            filt,
            dry_run,
            jobs,
        } => {
            let cat = Catalog::load(&paths)?;
            let filter: Filter = filt.into();
            let mut list: Vec<&App> = Vec::new();
            for q in &apps {
                list.push(cat.find(q)?);
            }
            if let Some(id) = b {
                let bd = bundle::find_bundle(&cat, &paths, &id)?;
                for a in bundle::resolve(&cat, &bd, &filter) {
                    if !list.iter().any(|x| x.id == a.id) {
                        list.push(a);
                    }
                }
            }
            anyhow::ensure!(
                !list.is_empty(),
                "nimic de instalat — dă nume de aplicații sau --bundle"
            );
            let mb: f64 = list.iter().filter_map(|a| a.size_mb()).sum::<f64>() + 0.0;
            println!("{} aplicații (~{:.0} MB neprelucrat)", list.len(), mb);
            if dry_run {
                for a in &list {
                    println!("  {:>5}  {} {}", a.id, a.name, a.version);
                }
                return Ok(());
            }
            let s = install_many(&paths, &list, jobs_eff(jobs), &|l| println!("{l}"));
            println!(
                "Gata: {} instalate, {} manuale, {} eșuate",
                s.ok, s.manual, s.failed
            );
        }
        Cmd::Update { jobs } => {
            let cat = Catalog::load(&paths)?;
            let todo: Vec<&App> = install::load_installed(&paths)
                .iter()
                .filter(|i| !i.pinned)
                .filter_map(|i| cat.by_id(i.id).filter(|a| a.version != i.version))
                .collect();
            if todo.is_empty() {
                println!("Totul este la zi.");
            } else {
                let s = install_many(&paths, &todo, jobs_eff(jobs), &|l| println!("{l}"));
                println!(
                    "Gata: {} actualizate, {} manuale, {} eșuate",
                    s.ok, s.manual, s.failed
                );
            }
        }
        Cmd::Import { app, file } => {
            let cat = Catalog::load(&paths)?;
            install::install_from_file(&paths, cat.find(&app)?, &file, &mut say)?;
        }
        Cmd::Shortcuts => println!(
            "{} scurtături în {}",
            menu::shortcuts(&paths)?,
            paths.root.join("Menu").display()
        ),
        Cmd::Menu => menu::interactive(&paths)?,
        Cmd::Backup { app } => {
            let ids: Vec<u32> = match app {
                Some(a) => vec![installed_id(&paths, &a)?],
                None => install::load_installed(&paths)
                    .iter()
                    .map(|i| i.id)
                    .collect(),
            };
            for id in ids {
                match backup::backup(&paths, id)? {
                    Some(z) => println!("{}", z.display()),
                    None => println!("{id}: nimic de salvat"),
                }
            }
        }
        Cmd::Restore { app, file } => {
            let n = backup::restore(&paths, installed_id(&paths, &app)?, file)?;
            println!("{n} fișiere restaurate");
        }
        Cmd::Info { app } => {
            let cat = Catalog::load(&paths)?;
            let a = cat.find(&app)?;
            println!("{} {}  (id {})", a.name, a.version, a.id);
            let show = |k: &str, v: &str| {
                if !v.is_empty() {
                    println!("  {k:<14} {v}");
                }
            };
            let yn = |o: Option<bool>| match o {
                Some(true) => "da",
                Some(false) => "nu",
                None => "",
            };
            show("Descriere", &a.description);
            show(
                "Categorii",
                &a.categories
                    .iter()
                    .map(|c| format!("{} › {}", c.top, c.sub))
                    .collect::<Vec<_>>()
                    .join("; "),
            );
            show(
                "Licență",
                &format!(
                    "{}{}",
                    a.license,
                    if a.is_open_source() {
                        "  [open-source]"
                    } else {
                        ""
                    }
                ),
            );
            show("Dimensiune", &a.size);
            show("Lansat", &a.released);
            show("Rulează pe", &a.runs_on);
            show("Setări în", &a.writes_settings_to);
            show("Fără urme", yn(a.stealth));
            show("Dependențe", &a.dependencies);
            show("Extragere", &a.how_to_extract);
            show("Site autor", a.website.as_deref().unwrap_or(""));
            show("Pagina", &a.page_url);
            for d in &a.downloads {
                show("Descărcare", &format!("{} ({:?})", d.label, d.arch));
            }
            show("Similare", &a.similar.join(", "));
            if let Some(i) = install::load_installed(&paths)
                .iter()
                .find(|i| i.id == a.id)
            {
                if let Some(pv) = rollback::previous(&paths, &i.slug) {
                    show("Rollback", &format!("disponibil la {}", pv.version));
                }
                show(
                    "Instalat",
                    &format!(
                        "{}{} — {}",
                        i.version,
                        if i.pinned { " (fixat)" } else { "" },
                        i.exe.clone().unwrap_or_default()
                    ),
                );
                show("Semnătură", i.signature.as_deref().unwrap_or(""));
            }
        }
        Cmd::Stats => {
            let cat = Catalog::load(&paths)?;
            let n = cat.apps.len();
            println!("{n} aplicații în {} categorii", cat.categories.len());
            println!(
                "  cu link de descărcare: {}",
                cat.apps.iter().filter(|a| !a.downloads.is_empty()).count()
            );
            println!(
                "  open-source:           {}",
                cat.apps.iter().filter(|a| a.is_open_source()).count()
            );
            println!(
                "  fără urme (stealth):   {}",
                cat.apps.iter().filter(|a| a.stealth == Some(true)).count()
            );
            println!(
                "  cu dependențe externe: {}",
                cat.apps
                    .iter()
                    .filter(|a| a.external_deps().is_some())
                    .count()
            );
            let mut per: Vec<(String, usize)> = cat
                .top_categories()
                .into_iter()
                .map(|t| {
                    let c = cat
                        .apps
                        .iter()
                        .filter(|a| a.categories.iter().any(|x| x.top == t))
                        .count();
                    (t, c)
                })
                .collect();
            per.sort_by_key(|(_, c)| std::cmp::Reverse(*c));
            println!("Pe categorii:");
            for (t, c) in per {
                println!("  {c:>5}  {}", model::ro_name(&t));
            }
            let mut lic: std::collections::BTreeMap<String, usize> = Default::default();
            for a in &cat.apps {
                if !a.license.is_empty() {
                    *lic.entry(a.license.to_lowercase()).or_default() += 1;
                }
            }
            let mut lic: Vec<_> = lic.into_iter().collect();
            lic.sort_by_key(|(_, c)| std::cmp::Reverse(*c));
            println!("Licențe frecvente:");
            for (l, c) in lic.into_iter().take(10) {
                println!("  {c:>5}  {l}");
            }
        }
        Cmd::Completions { shell } => {
            clap_complete::generate(shell, &mut Cli::command(), "valiza", &mut std::io::stdout());
        }
        Cmd::Pin { app } => set_pin(&paths, &app, true)?,
        Cmd::Unpin { app } => set_pin(&paths, &app, false)?,
        Cmd::Rollback { app } => {
            let (from, to) = rollback::rollback(&paths, installed_id(&paths, &app)?)?;
            println!("{from} → {to}");
        }
        Cmd::Sync {
            file,
            init,
            dry_run,
            prune,
            yes,
            jobs,
        } => {
            let mf = file.unwrap_or_else(|| paths.data().join("manifest.json"));
            if init {
                let m = sync::from_installed(&install::load_installed(&paths));
                std::fs::create_dir_all(mf.parent().unwrap_or(std::path::Path::new(".")))?;
                std::fs::write(&mf, serde_json::to_vec_pretty(&m)?)?;
                println!("Manifest scris: {}", mf.display());
                return Ok(());
            }
            let m: sync::Manifest =
                serde_json::from_str(&std::fs::read_to_string(&mf).map_err(|e| {
                    anyhow::anyhow!("{}: {e} (creează-l cu `sync --init`)", mf.display())
                })?)?;
            let cat = Catalog::load(&paths)?;
            let inst = install::load_installed(&paths);
            let pl = sync::plan(&cat, &paths, &m, &inst);
            let name = |id: &u32| {
                cat.by_id(*id)
                    .map(|a| a.name.clone())
                    .or_else(|| inst.iter().find(|i| i.id == *id).map(|i| i.name.clone()))
                    .unwrap_or_else(|| id.to_string())
            };
            println!(
                "De instalat: {}  |  de actualizat: {}  |  în plus: {}",
                pl.install.len(),
                pl.update.len(),
                pl.prune.len()
            );
            for id in &pl.install {
                println!("  + {}", name(id));
            }
            for id in &pl.update {
                println!("  ↑ {}", name(id));
            }
            for id in &pl.prune {
                println!("  {} {}", if prune { "-" } else { "·" }, name(id));
            }
            for m in &pl.missing {
                println!("  ! negăsit în catalog: {m}");
            }
            if dry_run {
                return Ok(());
            }
            let todo: Vec<&App> = pl
                .install
                .iter()
                .chain(&pl.update)
                .filter_map(|i| cat.by_id(*i))
                .collect();
            if !todo.is_empty() {
                let s = install_many(&paths, &todo, jobs_eff(jobs), &|l| println!("{l}"));
                println!(
                    "Gata: {} ok, {} manuale, {} eșuate",
                    s.ok, s.manual, s.failed
                );
            }
            if prune && !pl.missing.is_empty() {
                println!("Nu am șters nimic: rezolvă întâi intrările negăsite în catalog.");
            } else if prune {
                if yes {
                    for id in &pl.prune {
                        // settings survive in Backups/; a failed backup stops the removal
                        backup::backup(&paths, *id)?;
                        install::uninstall(&paths, *id)?;
                    }
                    println!("{} aplicații șterse.", pl.prune.len());
                } else if !pl.prune.is_empty() {
                    println!("Nu am șters nimic: adaugă --yes ca să confirmi ștergerea.");
                }
            }
        }
        Cmd::Outdated => {
            let cat = Catalog::load(&paths)?;
            let mut n = 0;
            for i in install::load_installed(&paths) {
                if let Some(a) = cat.by_id(i.id).filter(|a| a.version != i.version) {
                    println!(
                        "{:<32} {} → {}{}",
                        i.name,
                        i.version,
                        a.version,
                        if i.pinned { "  (fixat)" } else { "" }
                    );
                    n += 1;
                }
            }
            if n == 0 {
                println!("Totul este la zi.");
            }
        }
        Cmd::Doctor => {
            match Catalog::load(&paths) {
                Ok(c) => println!(
                    "Catalog: {} aplicații, {} categorii",
                    c.apps.len(),
                    c.categories.len()
                ),
                Err(_) => println!("Catalog: lipsește (rulează `valiza index`)"),
            }
            let inst = install::load_installed(&paths);
            println!("Instalate: {}", inst.len());
            let mut problems = 0;
            for i in &inst {
                let dir = paths.apps().join(&i.slug);
                if !dir.is_dir() {
                    println!("✗ {} — folderul lipsește", i.name);
                    problems += 1;
                } else if i.exe.as_ref().is_none_or(|e| !dir.join(e).is_file()) {
                    println!(
                        "⚠ {} — executabil principal necunoscut (fixează-l în Data/overrides.json)",
                        i.name
                    );
                    problems += 1;
                }
            }
            if let Ok(rd) = std::fs::read_dir(paths.apps()) {
                for e in rd.filter_map(|e| e.ok()) {
                    let n = e.file_name().to_string_lossy().to_string();
                    if !n.starts_with('.') && !inst.iter().any(|i| i.slug == n) {
                        println!("? Apps/{n} nu este în installed.json (orfan)");
                        problems += 1;
                    }
                }
            }
            let mb = |p: PathBuf| dir_size(&p) as f64 / 1_048_576.0;
            println!(
                "Spațiu: Apps {:.0} MB, Cache {:.0} MB, Backups {:.0} MB",
                mb(paths.apps()),
                mb(paths.cache()),
                mb(paths.backups())
            );
            println!(
                "{}",
                if problems == 0 {
                    "Nicio problemă."
                } else {
                    "Probleme găsite — vezi mai sus."
                }
            );
        }
        Cmd::Clean { html, prev } => {
            let mut freed = dir_size(&paths.cache().join("downloads"));
            if prev {
                freed += rollback::drop_all(&paths);
            }
            let _ = std::fs::remove_dir_all(paths.cache().join("downloads"));
            if html {
                freed += dir_size(&paths.cache().join("html"));
                let _ = std::fs::remove_dir_all(paths.cache().join("html"));
            }
            paths.ensure()?;
            println!("Eliberat: {:.1} MB", freed as f64 / 1_048_576.0);
        }
        Cmd::Bundle { cmd } => {
            let mut v = bundle::custom_bundles(&paths);
            match cmd {
                BundleCmd::New {
                    id,
                    name,
                    tops,
                    apps,
                    filt,
                } => {
                    let sid = model::slugify(&id);
                    anyhow::ensure!(
                        !tops.is_empty() || !apps.is_empty(),
                        "dă cel puțin o --top sau o --app"
                    );
                    v.retain(|b| b.id != sid);
                    v.push(bundle::Bundle {
                        name: name.unwrap_or_else(|| id.clone()),
                        id: sid.clone(),
                        top: tops,
                        names: apps,
                        filter: filt.into(),
                    });
                    bundle::save_custom(&paths, &v)?;
                    println!(
                        "Pachet '{sid}' salvat în {}",
                        paths.bundles_file().display()
                    );
                }
                BundleCmd::Export { id, file } => {
                    let cat = Catalog::load(&paths)?;
                    let b = bundle::find_bundle(&cat, &paths, &id)?;
                    let json = serde_json::to_string_pretty(&b)?;
                    match file {
                        Some(f) => {
                            std::fs::write(&f, json)?;
                            println!("Scris: {}", f.display());
                        }
                        None => println!("{json}"),
                    }
                }
                BundleCmd::Import { file } => {
                    let mut b: bundle::Bundle =
                        serde_json::from_str(&std::fs::read_to_string(&file)?)?;
                    b.id = model::slugify(&b.id);
                    anyhow::ensure!(
                        !b.id.is_empty() && (!b.top.is_empty() || !b.names.is_empty()),
                        "fișier de pachet invalid"
                    );
                    v.retain(|x| x.id != b.id);
                    println!(
                        "Pachet '{}' importat ({} categorii, {} aplicații).",
                        b.id,
                        b.top.len(),
                        b.names.len()
                    );
                    v.push(b);
                    bundle::save_custom(&paths, &v)?;
                }
                BundleCmd::Rm { id } => {
                    let sid = model::slugify(&id);
                    anyhow::ensure!(
                        v.iter().any(|b| b.id == sid),
                        "'{id}' nu este un pachet propriu"
                    );
                    v.retain(|b| b.id != sid);
                    bundle::save_custom(&paths, &v)?;
                    println!("Șters.");
                }
                BundleCmd::Show { id } => {
                    let cat = Catalog::load(&paths)?;
                    let b = bundle::find_bundle(&cat, &paths, &id)?;
                    let list = bundle::resolve(&cat, &b, &Filter::default());
                    for a in &list {
                        println!("{:>5}  {:<32} {:<12} {}", a.id, a.name, a.version, a.size);
                    }
                    println!("{} aplicații", list.len());
                    let miss = bundle::unmatched(&cat, &b);
                    if !miss.is_empty() {
                        println!("negăsite în catalog ({}): {}", miss.len(), miss.join(", "));
                    }
                }
            }
        }
        Cmd::Export { out, apps } => {
            let ids = apps
                .iter()
                .map(|a| installed_id(&paths, a))
                .collect::<Result<Vec<_>>>()?;
            let (n, f) = pack::export(&paths, &ids, &out)?;
            println!("{n} aplicații și {f} fișiere de setări → {}", out.display());
        }
        Cmd::ImportPack { file, jobs } => {
            let meta = pack::read_meta(&file)?;
            let cat = Catalog::load(&paths)?;
            let have = install::load_installed(&paths);
            let mut todo: Vec<&App> = Vec::new();
            for a in &meta.apps {
                if have.iter().any(|i| i.id == a.id) {
                    continue;
                }
                match cat.by_id(a.id) {
                    Some(x) => todo.push(x),
                    None => println!("! {} (id {}) nu mai există în catalog", a.name, a.id),
                }
            }
            if !todo.is_empty() {
                let s = install_many(&paths, &todo, jobs_eff(jobs), &|l| println!("{l}"));
                println!(
                    "Instalare: {} ok, {} manuale, {} eșuate",
                    s.ok, s.manual, s.failed
                );
            }
            println!(
                "{} fișiere de setări restaurate",
                pack::restore_settings(&paths, &file)?
            );
        }
        Cmd::Verify { app } => {
            let inst = install::load_installed(&paths);
            let id = app.map(|a| installed_id(&paths, &a)).transpose()?;
            for i in inst.iter().filter(|i| id.is_none_or(|x| x == i.id)) {
                let live = i
                    .exe
                    .as_ref()
                    .map(|e| sig::SigInfo::of(&paths.apps().join(&i.slug).join(e)).label());
                println!(
                    "{:<32} {}",
                    i.name,
                    live.or(i.signature.clone()).unwrap_or_else(|| "—".into())
                );
            }
        }
        Cmd::SelfUpdate { check } => selfupdate::run(check, &|l| println!("{l}"))?,
        Cmd::Tray => {
            #[cfg(all(windows, feature = "tray"))]
            valiza::tray::run(paths)?;
            #[cfg(not(all(windows, feature = "tray")))]
            anyhow::bail!(
                "Tray-ul există doar pe Windows, în build-ul cu `cargo build --release --features tray`"
            );
        }
        Cmd::Uninstall { app } => {
            let id = installed_id(&paths, &app)?;
            let q = app.trim().to_lowercase();
            let i = install::load_installed(&paths)
                .into_iter()
                .find(|i| i.id == id)
                .ok_or_else(|| anyhow::anyhow!("'{app}' nu este instalată"))?;
            // deleting needs the exact name, slug or id
            anyhow::ensure!(
                i.id.to_string() == q || i.slug == q || i.name.to_lowercase() == q,
                "'{app}' nu e un nume exact; pentru ștergere scrie: {} (id {})",
                i.name,
                i.id
            );
            install::uninstall(&paths, id)?;
            println!("Șters: {}.", i.name);
        }
        Cmd::Run { app } => install::run(&paths, installed_id(&paths, &app)?)?,
        Cmd::Serve { port, no_open } => ui::serve(paths, port, !no_open)?,
    }
    Ok(())
}

fn set_pin(paths: &Paths, app: &str, pin: bool) -> Result<()> {
    let id = installed_id(paths, app)?;
    install::with_installed(paths, |v| {
        if let Some(i) = v.iter_mut().find(|i| i.id == id) {
            i.pinned = pin;
        }
    })?;
    println!("{}", if pin { "Fixat." } else { "Fixare anulată." });
    Ok(())
}

fn installed_id(paths: &Paths, q: &str) -> Result<u32> {
    let ql = q.trim().to_lowercase();
    anyhow::ensure!(!ql.is_empty(), "lipsește numele aplicației");
    let v = install::load_installed(paths);
    if let Some(i) = v
        .iter()
        .find(|i| i.id.to_string() == ql || i.slug == ql || i.name.to_lowercase() == ql)
    {
        return Ok(i.id);
    }
    let hits: Vec<_> = v
        .iter()
        .filter(|i| i.name.to_lowercase().contains(&ql))
        .collect();
    match hits.len() {
        0 => anyhow::bail!("'{q}' nu este instalată"),
        1 => Ok(hits[0].id),
        _ => anyhow::bail!(
            "'{q}' este ambiguu: {}",
            hits.iter()
                .map(|i| format!("{} ({})", i.name, i.id))
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}
