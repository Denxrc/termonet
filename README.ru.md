<div align="center">

```text
▀█▀ █▀▀▀ █▀▀█ █▀▄▀█ █▀▀█ █▄ █ █▀▀▀ ▀█▀
 █  █▀▀  █▄▄▀ █ █ █ █  █ █ ▀█ █▀▀   █ 
 █  █▄▄▄ █  █ █   █ █▄▄█ █  █ █▄▄▄  █ 
```

**Быстрый и динамический генератор системных тем и палитр Material You для Linux**

[![CI](https://img.shields.io/github/actions/workflow/status/Denxrc/termonet/ci.yml?branch=master&label=CI&logo=githubactions&logoColor=white)](https://github.com/Denxrc/termonet/actions/workflows/ci.yml)
[![Release](https://img.shields.io/badge/release-v2.3.0-blue?logo=github&logoColor=white)](https://github.com/Denxrc/termonet/releases)
[![Rust](https://img.shields.io/badge/rust-edition_2024-orange?logo=rust&logoColor=white)](Cargo.toml)
[![Platform](https://img.shields.io/badge/linux-wayland_%7C_x11-blueviolet?logo=linux&logoColor=white)]()
[![License](https://img.shields.io/badge/license-MIT-green)](LICENSE)
[![XERJ Corpus Hub автор](https://hub.xerj.org/contributors/Denxrc/badge.svg)](https://hub.xerj.org/contributors/Denxrc)

[English](README.md) · [Русский](README.ru.md) · [Архитектура](ARCHITECTURE.ru.md) · [Релизы](https://github.com/Denxrc/termonet/releases) · [Баг-репорт](.github/ISSUE_TEMPLATE/bug_report.md)

</div>

---

## ▸ Обзор

**Termonet** извлекает доминантные цвета из активных обоев рабочего стола (или заданного HEX-цвета), рассчитывает гармонизированные светлую и тёмную схемы **Material You (Material 3)** вместе с 16-цветной ANSI-палитрой терминала и аккуратно внедряет их в конфиги приложений без повреждения пользовательских настроек. Утилита работает без root-прав и интерпретаторов вроде Python или Node.js, объединяя интерактивный TUI на `ratatui` и автономный CLI со скоростью отклика < 5 мс.

> **Статус (`v2.3.0`)**: Интерактивный 4-вкладочный **TUI v2** (`Тема`, `Предпросмотр`, `Приложения`, `Применить`) с live-preview пикерами источника и варианта, выбором из топ-5 seed-кандидатов, аудитом контраста WCAG 2.1, компактной модалкой системных настроек и мастером первого запуска, внешний реестр шаблонов ([`Denxrc/termonet-apps`](https://github.com/Denxrc/termonet-apps) + свои `~/.config/termonet/repos/*.toml`), мультимониторное определение обоев (`awww`, `swww`, `hyprpaper`, `wpaperd`, `swaybg`, `mpvpaper`, GNOME, KDE Plasma, `feh`, `nitrogen`), встроенное pure-Rust декодирование первого кадра видео (`MP4`, `M4V`, `MOV`, `MKV`, `WebM` — `H.264`, `H.265/HEVC`, `VP9`, `AV1`), настройка вариантов и контрастности Material 3 (`--variant`, `--contrast`), встроенные и пользовательские двухрежимные пресеты (`--preset`, `--list-presets`, `~/.config/termonet/presets/*.toml`), шаблонизатор MiniJinja, headless CLI (`--apply`, `--toggle-theme`, `--theme`, `-c/--color`, `--save`, `--install`) и модульные compile-time feature-флаги Cargo (вплоть до минимального headless CLI) готовы к работе. Готовые статические сборки для Linux (`x86_64` и `aarch64`) публикуются в [GitHub Releases](https://github.com/Denxrc/termonet/releases).

---

## ▸ Установка

### Готовый статический бинарник

Скачайте готовый статический архив для Linux (`x86_64` или `aarch64`, без привязки к версии `glibc`, собран со всеми 8 флагами по умолчанию), проверьте `SHA256SUMS.txt` и установите бинарник в `~/.local/bin`:

```bash
VERSION="v2.3.0" ARCH="$(uname -m)"
curl -LO "https://github.com/Denxrc/termonet/releases/download/${VERSION}/termonet-${VERSION}-linux-${ARCH}.tar.gz"
curl -LO "https://github.com/Denxrc/termonet/releases/download/${VERSION}/SHA256SUMS.txt"
sha256sum --ignore-missing -c SHA256SUMS.txt
mkdir -p termonet-pkg && tar -xzf "termonet-${VERSION}-linux-${ARCH}.tar.gz" -C termonet-pkg
install -Dm755 termonet-pkg/termonet ~/.local/bin/termonet
```

### Сборка из исходников и feature-флаги

Требуется Linux (Wayland или X11) и Rust (`edition = "2024"`, `1.97+`). Стандартная релизная сборка включает все возможности:

```bash
git clone https://github.com/Denxrc/termonet.git && cd termonet
cargo build --release --locked
install -Dm755 target/release/termonet ~/.local/bin/termonet
```

Все опциональные подсистемы можно включать и отключать при компиляции через Cargo `[features]` (без нарушения совместимости `config.toml` Schema v6):

| Флаг | По умолчанию | Транзитивные / опциональные зависимости | Включаемая функциональность |
| :--- | :---: | :--- | :--- |
| `tui` | Да | `ratatui`, `crossterm` (+ структуры каталога `registry::types`) | Интерактивный 4-шаговый TUI, мастер настройки (`-i`/`--wizard`), управление в TUI |
| `registry` | Да | `ureq`, `sha2` | Внешний HTTPS-реестр шаблонов (`--list-rules`, `--install`, `--remove-rule`, `--update-rules`, `--reset-rules`, `--sync-repos`, `-y`/`--yes`) и автообновление раз в 7 дней |
| `images` | Да | `image`, `material-colors/quantize` | Декодирование растра (`PNG`, `JPG`, `GIF`, `WebP`), квантование Celebi, `-w/--wallpaper`, `[WALLPAPER_PATH]` и бэкенд `manual` |
| `video` | Да | `images`, `matroska-demuxer`, `rust_h264`, `rusty_h265`, `rusty_vp9`, `rav1d` | Pure-Rust декодирование первого кадра видео (`MP4`, `M4V`, `MOV`, `MKV`, `WebM` — `H.264`, `H.265/HEVC`, `VP9`, `AV1`) без внешних бинарников (`ffmpeg`/`mpv`) |
| `wallpaper` | Да | `images` | Фреймворк мониторинга активных обоев (`WallpaperProvider`, `MonitorWallpapers`, режим `auto`, `--debug-wallpaper`) |
| `wayland` | Да | `wallpaper` | Бэкенды обоев Wayland (`awww`, `swww`, `hyprpaper`, `wpaperd`, `swaybg`, `mpvpaper`) |
| `x11` | Да | `wallpaper` | Бэкенды обоев X11 (`feh`, `nitrogen`) |
| `de` | Да | `wallpaper` | Опрос обоев и тёмной темы DE (GNOME `gsettings`/портал, KDE Plasma `appletsrc`) |

Практические рецепты сборки с `--no-default-features`:

```bash
# Минимальный headless CLI (-c/--color, --variant, --contrast, --preset, --list-presets, --save, --apply, --toggle-theme, --theme, MiniJinja; без TUI/HTTP/декодирования картинок)
cargo build --release --locked --no-default-features

# Headless CLI + ручная генерация из картинок (-w <PATH>, без TUI, реестра и опроса демонов)
cargo build --release --locked --no-default-features --features images

# Рабочая станция только с Wayland (TUI + реестр + демоны Wayland, без X11 и GNOME/KDE)
cargo build --release --locked --no-default-features --features "tui,registry,wayland"

# Локальная сборка TUI + Wayland (без сетевого HTTP-клиента реестра)
cargo build --release --locked --no-default-features --features "tui,wayland"
```

### Первый запуск

```bash
termonet --version       # termonet 2.3.0 (+tui +registry +images +video +wallpaper +wayland +x11 +de)
termonet                 # Запуск интерактивного TUI (при первом запуске откроется мастер настройки)
termonet --apply         # Автономно применить тему из активных обоев и выйти
termonet --toggle-theme  # Мгновенно переключить тёмную/светлую тему (< 5 мс из кэша)
```

<details>
<summary>Проверки качества для контрибьюторов</summary>

```bash
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo clippy --all-targets --no-default-features -- -D warnings
cargo clippy --all-targets --no-default-features --features tui -- -D warnings
cargo test --locked
cargo test --locked --no-default-features
cargo test --locked --no-default-features --features "tui,images"
cargo test --locked --no-default-features --features video
cargo test --locked --no-default-features --features wayland
cargo test --locked --no-default-features --features "wayland,video"
```

</details>

---

## ▸ Принципы и возможности

| Принцип | Реализация в `v2.3.0` |
| :--- | :--- |
| **Ядро Material You** | `material-colors` с 9 вариантами Material 3 (`content`..`fruit-salad`), непрерывным контрастом (`-1.0..=1.0`), 19 семантическими ролями MD3 и светлой/тёмной ANSI 16 палитрами с учётом контраста и монохрома через HCT. |
| **Двухрежимные пресеты** | 13 встроенных двухрежимных пресетов (`catppuccin`, `dracula`, `everforest`, `gruvbox`, `kanagawa`, `midnight-spark`, `nord`, `one-dark`, `rose-pine`, `solarized`, `spruce-gold`, `tokyo-night`, `winter-frost`) и свои TOML-пресеты с частичным переопределением в `~/.config/termonet/presets/*.toml`. |
| **Быстрая обработка** | Сжатие в памяти до 128×128 (`image`), извлечение первого кадра GIF/WebP, квантование Celebi и zero-alloc сериализация HEX/RGB. |
| **Внешний реестр шаблонов** | Чистый бинарник без вшитых конфигов; официальный [`termonet-apps`](https://github.com/Denxrc/termonet-apps) + свои `repos/*.toml` поверх `ureq`/`rustls`, проверка SHA-256 и еженедельное автообновление. |
| **Адаптивный TUI v2 и атмосфера** | 4-вкладочный интерфейс на `ratatui` (`Тема`, `Предпросмотр`, `Приложения`, `Применить`) со скруглёнными карточками `BorderType::Rounded`, расширяемой праздничной атмосферой шапки (`15 дек – 15 янв` новогодний снег и гирлянда с нулевой нагрузкой CPU вне сезона, переопределение через `TERMONET_HOLIDAY`), live-preview пикерами `Source`/`Variant` (откат по `Esc`, сезонная секция пресетов), перебором топ-5 seed-кандидатов обоев, мокапом терминала/кода/UI + аудитом контраста WCAG 2.1 (`[AAA]`/`[AA]`/`[AA-L]`/`[LOW]`), карточкой деталей приложений (`x` для хука), компактными настройками `s`/`F2` и мастером первого запуска, справкой `?` и локализацией `RU`/`EN`. |
| **Поиск обоев везде** | Параллельный опрос (`std::thread::scope`) для Wayland (`awww`, `swww`, `hyprpaper` сокет/конфиг, `wpaperd`, `swaybg` `/proc`, `mpvpaper` `/proc` + IPC/`fd`), GNOME, KDE Plasma, X11 (`feh`, `nitrogen`) и универсальное разрешение относительных/`~` путей. |
| **Безопасные шаблоны** | Встроенный MiniJinja с многофайловыми правилами `[[files]]`, изолированными маркерами (`>>> termonet colors >>>`), структурными патчами `ini`/`json` (JSONC с сохранением комментариев через `serde_json`)/`marker_block` в `[[patches]]`, заменой импортов Pywal и вечным бэкапом `.original`. |
| **Симлинки и кэш состояния** | `safe_write()` сохраняет симлинки и права доступа, пропускает лишние перезаписи, а `state.toml` исключает холостые срабатывания (`< 5 мс` на `--toggle-theme`). |
| **Модульные feature-флаги** | 8 compile-time флагов Cargo (`tui`, `registry`, `images`, `video`, `wallpaper`, `wayland`, `x11`, `de`), отображаемых в `--version` (`+`/`-`) при сохранении инварианта схемы `config.toml` v6 во всех сборках (движок палитр, реестр праздников и пресеты работают даже при `--no-default-features`). |

---

## ▸ Архитектура

```text
Демон обоев / -w ПУТЬ / -c #HEX / --preset ИМЯ
        │
        ▼
┌─────────────────────────────────────────────┐
│  Ядро Termonet (src/core · src/wallpaper)   │  Чистый Rust · Без root · ~10 МБ
│  · Параллельные провайдеры и санитайзер     │
│  · 128x128 -> Celebi -> MD3 Variant/Contrast│
│  · Встроенные и локальные 2-режимные пресеты│
│  · Защита от холостых запусков (state.toml) │
└─────────────────────────────────────────────┘
        │
        ├──► Интерактивный TUI v2 (src/tui: Тема -> Предпросмотр -> Приложения -> Применить)
        └──► Автономный CLI (src/cli: --apply / --toggle-theme / --theme / --save)
                │
                ▼
     MiniJinja -> safe_write() + маркеры / структурные патчи -> Отвязанные хуки перезапуска
```

> [!TIP]
> Подробный разбор всех подсистем, границы feature-флагов Cargo, Mermaid-диаграммы пайплайнов, таймауты IPC, 8 инвариантов безопасности и руководства по расширению: **[ARCHITECTURE.ru.md](ARCHITECTURE.ru.md)** ([English](ARCHITECTURE.md)).

<details>
<summary>Структура репозитория и модулей (8 модульных подсистем)</summary>

```text
termonet/
├── Cargo.toml                  # Манифест (Edition 2024, MSRV 1.97, 8 feature-флагов Cargo, Thin LTO, strip = true, panic = "abort")
└── src/
    ├── main.rs                 # Точка входа, маршрутизация CLI/реестра/TUI и недельная проверка обновлений
    ├── lib.rs & error.rs       # Корень крейта, feature-gated экспорты модулей и TermonetError (thiserror)
    ├── cli/                    # Строгий парсер CLI, справка/--version, headless-режим и команды реестра
    ├── config/                 # Пути XDG (presets/, repos/), config.toml (Schema v6), детектор темы, state.toml
    ├── core/                   # Обработка фото/видео ("images", "video"), реестр праздников, RgbColor, MD3 + ANSI 16, 13 пресетов
    ├── registry/               # Клиент реестра (флаг "registry"; типы каталога доступны также для "tui")
    ├── wallpaper/              # Трейт WallpaperProvider, бэкенды Wayland/DE/X11 (флаги "wallpaper", "wayland", "x11", "de")
    ├── template/               # Движок MiniJinja (SemiStrict), safe_write(), политика путей/хуков, маркеры и INI/JSON-патчинг
    ├── process.rs              # Ограниченный запуск команд (таймаут 5с, процесс-группа SIGKILL, пул на 16 потоков)
    ├── tui/                    # Событийный цикл Ratatui, TerminalGuard с panic-hook, неблокирующий mpsc-воркер реестра
    └── i18n/                   # Словари локализации (русский и английский языки)
```

</details>

---

## ▸ CLI, TUI и интеграция с композиторами

### Основные команды

```bash
termonet                                # Запуск интерактивного TUI (автоопределение обоев)
termonet --apply                        # Автономно применить палитру из активных обоев и выйти
termonet --toggle-theme                 # Мгновенно переключить тёмную/светлую тему (< 5 мс из кэша)
termonet --theme dark                   # Явно установить и применить тему ('dark' или 'light')
termonet -c "#385e72" -a                # Сгенерировать и применить палитру от HEX-цвета
termonet --apply -w ~/Pictures/wall.png # Применить конкретный файл обоев в автономном режиме
termonet --variant vibrant --contrast 0.5 -a         # Разовое переопределение варианта и контрастности Material 3
termonet --variant vibrant --contrast 0.5 -a --save  # Применить и транзакционно сохранить в config.toml
termonet --list-presets                 # Список встроенных и локальных пресетов
termonet --preset catppuccin -a         # Применить двухрежимный Catppuccin (Mocha/Latte через --toggle-theme)
termonet --preset nord --save           # Сохранить Nord как пресет по умолчанию без немедленного применения
termonet --preset none --save           # Сбросить активный пресет и вернуться к динамической генерации
termonet --list-rules                   # Список установленных, локальных и доступных программ
termonet --install kitty                # Показать предупреждения, проверить SHA-256 и установить Kitty
termonet --update-rules                 # Синхронизировать репо и обновить неизменённые правила
termonet --debug-wallpaper              # Вывести диагностический отчёт всех менеджеров обоев
```

### Движок Material 3, пресеты и единый контракт CLI

- **Тонкая настройка Material 3**: Флаг `--variant <ВАРИАНТ>` поддерживает все 9 алгоритмов (`content` *(по умолчанию)*, `tonal-spot`, `vibrant`, `expressive`, `fidelity`, `monochrome`, `neutral`, `rainbow`, `fruit-salad`), а `--contrast <УРОВЕНЬ>` задаёт контрастность в диапазоне `-1.0..=1.0` (поддерживаются отрицательные значения: `--contrast -0.5` и `--contrast=-0.5`).
- **Встроенные двухрежимные пресеты (13 тем)**: `catppuccin` (`catppuccin-mocha`, `catppuccin-latte`, `mocha`, `latte`), `dracula` (`dracula-dark`, `alucard`), `everforest` (`everforest-dark`, `everforest-light`), `gruvbox` (`gruvbox-dark`, `gruvbox-light`), `kanagawa` (`kanagawa-wave`, `kanagawa-lotus`), `midnight-spark` (`midnight_spark`, `champagne`, `nye` — *Новый год*), `nord` (`nord-dark`, `nord-light`), `one-dark` (`onedark`, `one_dark`, `one-light`), `rose-pine` (`rosepine`, `rose_pine`, `rose-pine-dawn`), `solarized` (`solarized-dark`, `solarized-light`), `spruce-gold` (`spruce`, `spruce_gold`, `evergreen-gold`, `new-year` — *Новый год*), `tokyo-night` (`tokyonight`, `tokyo_night`, `tokyo-night-day`) и `winter-frost` (`frost`, `winter_frost`, `winter-frost-dark`, `winter-frost-light` — *Новый год*). Каждый пресет содержит и тёмную, и светлую схемы, остаётся доступен круглый год и поднимается в верхнюю праздничную секцию `SourcePicker` во время активного праздника (`holiday_mode = "auto" | "off" | "new-year"`, либо переменная `TERMONET_HOLIDAY=new-year` / `off`). Для просмотра всех пресетов используйте `--list-presets`, а для сброса — `--preset none` или `--preset off`.
- **Единый контракт CLI и `--save`**:
  - Переопределения в headless CLI (`--variant`, `--contrast`, `--preset`, `--backup`/`--no-backup`) по умолчанию **разовые (one-shot)** и не изменяют `config.toml` без флага `--save` (например, `termonet --variant vibrant --contrast 0.5 -a --save` применяет и транзакционно сохраняет только при нуле ошибок; `termonet --preset nord --save` или `termonet --preset none --save` обновляют только `config.toml` без применения).
  - Обычный интерактивный TUI (`termonet` без флагов) продолжает сохранять `config.toml` автоматически без необходимости указывать `--save`.
  - Флаги `--variant`, `--contrast`, `--preset`, `--list-presets` и `--save` компилируются всегда и работают даже при сборке с `--no-default-features`.

<details>
<summary>Полная справка параметров командной строки (--help)</summary>

```text
Использование: termonet [ОПЦИИ] [ПУТЬ_К_ОБОЯМ]

Параметры автономного режима / автоматизации:
  -a, --apply              Автономный режим: применить тему из активных обоев и выйти
  -f, --force              Принудительное применение или перезапись изменённых правил
  -c, --color <HEX>        Сгенерировать палитру напрямую из HEX-цвета (например, '#385e72')
      --toggle-theme       Мгновенно переключить тему (тёмная/светлая) и применить
      --theme <РЕЖИМ>      Установить и применить тему ('dark' или 'light')
      --save               Сохранить переданные настройки (--variant, --contrast, --preset, --backup/--no-backup, --theme) в config.toml

Движок цветов и пресеты:
      --variant <ВАРИАНТ>  Вариант схемы Material 3 (content, tonal-spot, vibrant, expressive, fidelity, monochrome, neutral, rainbow, fruit-salad)
      --contrast <УРОВЕНЬ> Уровень контрастности Material 3 в [-1.0, 1.0] (по умолчанию: 0.0)
      --preset <ИМЯ|none>  Применить встроенный/локальный пресет или 'none'/'off' для сброса
      --list-presets       Показать список встроенных и локальных пресетов и выйти

Управление реестром и шаблонами:
      --list-rules         Показать установленные, локальные и доступные в репо программы
      --install <ID>       Установить правило и шаблон из репозитория (поддерживает repo/id)
      --remove-rule <ID>   Удалить отслеживаемые файлы правила и шаблона
      --update-rules       Синхронизировать репо и обновить неизменённые правила
      --reset-rules        Принудительно сбросить отслеживаемые правила с .bak
      --sync-repos         Обновить локальный кэш индексов без установки программ
  -y, --yes                Подтверждать установку/удаление без интерактивного запроса

Общие параметры:
  -w, --wallpaper <ПУТЬ>   Путь к изображению обоев (PNG, JPG, GIF, WebP)
  -i, --wizard, --init     Запустить мастер начальной настройки
      --no-backup          Отключить создание резервных копий (.bak, .original)
      --backup             Включить создание резервных копий (.bak, .original)
      --debug-wallpaper    Вывести диагностический отчёт менеджеров обоев
  -V, --version            Показать версию программы
  -h, --help               Показать справочную информацию

TUI Controls:
  Left / Right (h / l)     Switch between tabs (1. Theme .. 4. Apply)
  1, 2, 3, 4               Jump directly to Theme / Preview / Apps / Apply
  Up / Down (k / j)        Navigate controls, apps, pickers, or summary
  Enter / Space            Activate option, toggle app, or install [↓] app
  Tab                      Toggle WCAG 2.1 Contrast / 16 ANSI table (in Preview)
  x                        Toggle reload hook for selected app (in Apps)
  u                        Sync repositories and update installed rules (in Apps)
  d / Delete               Remove downloaded registry program files (in Apps)
  r                        Auto-detect wallpaper from active daemon (in Theme)
  s / F2                   Open compact System Settings modal
  ?                        Show keyboard shortcuts help overlay
  q / Esc                  Close modal or quit
```

</details>

<details>
<summary>Экраны TUI v2 и горячие клавиши</summary>

| Вкладка | Экран | Назначение |
| :---: | :--- | :--- |
| **1** | **Тема** | Фокусируемые элементы управления (`Режим`, `Источник`, динамические `Монитор` / `Seed` топ-5 кандидатов / `Вариант` / `Контраст`) + карточка активной палитры и полоса 16 ANSI-свотчей |
| **2** | **Предпросмотр** | Живой макет терминала, подсветки кода Rust и UI-элементов + аудит контрастности **WCAG 2.1** (`[AAA]`/`[AA]`/`[AA-L]`/`[LOW]`); клавиша `Tab` переключает на полную таблицу 16 ANSI (HEX/RGB) |
| **3** | **Приложения** | Чистый список локальных/установленных/реестровых программ + динамическая карточка деталей с основными и `[[files]]`/`[[patches]]` целями и статусом хука (`x` переключает хук) |
| **4** | **Применить** | Сводка активной темы (источник, режим, вариант/контраст, планируемые записи и отвязанные хуки) с подтверждением по `Enter` |

**Модальные окна и Live Preview**:
- **`SourcePicker` и `VariantPicker`**: открываются из строк `Источник` и `Вариант` на вкладке `1. Тема`. Перемещение `↑`/`↓` мгновенно показывает превью в интерфейсе; `Enter` сохраняет в `config.toml`; `Esc` откатывает состояние без единой записи на диск.
- **Компактные системные настройки (`s` / `F2`) vs мастер первого запуска**: `s` / `F2` открывает 7-строчное окно системных настроек без дублирования контролов темы (Язык, Шрифт шапки, Праздничный режим, Дисплейный сервер, Бэкенд обоев, Бэкапы, Автообновление правил) и пункт `Запустить мастер первичной настройки…`.
- **Справка (`?`)**: выводит полную шпаргалку клавиш поверх текущего экрана.

| Клавиша | Действие |
| :--- | :--- |
| `←` / `→` (`h` / `l`) | Переключение между вкладками (`1. Тема` .. `4. Применить`) на главном экране или значений внутри `Настроек` |
| `[` / `]` (и `-` / `+` для `Контраста`) | Шаг inline-контролов (`Режим`, `Монитор`, `Seed`, `Контраст`) на вкладке `1. Тема` |
| `1`, `2`, `3`, `4` | Прямой переход на `Тема` / `Предпросмотр` / `Приложения` / `Применить` |
| `↑` / `↓` (`k` / `j`) | Навигация по элементам управления, приложениям, пикерам, настройкам и сводке |
| `Enter` / `Пробел` | Активировать пункт / открыть пикер, переключить или установить `[↓]` программу (`Enter` применяет тему на `4. Применить`; на жёлтых хуках фокус на «Отмена») |
| `Tab` | Переключить аудит контраста WCAG 2.1 / таблицу 16 ANSI (на `2. Предпросмотр`) |
| `x` | Включить / отключить хук перезапуска выбранного приложения (на `3. Приложения`) |
| `u` | Синхронизировать репозитории и обновить установленные правила (на `3. Приложения`; подтверждение при правках/смене хука) |
| `d` / `Delete` | Удалить скачанные файлы программы из реестра (на `3. Приложения`) |
| `r` | Автоопределить обои из активного демона (на `1. Тема`) |
| `s` / `F2` | Открыть компактное окно системных настроек |
| `?` | Показать окно справки по горячим клавишам |
| `q` / `Esc` / `Ctrl+C` | Закрыть модальное окно (с откатом live-preview) или выйти из Termonet |

</details>

<details>
<summary>Рецепты для композиторов, хуков обоев и systemd (Hyprland, Sway, waypaper, systemd)</summary>

Поскольку Termonet не висит в памяти фоновым демоном и использует `~/.local/state/termonet/state.toml` для пропуска холостых запусков, его удобно привязать к горячим клавишам, хукам или таймеру:

#### Hyprland (`~/.config/hypr/hyprland.conf` / `hyprland.lua`)

```ini
exec-once = termonet --apply
bind = $mainMod, T, exec, termonet --toggle-theme
```

#### Sway (`~/.config/sway/config`)

```ini
exec termonet --apply
bindsym $mod+t exec termonet --toggle-theme
```

#### Скрипт смены обоев / хук `waypaper`

```bash
# В скрипте смены обоев для awww / swww
awww img "$1" && termonet --apply -w "$1"
```

```ini
# ~/.config/waypaper/config.ini
post_command = termonet --apply -w $wallpaper
```

#### Пользовательский сервис и таймер `systemd`

```ini
# ~/.config/systemd/user/termonet.service
[Unit]
Description=Update Material You theme from active desktop wallpaper

[Service]
Type=oneshot
ExecStart=%h/.local/bin/termonet --apply
```

```ini
# ~/.config/systemd/user/termonet.timer
[Unit]
Description=Periodically check active wallpaper for Termonet

[Timer]
OnBootSec=10s
OnUnitActiveSec=30s

[Install]
WantedBy=timers.target
```

```bash
systemctl --user enable --now termonet.timer
```

</details>

---

## ▸ Конфигурация, репозитории и свои шаблоны

Конфигурация с подробными комментариями хранится в `~/.config/termonet/config.toml` (схема v6; пропущенные ключи подставляются по умолчанию, а минимальные конфиги без автозаголовка не перезаписываются), пользовательские пресеты — в `~/.config/termonet/presets/*.toml`, источники шаблонов — в `~/.config/termonet/repos/*.toml`, а манифест установленных программ и кэш индексов — в `~/.local/state/termonet/installed.toml` и `~/.local/state/termonet/registry_cache/`:

```toml
language = "ru"              # "ru" | "en"
tui_theme = "dark"           # "dark" | "light" | "system"
font_mode = "pixel"          # "pixel" | "standard"
holiday_mode = "auto"        # "auto" | "off" | "new-year" (переопределение: TERMONET_HOLIDAY)
display_server = "wayland"   # "wayland" | "x11"
wallpaper_backend = "auto"   # "auto", "awww", "swww", "hyprpaper", "wpaperd", "swaybg", "mpvpaper", "gnome", "kde", "feh", "nitrogen", "manual"
scheme_variant = "content"   # "content" | "tonal-spot" | "vibrant" | "expressive" | "fidelity" | "monochrome" | "neutral" | "rainbow" | "fruit-salad"
contrast_level = 0.0         # -1.0..=1.0
# preset = "catppuccin"      # Опциональный статический пресет (перекрывает динамическую генерацию)
enabled_programs = []
auto_update_rules = true     # Еженедельная проверка (раз в 7 дней) при старте TUI или --apply
create_backups = false
```

<details>
<summary>Полная комментированная схема config.toml (Schema v6), свои пресеты и репозитории</summary>

```toml
# ==============================================================================
# Termonet Configuration
# Путь: ~/.config/termonet/config.toml
# Schema Version: 6
# ==============================================================================

language = "ru"
tui_theme = "dark"
font_mode = "pixel"
holiday_mode = "auto"
display_server = "wayland"
wallpaper_backend = "auto"

# Главный монитор (раскомментируйте для указания)
# primary_monitor = "eDP-1"

# Ручной путь к обоям (используется при wallpaper_backend = "manual" или как fallback)
# manual_wallpaper_path = "/path/to/wallpaper.png"

scheme_variant = "content"
contrast_level = 0.0
# preset = "catppuccin"

enabled_programs = []
auto_update_rules = true
create_backups = false
```

Чтобы создать свой локальный пресет (или переопределить встроенный пресет с тем же ID), создайте файл `~/.config/termonet/presets/<id>.toml` (схема v1). Неуказанные роли автоматически выводятся из `seed` (и опциональных `variant` / `contrast`), а опциональные секции `[dark]`, `[light]`, `[terminal]` и `[terminal_light]` переопределяют конкретные цвета:

```toml
# ~/.config/termonet/presets/rose-pine.toml
version = 1
name = "Rosé Pine"
description = "All natural pine, faux fur and a bit of soho vibes"
seed = "#c4a7e7"

[dark]
background = "#191724"
surface = "#1f1d2e"
on_surface = "#e0def4"
primary = "#c4a7e7"

[light]
background = "#faf4ed"
surface = "#fffaf3"
on_surface = "#575279"
primary = "#907aa9"

[terminal]
color1 = "#eb6f92"
color2 = "#31748f"
```

Чтобы подключить свой репозиторий шаблонов, добавьте `.toml`-файл в `~/.config/termonet/repos/` (например, `my-rice.toml`):

```toml
name = "my-rice"
url = "https://raw.githubusercontent.com/<user>/<repo>/main"
priority = 100
enabled = true
```

</details>

<details>
<summary>Создание своих правил, шаблонов, переменные и безопасные бэкапы</summary>

Поддержка любой программы задаётся двумя файлами — правилом (`~/.config/termonet/rules/<app>.toml`) и шаблоном MiniJinja (`~/.config/termonet/templates/<app>.tmpl`):

1. **Файл правила (`~/.config/termonet/rules/foot.toml`)**:
   ```toml
   version = 2
   name = "Foot"
   template = "foot.tmpl"
   output_path = "~/.config/foot/colors-termonet.ini"
   target_config = "~/.config/foot/foot.ini"
   import_line = "include = ~/.config/foot/colors-termonet.ini"
   import_position = "bottom"   # "top" | "bottom"
   comment_style = "hash"       # опционально: "hash" | "blockcss" | "slash" | "doubledash"
   reload_cmd = ""
   ```

2. **Файл шаблона (`~/.config/termonet/templates/foot.tmpl`)**:
   ```ini
   # termonet-version: 4
   [colors]
   background = {{ terminal.background.strip }}
   foreground = {{ terminal.foreground.strip }}
   regular0 = {{ terminal.color0.strip }}
   regular1 = {{ terminal.color1.strip }}
   ...
   bright7 = {{ terminal.color15.strip }}
   ```

3. **Доступные переменные и фильтры**:
   - **Активная тема (`active.*` / `theme.*`)** и явные **`dark.*`** / **`light.*`**: `primary`, `on_primary`, `primary_container`, `on_primary_container`, `secondary`, `on_secondary`, `secondary_container`, `on_secondary_container`, `tertiary`, `on_tertiary`, `error`, `on_error`, `surface`, `on_surface`, `surface_variant`, `on_surface_variant`, `background`, `on_background`, `outline`.
   - **Терминальные ANSI (`terminal.*`, `terminal_dark.*`, `terminal_light.*`)**: `color0`..`color15`, `background`, `foreground`, `cursor`, а также **`seed_color`**.
   - **Контекст режима темы**: **`is_dark`** (`bool`: `true` / `false`) и **`mode`** (`"dark"` | `"light"`) для условной логики (`{% if is_dark %}...{% endif %}`) и подстановки в строки.
   - **Свойства цвета и фильтры**: `.hex` (`#adc6ff`), `.strip` (`adc6ff`), `.rgb` (`173, 198, 255`), `.r`/`.g`/`.b`, а также фильтры `| hex`, `| strip` (`stripped`), `| rgb`, `| hypr_rgb` (`rgb(adc6ff)`), `| hypr_rgba("ee")` (`rgba(adc6ffee)`).

4. **Многофайловые цели (`[[files]]`) и структурные патчи (`[[patches]]`)**:
   Верхнеуровневые `template` и `output_path` можно опустить, если правило задаёт хотя бы один блок `[[files]]` или `[[patches]]`:
   - **`[[files]]`**: записывает дополнительные файлы (`template = "..."` или встроенный `content = "..."`) по пути `output_path` с политикой `write_mode = "overwrite" | "create_if_missing"`, условием `when = "always" | "dark" | "light"` и опциональными `target_config` / `import_line` / `import_position` / `comment_style`.
   - **`[[patches]]`**: точечно обновляет существующие конфиги через `format = "ini" | "json" | "marker_block"`, `path`, `create_if_missing = true | false` и `when = "always" | "dark" | "light"`:
     - `ini`: построчное обновление ключей в опциональной секции `section` через `[patches.set]` с сохранением комментариев и отступов (значения поддерживают MiniJinja).
     - `json`: патчинг JSON / JSONC с сохранением комментариев через `set`: ключи трактуются как буквальные JSON-ключи (ключи с точками вроде `"workbench.colorTheme"` не разбиваются и не требуют экранирования), а вложенные TOML-таблицы (`[patches.set."..."]`) рекурсивно глубоко сливаются (deep-merge) во вложенные JSON-объекты.
     - `marker_block`: многострочный `template` или `content` в блоке маркеров `CommentStyle` (`marker_id` опционален, по умолчанию `"termonet colors"`, допустимы `[a-zA-Z0-9 _-]` до 48 символов).

   ```toml
   # Пример: ~/.config/termonet/rules/vscodium.toml (правило только с [[patches]])
   version = 1
   name = "VSCodium"

   [[patches]]
   format = "json"
   path = "~/.config/VSCodium/User/settings.json"
   create_if_missing = false

   [patches.set]
   "workbench.colorTheme" = "{% if is_dark %}Default Dark Modern{% else %}Default Light Modern{% endif %}"

   [patches.set."workbench.colorCustomizations"]
   "editor.background" = "{{ active.surface.hex }}"
   ```

   ```toml
   # Пример: GTK 3 — дополнительный CSS-файл + патч INI
   version = 1
   name = "GTK 3"

   [[files]]
   template = "gtk3.tmpl"
   output_path = "~/.config/gtk-3.0/colors-termonet.css"
   target_config = "~/.config/gtk-3.0/gtk.css"
   import_line = "@import 'colors-termonet.css';"
   import_position = "top"

   [[patches]]
   format = "ini"
   path = "~/.config/gtk-3.0/settings.ini"
   section = "Settings"

   [patches.set]
   gtk-application-prefer-dark-theme = "{% if is_dark %}1{% else %}0{% endif %}"
   ```

5. **Неразрушающая безопасность**:
   - Все активные пути назначения (основной, `[[files]]`, `[[patches]]`) проходят pre-flight проверку `PathSafetyContext` ещё до записи первого файла.
   - При `create_backups = true` перед первым изменением `target_config` или `[[patches]]` один раз создаётся эталон `<file>.original`, а перед обновлениями правил — `<file>.bak`; сгенерированные палитры (`output_path`) пишутся атомарно через `safe_write()` без `.bak`-копий.
   - Импорты и блоки `marker_block` изолируются маркерами (`# >>> termonet colors >>> ... # <<< termonet colors <<<`), а старые импорты Pywal аккуратно заменяются на месте.

</details>

---

## ▸ Дорожная карта (Roadmap)

История вышедших релизов (`v0.1.0` – `v2.3.0`) и подробные списки изменений доступны в [GitHub Releases](https://github.com/Denxrc/termonet/releases).

- [x] **v2.0 — Продвинутая колористика, пресеты и визуальный контроль**
  - [x] Расширенные многофайловые правила (`[[files]]`), контекст `is_dark`/`mode`, структурные патчи `ini` / `json` (JSONC) / `marker_block` в `[[patches]]` и Registry v2 `extra_templates`
  - [x] Выбор варианта генерации Material 3 (все 9 вариантов: `content`..`fruit-salad`) и непрерывная настройка контрастности (`-1.0..=1.0`) через Schema v4 конфиг, `--variant`, `--contrast` и `--save`
  - [x] Встроенные двухрежимные пресеты (13 тем, включая праздничные `winter-frost`, `spruce-gold`, `midnight-spark`), расширяемый реестр праздников (`holiday_mode`, `TERMONET_HOLIDAY`), праздничная шапка TUI и локальные `~/.config/termonet/presets/*.toml` с частичным переопределением через `--preset <name|none>` и `--list-presets`
  - [x] Интерактивный TUI v2 (`Тема`, `Предпросмотр`, `Приложения`, `Применить`) с live-preview пикерами движка/пресетов, выбором из топ-5 seed-кандидатов обоев, мокапом терминала/кода/UI с аудитом контрастности WCAG 2.1, компактными настройками `s`/`F2` и справкой `?`
- [x] **v2.3 — `mpvpaper` и pure-Rust видеообои**
  - [x] Бэкенд Wayland `mpvpaper` (скан `/proc`, перестановка флагов GNU `getopt_long`, разбор `-o`, JSON-IPC с `request_id`, откат к `/proc/<pid>/fd` для папок/плейлистов, фильтрация сетевых URI)
  - [x] Опциональная pure-Rust фича Cargo `video` (включена по умолчанию): декодирование первого кадра `MP4`, `M4V`, `MOV`, `MKV`, `WebM` (`H.264`, `H.265/HEVC`, `VP9`, `AV1`) без внешних бинарников (`ffmpeg`/`mpv`)
  - [x] Универсальное разрешение относительных/`~` путей (`cwd` и `/proc/<pid>/cwd`), схема конфига v6 (миграция `v1..v5 -> v6`) и CI-проверки MSRV `1.97` / musl
- [ ] **v3.0+ — Системная экосистема и смелые идеи**
  - [ ] Синхронизация с XDG Desktop Portal (`org.freedesktop.appearance.color-scheme`) через D-Bus
  - [ ] Независимые профили тем для разных мониторов при разных обоях
  - [ ] Экспорт палитр в `base16`, `json` и `css`
  - [ ] *[Экспериментально / В планах]* Порт на Windows (Win32 API обоев, Windows Terminal `settings.json`, PowerShell `$PROFILE`, GlazeWM/Zebar)

---

<div align="center">

<sub>Лицензия MIT · Написано на Rust для Linux · <a href="ARCHITECTURE.ru.md">Архитектура</a> · <a href="README.md">English version</a></sub>

</div>
