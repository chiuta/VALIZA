# VALIZA

<sub>[Română](README.ro.md) · **English** · [Français](README.fr.md) · [Italiano](README.it.md) · [Español](README.es.md) · [Português](README.pt.md) · [Deutsch](README.de.md) · [Magyar](README.hu.md) · [Shqip](README.sq.md) · [Հայերեն](README.hy.md) · [Български](README.bg.md) · [Hrvatski](README.hr.md) · [Čeština](README.cs.md) · [Ελληνικά](README.el.md) · [ייִדיש](README.yi.md) · [Македонски](README.mk.md) · [Polski](README.pl.md) · [Romani](README.rom.md) · [Русский](README.ru.md) · [Русинськый](README.rue.md) · [Српски](README.sr.md) · [Slovenčina](README.sk.md) · [Qırımtatarca](README.crh.md) · [Türkçe](README.tr.md) · [Українська](README.uk.md) · [Esperanto](README.eo.md) · [Latina](README.la.md)</sub>

> Your own portable-software platform: it indexes PortableFreeware.com and installs apps automatically into category bundles (Utilities, Games, Internet, Graphics…).

- Polite indexer: respects robots.txt, caches pages and never hammers the site.
- Bundles per category, curated bundles and your own: install a whole set with one command.
- Safe installs: SHA-256 and signature checks, path-safe extraction, no installer is run unless you allow it.
- Updates, pinning, one-step rollback, settings backup and integrity check.
- Local web interface, tray launcher and command line, on Windows and Linux.
- Trade-free: no telemetry, no accounts, Apache-2.0 licence.

## Quick start

```sh
valiza index              # build the local catalog (polite, cached)
valiza bundles            # list category bundles
valiza install --bundle utilities
valiza menu               # or: valiza serve  (web UI)
```

- [Full documentation (Romanian)](README.ro.md)
- [Download](https://github.com/chiuta/valiza/releases)
- [chiuta.github.io/valiza](https://chiuta.github.io/valiza/)

## Licence

Apache-2.0 — [LICENSE](LICENSE)

<sub>Independent project, not affiliated with PortableFreeware.com. The catalog is your personal index: do not redistribute it or use it for AI training.</sub>

## Calitate și securitate

- `cargo fmt --check`: **eșuat** (diferențe de formatare, neaplicate deliberat pentru a nu face modificări de cod).
- Verificări locale rulate la 2026-12-18 (cargo 1.97): `cargo clippy -D warnings` și `cargo test` nu au apucat să se încheie (limită de timp depășită pe o mașină supraîncărcată) — nerulate; `cargo audit` nu este instalat — nerulat.

- Raportarea vulnerabilităților: vezi [SECURITY.md](SECURITY.md) (alexio@trom.tf).
- Dependențele sunt urmărite de Dependabot (`.github/dependabot.yml`); actualizările de versiune majoră sunt excluse automat.
- Licență: Apache-2.0.
