<sub>**Română** · [English](README.md) · [Français](README.fr.md) · [Italiano](README.it.md) · [Español](README.es.md) · [Português](README.pt.md) · [Deutsch](README.de.md) · [Magyar](README.hu.md) · [Shqip](README.sq.md) · [Հայերեն](README.hy.md) · [Български](README.bg.md) · [Hrvatski](README.hr.md) · [Čeština](README.cs.md) · [Ελληνικά](README.el.md) · [ייִדיש](README.yi.md) · [Македонски](README.mk.md) · [Polski](README.pl.md) · [Romani](README.rom.md) · [Русский](README.ru.md) · [Русинськый](README.rue.md) · [Српски](README.sr.md) · [Slovenčina](README.sk.md) · [Qırımtatarca](README.crh.md) · [Türkçe](README.tr.md) · [Українська](README.uk.md) · [Esperanto](README.eo.md) · [Latina](README.la.md)</sub>

# VALIZA

Platformă de software portabil (în spiritul PortableApps.com, LiberKey și LupoPenSuite) care **indexează PortableFreeware.com** și **instalează automat** aplicațiile, una câte una sau pe **pachete de categorii** (Internet, Jocuri, Grafică, Utilitare …). Nume de lucru; clean-room, Apache-2.0, scrisă în Rust.

## Pornire rapidă

```
cargo build --release          # produce target/release/valiza(.exe)
valiza index                   # construiește catalogul local (~215 categorii, ~2.900 aplicații, ~20 min, reia de unde a rămas)
valiza bundles                 # pachetele generate din categoriile site-ului
valiza install --bundle internet --open-source --max-mb 150
valiza serve                   # interfață web locală (pachete, catalog, aplicații instalate)
```

Rădăcina este folderul executabilului (`--root` o schimbă), deci tot — `Data/`, `Apps/`, `Cache/` — poate sta pe un stick USB.

## Comenzi

| Comandă | Rol |
|---|---|
| `index [--only-sc N] [--changed-only] [--from-html DIR]` | crawl politicos al site-ului; `--changed-only` reia doar categoriile noi sau cu număr schimbat de aplicații (nu vede versiuni noi); sau parsare offline de pagini salvate |
| `outdated`, `doctor`, `clean [--html]` | aplicații cu versiune nouă; diagnostic (foldere lipsă, executabile, orfani, spațiu); curățare descărcări rămase |
| `bundle new/rm/show` | pachete proprii fără a edita JSON-ul de mână |
| `categories`, `bundles`, `list [text] [--top X] [--sub Y]` | explorare catalog |
| `install <aplicații…> [-b pachet] [--open-source] [--stealth] [--max-mb N] [--limit N] [--sub S] [--exclude A] [--dry-run]` | instalare |
| `update` | reinstalează aplicațiile cu versiune nouă în catalog |
| `run <app>`, `uninstall <app>`, `list --installed` | folosire |
| `import <app> <fișier>` | instalează dintr-un fișier descărcat manual (aplicațiile raportate „manual”) |
| `shortcuts` | generează `Menu/<Categorie>/<App>.bat` cu căi relative (meniu Start portabil) |
| `menu` | meniu interactiv în terminal, pe categorii |
| `backup [app]`, `restore <app> [--file Z]` | salvează / restaurează setările (fișierele create sau modificate de tine) în `Backups/` |
| `install/update --jobs N` | descărcări în paralel (implicit 3, maxim 8) |
| `export <out.zip> [apps…]`, `import-pack <fișier>` | mută lista de aplicații + setările tale pe alt stick: `import-pack` instalează ce lipsește din catalog și pune setările la loc |
| `verify [app]`, `--require-signed` (global) | starea semnăturii de cod a executabilului principal; cu flag-ul, aplicațiile nesemnate sunt refuzate |
| `tray` / `valiza-tray.exe` | pictogramă în tray cu meniul pe categorii (doar Windows, build cu `--features tray`); `valiza-tray.exe` pornește fără fereastră de consolă |
| `self-update [--check]` | actualizează VALIZA din ultimul release GitHub; refuză orice release fără sumă SHA-256 publicată sau cu sumă nepotrivită |
| `--extract-installers` (global) | permite extragerea din `.exe`/`.msi` cu `innoextract`, `7z` sau `msiexec /a`; instalatorul nu este rulat |
| `serve [--port 7733]` | UI web local |

Pachetele `recomandate-*` (din `src/curated.json`) sunt liste alese de mână, potrivite după nume cu catalogul; apar doar dacă măcar un nume există, iar `bundle show` arată numele negăsite. Pachete proprii: `Data/bundles.json`, de ex.

```json
[{ "id": "birou-minim", "name": "Birou minim", "top": ["Office"], "names": ["7-Zip"],
   "filter": { "open_source": true, "max_mb": 100 } }]
```

## Cum funcționează instalarea automată

PortableFreeware **nu găzduiește fișiere**: linkurile `download.php?dd64=ID` redirecționează către autor. Valiza urmărește redirecționarea, apoi:

* **zip / 7z** și **.exe cu arhivă zip/7z încorporată** → se extrag în `Apps/<nume-id>/` (cu protecție împotriva `..`, căi absolute și symlink-uri; dosarul unic de la rădăcină se aplatizează);
* **pagină GitHub** → ultimul release, alegând arhiva Windows portabilă potrivită arhitecturii;
* **orice altceva** (pagină web, instalator, MSI) → raportat ca **„manual”**, cu linkul final; nu se execută nimic fără tine.

Pentru release-urile GitHub, SHA-256 se verifică față de suma publicată de autor (câmpul `digest` sau un fișier de sume din release); la nepotrivire instalarea se oprește. Se înregistrează SHA-256 al fiecărei descărcări (avertisment dacă aceeași versiune are alt hash) și executabilul principal este ghicit (ignoră `unins*`, `setup*`, `update*` …).

## Semnături de cod

Se citește antetul PE și se raportează dacă există o semnătură Authenticode încorporată; pe Windows ea este și **validată** prin `Get-AuthenticodeSignature`. Multe unelte freeware mici nu sunt semnate, de aceea implicit este doar informativ. `--require-signed` refuză orice aplicație al cărei executabil principal nu are semnătură validă (pe alte sisteme: doar prezență).

## Progres

În terminal, `install`/`update` arată o linie de progres live pentru fiecare descărcare; UI-ul web afișează bare de progres.

## Setări și actualizări

La instalare se salvează un manifest (cale → SHA-256) al fișierelor din arhivă; tot ce e nou sau modificat după aceea sunt *setările tale*. `update` / reinstalarea le salvează automat și le pune la loc peste versiunea nouă. UI-ul web grupează aplicațiile instalate pe categorii (meniu de pornire) și are buton de backup.

## Corecții per aplicație

`Data/overrides.json` — cheia este id-ul de pe site sau numele cu litere mici:

```json
{ "2639": { "url": "https://exemplu.org/app-portable.zip", "exe": "App/app.exe" } }
```

`url` înlocuiește linkul de descărcare, `exe` fixează executabilul principal. Descărcările se reîncearcă de 3 ori și se reiau de unde au rămas (HTTP Range). La instalare, dependențele externe (Java, .NET, VC++ …) care nu sunt incluse în arhivă sunt semnalate cu avertisment.

## Respectul față de site

* `robots.txt` este respectat; o cerere o dată la 2 s (minim 0,5 s), cache pe disc, User-Agent explicit.
* robots.txt declară `Content-Signal: search=yes, ai-train=no, use=reference`: catalogul e un **index personal** cu linkuri către sursă — nu îl redistribui și nu îl folosi pentru antrenare AI. Nu se copiază capturi de ecran sau fișiere de pe site.

## Securitate UI

`serve` ascultă doar pe 127.0.0.1, cere un token aleator pe fiecare apel API (antet personalizat → alte site-uri nu pot comanda aplicația din browser), validează `Host` (anti DNS-rebinding), iar datele venite de pe web sunt afișate doar prin `textContent`.

## Release

`git tag v0.6.0 && git push --tags` pornește `.github/workflows/release.yml`: construiește Linux și Windows (cu tray), pune `valiza-*.zip` și `SHA256SUMS.txt` într-un release GitHub — exact ce așteaptă `self-update`.

## Limite cunoscute

* Parserul a fost scris după structura reală a site-ului (verificată în decembrie 2026), dar testele folosesc pagini sintetice; la prima rulare reală verifică `valiza index --only-sc 1` și numărul de aplicații (RSS Readers = 13).
* Nu rulează instalatoare `.exe`/MSI; nu verifică semnături (doar hash trust-on-first-use).
* Construcția pe Windows este acoperită de CI (`windows-latest`), nu a fost rulată local.

## Licență

Apache-2.0 — vezi `LICENSE`.

## Noutăți în 0.7.0

- `valiza info <app>` — toate detaliile din catalog; `valiza stats` — statistici; `valiza list --json` — ieșire pentru scripturi; `valiza completions <shell>` — completări bash/zsh/fish/powershell.
- `valiza pin <app>` / `unpin` — aplicația fixată este sărită de `update` și `sync` (și de lista UI „de actualizat").
- `valiza rollback <app>` — la fiecare actualizare, versiunea veche este păstrată (`Apps/.prev`); rollback o readuce, cu setările tale curente; a doua rulare merge înapoi la versiunea nouă. `valiza clean --prev` eliberează spațiul.
- `valiza sync` — setup declarativ din `Data/manifest.json` (`bundles`, `apps`, `exclude`): instalează ce lipsește, actualizează ce e vechi; `--dry-run` doar arată planul, `--prune --yes` șterge ce nu e în manifest, `--init` scrie manifestul din ce ai instalat acum.
- Interfața web: filtre open-source / fără urme, „Mai multe", detalii la click pe numele aplicației, buton Fixează.

## Noutăți în 0.8.0

- `valiza news` — ce s-a schimbat în catalog la ultima indexare completă (aplicații noi, versiuni noi, dispărute); apare și în interfața web, în fila catalog.
- `valiza check [app]` — verifică integritatea fișierelor program (exe, dll, scripturi) față de amprenta de la instalare; cod de ieșire 2 dacă ceva diferă. Documentele și setările sunt ignorate intenționat.
- `valiza where <app>` — folderul aplicației.
- `valiza bundle export <id> [fișier]` / `bundle import <fișier>` — împarte pachete între instalări.

## Noutăți în 0.9.0

- `valiza config` arată valorile implicite din `Data/config.json`; `valiza config set jobs 5` (la fel `require_signed`, `extract_installers`, `index_delay_ms`) le schimbă. Opțiunile din linia de comandă au întotdeauna prioritate.

## Noutăți în 1.0.0

- `valiza schedule [--at HH:MM] [--apply|--remove]` — actualizare zilnică programată: pe Windows creează/șterge sarcina `VALIZA-update` în Task Scheduler; pe Linux afișează linia de cron (nu modifică crontab-ul singur).
- Tray: `valiza config set auto_update_hours 6` pornește în fundal `update` la fiecare 6 ore (0 = oprit), plus „Actualizează acum” în meniu. Aplicațiile fixate sunt sărite.
- Interfața web: butoane Verifică (integritate) și Versiunea anterioară (rollback) în fila Instalate.
