# VALIZA

<sub>[Română](README.ro.md) · [English](README.md) · [Français](README.fr.md) · [Italiano](README.it.md) · [Español](README.es.md) · [Português](README.pt.md) · [Deutsch](README.de.md) · [Magyar](README.hu.md) · [Shqip](README.sq.md) · [Հայերեն](README.hy.md) · [Български](README.bg.md) · [Hrvatski](README.hr.md) · **Čeština** · [Ελληνικά](README.el.md) · [ייִדיש](README.yi.md) · [Македонски](README.mk.md) · [Polski](README.pl.md) · [Romani](README.rom.md) · [Русский](README.ru.md) · [Русинськый](README.rue.md) · [Српски](README.sr.md) · [Slovenčina](README.sk.md) · [Qırımtatarca](README.crh.md) · [Türkçe](README.tr.md) · [Українська](README.uk.md) · [Esperanto](README.eo.md) · [Latina](README.la.md)</sub>

> Vaše vlastní platforma přenosného softwaru: indexuje PortableFreeware.com a automaticky instaluje aplikace v balíčcích podle kategorií (Nástroje, Hry, Internet, Grafika…).

- Slušný indexer: dodržuje robots.txt, ukládá stránky do mezipaměti a web nezatěžuje.
- Balíčky podle kategorií, doporučené balíčky i vaše vlastní: celou sadu nainstalujete jedním příkazem.
- Bezpečná instalace: kontrola SHA-256 a podpisu, rozbalení bez opuštění složky, žádný instalátor se nespustí bez vašeho souhlasu.
- Aktualizace, připnutí, návrat k předchozí verzi, záloha nastavení a kontrola integrity.
- Místní webové rozhraní, spouštěč v oznamovací oblasti a příkazový řádek, ve Windows i Linuxu.
- Trade-free: bez telemetrie, bez účtů, licence Apache-2.0.

## Rychlý start

```sh
valiza index              # build the local catalog (polite, cached)
valiza bundles            # list category bundles
valiza install --bundle utilities
valiza menu               # or: valiza serve  (web UI)
```

- [Úplná dokumentace (rumunsky)](README.ro.md)
- [Stáhnout](https://github.com/chiuta/valiza/releases)
- [chiuta.github.io/valiza](https://chiuta.github.io/valiza/)

## Licence

Apache-2.0 — [LICENSE](LICENSE)

<sub>Nezávislý projekt, není spojen s PortableFreeware.com. Katalog je váš osobní index: nešiřte jej dál ani jej nepoužívejte k trénování AI.</sub>
