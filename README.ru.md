# VALIZA

<sub>[Română](README.ro.md) · [English](README.md) · [Français](README.fr.md) · [Italiano](README.it.md) · [Español](README.es.md) · [Português](README.pt.md) · [Deutsch](README.de.md) · [Magyar](README.hu.md) · [Shqip](README.sq.md) · [Հայերեն](README.hy.md) · [Български](README.bg.md) · [Hrvatski](README.hr.md) · [Čeština](README.cs.md) · [Ελληνικά](README.el.md) · [ייִדיש](README.yi.md) · [Македонски](README.mk.md) · [Polski](README.pl.md) · [Romani](README.rom.md) · **Русский** · [Русинськый](README.rue.md) · [Српски](README.sr.md) · [Slovenčina](README.sk.md) · [Qırımtatarca](README.crh.md) · [Türkçe](README.tr.md) · [Українська](README.uk.md) · [Esperanto](README.eo.md) · [Latina](README.la.md)</sub>

> Ваша собственная платформа переносимого ПО: индексирует PortableFreeware.com и автоматически устанавливает приложения пакетами по категориям (Утилиты, Игры, Интернет, Графика…).

- Вежливый индексатор: соблюдает robots.txt, кэширует страницы и не нагружает сайт.
- Пакеты по категориям, рекомендуемые пакеты и ваши собственные: целый набор одной командой.
- Безопасная установка: проверка SHA-256 и подписи, распаковка без выхода за пределы папки, установщик не запускается без вашего разрешения.
- Обновления, закрепление, возврат к предыдущей версии, резервная копия настроек и проверка целостности.
- Локальный веб-интерфейс, значок в трее и командная строка, для Windows и Linux.
- Trade-free: без телеметрии, без учётных записей, лицензия Apache-2.0.

## Быстрый старт

```sh
valiza index              # build the local catalog (polite, cached)
valiza bundles            # list category bundles
valiza install --bundle utilities
valiza menu               # or: valiza serve  (web UI)
```

- [Полная документация (на румынском)](README.ro.md)
- [Скачать](https://github.com/chiuta/valiza/releases)
- [chiuta.github.io/valiza](https://chiuta.github.io/valiza/)

## Лицензия

Apache-2.0 — [LICENSE](LICENSE)

<sub>Независимый проект, не связан с PortableFreeware.com. Каталог — ваш личный индекс: не распространяйте его и не используйте для обучения ИИ.</sub>
