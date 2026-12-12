# VALIZA

<sub>[Română](README.ro.md) · [English](README.md) · [Français](README.fr.md) · [Italiano](README.it.md) · [Español](README.es.md) · [Português](README.pt.md) · [Deutsch](README.de.md) · [Magyar](README.hu.md) · [Shqip](README.sq.md) · [Հայերեն](README.hy.md) · [Български](README.bg.md) · [Hrvatski](README.hr.md) · [Čeština](README.cs.md) · [Ελληνικά](README.el.md) · [ייִדיש](README.yi.md) · [Македонски](README.mk.md) · [Polski](README.pl.md) · [Romani](README.rom.md) · [Русский](README.ru.md) · [Русинськый](README.rue.md) · [Српски](README.sr.md) · [Slovenčina](README.sk.md) · [Qırımtatarca](README.crh.md) · [Türkçe](README.tr.md) · **Українська** · [Esperanto](README.eo.md) · [Latina](README.la.md)</sub>

> Ваша власна платформа портативного ПЗ: індексує PortableFreeware.com і автоматично встановлює програми пакетами за категоріями (Утиліти, Ігри, Інтернет, Графіка…).

- Ввічливий індексатор: дотримується robots.txt, кешує сторінки й не навантажує сайт.
- Пакети за категоріями, рекомендовані пакети та ваші власні: цілий набір однією командою.
- Безпечне встановлення: перевірка SHA-256 і підпису, розпакування без виходу за межі теки, інсталятор не запускається без вашого дозволу.
- Оновлення, закріплення, повернення до попередньої версії, резервна копія налаштувань і перевірка цілісності.
- Локальний вебінтерфейс, значок у треї та командний рядок, для Windows і Linux.
- Trade-free: без телеметрії, без облікових записів, ліцензія Apache-2.0.

## Швидкий старт

```sh
valiza index              # build the local catalog (polite, cached)
valiza bundles            # list category bundles
valiza install --bundle utilities
valiza menu               # or: valiza serve  (web UI)
```

- [Повна документація (румунською)](README.ro.md)
- [Завантажити](https://github.com/chiuta/valiza/releases)
- [chiuta.github.io/valiza](https://chiuta.github.io/valiza/)

## Ліцензія

Apache-2.0 — [LICENSE](LICENSE)

<sub>Незалежний проєкт, не пов’язаний із PortableFreeware.com. Каталог — ваш особистий індекс: не поширюйте його й не використовуйте для навчання ШІ.</sub>
