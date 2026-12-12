# VALIZA

<sub>[Română](README.ro.md) · [English](README.md) · [Français](README.fr.md) · [Italiano](README.it.md) · [Español](README.es.md) · [Português](README.pt.md) · [Deutsch](README.de.md) · [Magyar](README.hu.md) · [Shqip](README.sq.md) · [Հայերեն](README.hy.md) · [Български](README.bg.md) · [Hrvatski](README.hr.md) · [Čeština](README.cs.md) · [Ελληνικά](README.el.md) · [ייִדיש](README.yi.md) · [Македонски](README.mk.md) · [Polski](README.pl.md) · [Romani](README.rom.md) · [Русский](README.ru.md) · [Русинськый](README.rue.md) · [Српски](README.sr.md) · **Slovenčina** · [Qırımtatarca](README.crh.md) · [Türkçe](README.tr.md) · [Українська](README.uk.md) · [Esperanto](README.eo.md) · [Latina](README.la.md)</sub>

> Vaša vlastná platforma prenosného softvéru: indexuje PortableFreeware.com a automaticky inštaluje aplikácie v balíkoch podľa kategórií (Nástroje, Hry, Internet, Grafika…).

- Slušný indexer: dodržiava robots.txt, ukladá stránky do vyrovnávacej pamäte a web nezaťažuje.
- Balíky podľa kategórií, odporúčané balíky aj vaše vlastné: celú sadu nainštalujete jedným príkazom.
- Bezpečná inštalácia: kontrola SHA-256 a podpisu, rozbalenie bez opustenia priečinka, žiadny inštalátor sa nespustí bez vášho súhlasu.
- Aktualizácie, pripnutie, návrat k predchádzajúcej verzii, záloha nastavení a kontrola integrity.
- Lokálne webové rozhranie, spúšťač v oznamovacej oblasti a príkazový riadok, vo Windowse aj Linuxe.
- Trade-free: bez telemetrie, bez účtov, licencia Apache-2.0.

## Rýchly štart

```sh
valiza index              # build the local catalog (polite, cached)
valiza bundles            # list category bundles
valiza install --bundle utilities
valiza menu               # or: valiza serve  (web UI)
```

- [Úplná dokumentácia (po rumunsky)](README.ro.md)
- [Stiahnuť](https://github.com/chiuta/valiza/releases)
- [chiuta.github.io/valiza](https://chiuta.github.io/valiza/)

## Licencia

Apache-2.0 — [LICENSE](LICENSE)

<sub>Nezávislý projekt, nie je spojený s PortableFreeware.com. Katalóg je váš osobný index: nešírte ho ďalej ani ho nepoužívajte na trénovanie AI.</sub>
