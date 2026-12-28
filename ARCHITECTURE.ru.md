# Termonet — Архитектура, инварианты безопасности и руководство разработчика

[English](ARCHITECTURE.md) | [Русский](ARCHITECTURE.ru.md) · [README](README.ru.md)

> **Памятка для разработчиков и ИИ-агентов**: Этот документ является каноническим, единым источником истины по архитектуре и внутреннему устройству кодовой базы **Termonet** (современный Rust в 8 модульных подсистемах). Здесь описаны структура подсистем, жизненные циклы выполнения, механизмы IPC, контракты безопасности данных и руководства по расширению функциональности. Обращайтесь к этому документу перед планированием и внесением изменений в код.

---

## Содержание
1. [Обзор системы и ключевые принципы](#1-обзор-системы-и-ключевые-принципы)
2. [Структура репозитория и разбор подсистем](#2-структура-репозитория-и-разбор-подсистем)
   - [2.1 Feature-флаги Cargo и границы условной компиляции](#21-feature-флаги-cargo-и-границы-условной-компиляции)
3. [Основные жизненные циклы и потоки данных](#3-основные-жизненные-циклы-и-потоки-данных)
   - [3.1 Автономный CLI-конвейер (`--apply`, `--toggle-theme`, `--theme`, `--color`)](#31-автономный-cli-конвейер---apply---toggle-theme---theme---color)
   - [3.2 Жизненный цикл интерактивного TUI и конечный автомат](#32-жизненный-цикл-интерактивного-tui-и-конечный-автомат)
   - [3.3 Параллельное автоопределение обоев и приоритет окружения](#33-параллельное-автоопределение-обоев-и-приоритет-окружения)
   - [3.4 Квантование Material Design 3 и генерация палитры](#34-квантование-material-design-3-и-генерация-палитры)
   - [3.5 Рендеринг шаблонов, эталонные бэкапы и инъекция маркеров](#35-рендеринг-шаблонов-эталонные-бэкапы-и-инъекция-маркеров)
4. [Подсистема обнаружения обоев и мультимониторности](#4-подсистема-обнаружения-обоев-и-мультимониторности)
   - [4.1 Контракт трейта `WallpaperProvider`](#41-контракт-трейта-wallpaperprovider)
   - [4.2 Реализации бэкендов и механизмы опроса](#42-реализации-бэкендов-и-механизмы-опроса)
   - [4.3 Арбитраж мониторов и дедупликация](#43-арбитраж-мониторов-и-дедупликация)
   - [4.4 Конвейер санитизации и валидации путей](#44-конвейер-санитизации-и-валидации-путей)
   - [4.5 Фреймворк диагностики (`--debug-wallpaper`)](#45-фреймворк-диагностики---debug-wallpaper)
5. [Архитектура конфигурации и хранения состояния](#5-архитектура-конфигурации-и-хранения-состояния)
   - [5.1 Управление путями XDG (`AppPaths`)](#51-управление-путями-xdg-apppaths)
   - [5.2 Версионирование схемы конфигурации и миграции](#52-версионирование-схемы-конфигурации-и-миграции)
   - [5.3 Инвалидация кэша и состояния (`state.toml`)](#53-инвалидация-кэша-и-состояния-statetoml)
6. [Ключевые инварианты и контракты безопасности](#6-ключевые-инварианты-и-контракты-безопасности)
7. [Практическое руководство по расширению](#7-практическое-руководство-по-расширению)
   - [7.1 Добавление нового бэкенда обоев](#71-добавление-нового-бэкенда-обоев)
   - [7.2 Добавление или обновление правила и шаблона программы](#72-добавление-или-обновление-правила-и-шаблона-программы)
   - [7.3 Добавление нового CLI-флага или режима работы](#73-добавление-нового-cli-флага-или-режима-работы)
   - [7.4 Добавление нового экрана, настройки или клавиши TUI](#74-добавление-нового-экрана-настройки-или-клавиши-tui)
8. [Стандарты тестирования и верификации](#8-стандарты-тестирования-и-верификации)

---

## 1. Обзор системы и ключевые принципы

**Termonet** — высокопроизводительный динамический генератор тем Material You (Material Design 3) и цветовых палитр для Linux-окружений (Wayland-композиторов, оконных менеджеров X11 и полноценных DE). Программа извлекает доминантные цвета из текущих обоев рабочего стола (или заданного HEX-цвета), рассчитывает гармонизированные светлую и темную схемы вместе с 16-цветной ANSI-палитрой терминала, рендерит их через встроенный движок MiniJinja в конфиги целевых программ (терминалы, панели состояния, лаунчеры, оконные менеджеры) и аккуратно внедряет импорт в пользовательские dotfiles без повреждения остальных настроек.

### Базовые архитектурные опоры

1. **Отсутствие зависимостей от интерпретаторов в рантайме**:
   - Написано полностью на Rust (Edition 2024).
   - Сборка в `release` с Thin LTO, `opt-level = 3`, `strip = true` и `panic = "unwind"` (чтобы `catch_unwind` защищал от паник стороннего декодера `rusty_vp9`) дает автономный бинарник (~11 МБ) без зависимостей от Python или Node.js; внешние системные утилиты (`gsettings`, `dbus-send`, `sh -c` для пользовательских хуков или CLI композиторов) вызываются только при опросе рабочего стола или перезагрузке тем.
2. **Безопасное и неразрушающее изменение файлов**:
   - **Неизменяемый эталонный бэкап**: при `create_backups = true` в `config.toml` перед первым изменением пользовательского конфига создается снимок `<filename>.original` (который никогда не перезаписывается).
   - **Изолированные блоки маркеров**: инъекции импортов строго ограничены комментариями-маркерами с учетом языка (`>>> termonet colors >>> ... <<< termonet colors <<<`). Всё содержимое за их пределами остается нетронутым.
   - **Безопасная атомарная запись**: перед записью на диск проверяется побайтовое совпадение содержимого, чтобы не дергать файловые вотчеры (`inotify`) и не обновлять `mtime` впустую.
3. **Строгое разделение доменов**:
   - **Чистое ядро**: извлечение цветов и математика палитр (`src/core/`) полностью изолированы от ввода-вывода, графических серверов и интерфейса.
   - **Независимость от графического сервера**: подсистема поиска обоев (`src/wallpaper/`) прячет UNIX-сокеты Wayland, чтение `/proc` и вызовы DBus за единым трейтом `WallpaperProvider`.
   - **Единая логика для CLI и TUI**: автономный режим (`--apply`, `--toggle-theme`, `--theme`) и интерактивный TUI (`ratatui`) используют одни и те же правила, шаблонизатор и конфиг-движок.
4. **Устойчивость к фрагментации Linux-десктопов**:
   - Вместо опоры на один стандарт Termonet строит многоуровневые цепочки отката: прямые UNIX domain sockets, специализированные CLI утилит и парсинг статических конфигов для каждого демона.

---

## 2. Структура репозитория и разбор подсистем

Кодовая база организована в 8 модульных подсистем:

```text
src/
├── main.rs                   # Точка входа бинарника, диспетчер CLI/реестра/TUI и недельный цикл
├── lib.rs                    # Корень библиотеки, feature-gated реэкспорты модулей, Result / TermonetError
├── error.rs                  # Типизированный enum ошибок (TermonetError; варианты Image/Video за флагами `images`/`video`)
├── process.rs                # Ограниченный запуск команд (таймауты 1.5–2 с, процесс-группа SIGKILL, пул на 16 потоков)
├── cli/                      # Автономное CLI-применение, строгий парсер и команды реестра (компилируется всегда)
│   ├── mod.rs                # Исполнитель headless-режима (run_cli_mode) и CliArgs (учёт флагов images/wallpaper)
│   ├── parser.rs             # Строгий парсер CLI-флагов, проверка feature-флагов и валидация режима
│   ├── help.rs               # Форматирование справочных текстов `--help` / `--version` (EN/RU)
│   ├── registry_cmd.rs       # [feature = "registry"] CLI-команды реестра (--install, --update-rules и др.)
│   └── mod_test.rs           # Модульные тесты парсера и headless-режима CLI
├── config/                   # Пути XDG и конфигурация приложения (компилируется всегда)
│   ├── mod.rs                # Публичные реэкспорты конфигурации
│   ├── paths.rs              # AppPaths: XDG-директории (presets/, repos/, registry_cache/, installed.toml) и ~
│   ├── paths_test.rs         # Модульные тесты XDG-путей и разворота `~`
│   ├── settings/             # Схема AppConfig (v7), validate(), миграции v1..v6 -> v7 и детектор темной темы
│   │   ├── mod.rs            # Типы настроек, validate(), детектор темной темы, save/load
│   │   ├── toml.rs           # Комментированный TOML-сериализатор Schema v7
│   │   └── mod_test.rs       # Модульные тесты схемы настроек и миграций
│   ├── state.rs              # Персистентный кэш AppStateCache (~/.local/state/termonet/state.toml; CacheSource::Preset и last_seed_candidates)
│   └── state_test.rs         # Модульные тесты кэша состояния
├── core/                     # Чистый домен: типы цветов, квантование, палитры и пресеты (компилируется всегда)
│   ├── mod.rs                # Реэкспорты ядра (подмодуль `image` за `images`, `video` за `video`)
│   ├── image.rs              # [feature = "images"] Загрузка картинок, 1-й кадр GIF/WebP, делегирование видео, сжатие
│   ├── video/                # [feature = "video"] Pure-Rust демуксеры MP4/MKV/WebM и декодеры H.264/HEVC/VP9/AV1
│   ├── image_test.rs         # [feature = "images"] Тесты загрузки и сжатия изображений
│   ├── color.rs              # RgbColor (zero-alloc HEX, безусловный WCAG 2.1 luminance/contrast; `From<RgbColor> for ratatui::style::Color` на `tui`), WcagLevel, MaterialScheme, TerminalPalette
│   ├── color_test.rs         # Тесты цветовых пространств и контрастности WCAG 2.1
│   ├── holiday.rs            # Безусловный декларативный реестр HOLIDAY_SPECS, кросс-годовой DateRange, libc::localtime_r, HolidayMode и TERMONET_HOLIDAY
│   ├── holiday_test.rs       # Тесты календарных окон, границ дат, переопределений env и сериализации HolidayMode
│   ├── palette.rs            # SchemeVariant (9), PaletteOptions, GeneratedPalette (`from_seed_color*` всегда; `extract_seed_candidates` и `from_image_path_with_candidates` на `images`)
│   ├── palette_test.rs       # Тесты генерации палитр Material 3, контрастности и 16 ANSI-цветов
│   ├── presets.rs            # 13 двухрежимных встроенных пресетов (вкл. 3 новогодних), локальный TOML-загрузчик, FNV-1a отпечатки, валидация
│   └── presets_test.rs       # Тесты встроенных и локальных пресетов, алиасов и валидации имён
├── registry/                 # [any(feature = "registry", feature = "tui")] Внешний реестр шаблонов
│   ├── mod.rs                # [feature = "registry"] RegistryService, RegistryOps, 7-дневное автообновление
│   ├── repos.rs              # Управление репозиториями и индексация каталогов (registry.toml)
│   ├── catalog.rs            # Слияние каталогов и фильтрация установленных/доступных шаблонов
│   ├── install.rs            # Пайплайн установки v2 (extra_templates, владение файлами, транзакционный откат)
│   ├── update.rs             # Проверка обновлений, недельное автообновление и многофайловое удаление с откатом
│   ├── storage.rs            # [feature = "registry"] Работа с `installed.toml` под `flock` (общий acquire_advisory_lock_with_timeout)
│   ├── client.rs             # [feature = "registry"] Трейт RegistryTransport и HTTPS-клиент (ureq + rustls)
│   ├── client_test.rs        # Тесты HTTPS-транспорта и разбора ответов реестра
│   ├── types.rs              # CatalogEntry/CatalogStatus (registry|tui); манифесты v1/v2, extra_templates и sha2 (registry)
│   └── types_test.rs         # Тесты типов каталога и санитайзеров манифестов
├── wallpaper/                # [feature = "wallpaper"] Поиск обоев, протоколы IPC и санитизация путей
│   ├── mod.rs                # Маршрутизация get_current_wallpaper и приоритеты query_auto_monitors
│   ├── mod_test.rs           # Тесты маршрутизации и автоопределения обоев
│   ├── monitor.rs            # MonitorWallpapers и политики выбора главного монитора
│   ├── monitor_test.rs       # Тесты выбора главного монитора и политик разрешения конфликтов
│   ├── path.rs               # Percent-декодирование, удаление file:// и валидация файлов на диске
│   ├── path_test.rs          # Тесты санитизации и декодирования URI путей обоев
│   ├── provider/             # Трейт WallpaperProvider, провайдеры (`wayland.rs`, `de.rs`, `x11.rs`) и `mod_test.rs`
│   ├── wayland/              # [feature = "wayland"] Демоны Wayland (`awww.rs`, `hyprpaper.rs`, `mpvpaper.rs`, `swaybg.rs`, `wpaperd.rs`, `mod_test.rs`)
│   ├── de.rs                 # [feature = "de"] Окружения рабочего стола: GNOME (gsettings) и KDE Plasma (appletsrc)
│   └── de_test.rs            # Тесты парсинга конфигов GNOME и KDE Plasma
├── template/                 # Рендеринг MiniJinja, бэкапы и инъекция правил (компилируется всегда)
│   ├── mod.rs                # Реэкспорты модуля шаблонов
│   ├── backup.rs             # Эталонный бэкап (.original), страховочный (.bak) и safe_write
│   ├── backup_test.rs        # Тесты создания бэкапов, атомарной записи и отката
│   ├── engine/               # TemplateEngine (MiniJinja: `mod.rs`, фильтры форматирования и HCT/sRGB-трансформаций `filters.rs`, `views.rs` с `is_dark`/`mode`, `mod_test.rs`)
│   └── rules/                # Правила (`mod.rs`, `loader.rs`, `apply.rs`, `inject.rs`, `patch_{ini,json,marker}.rs`, `safety.rs`, `mod_test.rs`, `patch*_test.rs`)
├── tui/                      # [feature = "tui"] Интерактивный TUI v2 на Ratatui и Crossterm
│   ├── mod.rs                # Цикл событий run_tui (с тиком 160 мс только при активном празднике), 1-строчная панель статуса, 80-col футер, модалки
│   ├── atmosphere.rs         # Движок праздничной атмосферы TUI (снег в полях баннера, мерцающая гирлянда, компактные акценты и бейдж)
│   ├── atmosphere_test.rs    # Тесты геометрии TestBackend, безопасности границ и отсутствия холостых тиков
│   ├── terminal.rs           # RAII-обертка TerminalGuard (raw mode и alternate screen)
│   ├── terminal_test.rs      # Тесты управления терминалом и восстановления состояния
│   ├── font.rs               # Битовый 5px шрифт PixelFont на полублоках Unicode (█, ▀, ▄)
│   ├── font_test.rs          # Тесты растеризации шрифта PixelFont
│   ├── app/                  # Конечный автомат (`mod.rs`, `types.rs`, `input.rs`, `theme.rs`, `settings_modal.rs`, `registry/`, `wizard.rs`, `wallpaper.rs`, `mod_test.rs`)
│   └── views/                # Модульные рендереры со скруглёнными карточками (`BorderType::Rounded`, `< 76` колонок — вертикальный стек)
│       ├── mod.rs            # Реэкспорты представлений (`render_theme`, `render_preview`, `render_apps`, `render_apply`, `render_active_modal`, `render_header`, `render_wizard`)
│       ├── header.rs         # Адаптивная шапка с логотипом и 4 вкладками (`1. Тема`..`4. Применить`)
│       ├── theme.rs          # Шаг 1 (`1. Тема`): фокусируемые контролы (Режим, Источник, Монитор, Seed, Вариант, Контраст) + карточка активной палитры
│       ├── preview.rs        # Шаг 2 (`2. Предпросмотр`): мокап терминала/кода/UI + аудит контраста WCAG 2.1 / таблица 16 ANSI (`Tab`)
│       ├── programs.rs       # Шаг 3 (`3. Приложения`): чистый список локальных/установленных/реестровых программ + карточка деталей (`[[files]]`/`[[patches]]`, `x` для хука)
│       ├── apply.rs          # Шаг 4 (`4. Применить`): сводка активной темы, вложенные `extra_targets` и статус выполнения
│       ├── modals.rs         # Глобальный рендерер стека `ActiveModal` (`SourcePicker`, `VariantPicker`, `ContrastInput`, `Settings`, `WallpaperInput`, `Confirm`, `Help`)
│       └── wizard/           # Мастер первичной настройки (`mod.rs`, `intro.rs`, `environment.rs`, `programs.rs`, `finish.rs`)
└── i18n/                     # Интернационализация и модульные доменные словари локализации
    ├── mod.rs                # `active_language`, `set_active_language`, `current()`, `get_translations()`, `render_tpl()`
    ├── locales/              # Корневой `Translations` (`mod.rs`), разбитый на `cli/`, `errors/` (`filters.rs`, `cli.rs`, `template.rs`, `core.rs`, `wallpaper.rs`, `registry.rs`), `tui/` и `wizard/` (`#[cfg(feature = "tui")]`)
    └── mod_test.rs           # Тесты паритета ключей, плейсхолдеров и потоково-изолированного переключения языка
```

### Ответственность файлов и ключевые сущности

| Путь | Основные задачи | Ключевые структуры / функции |
| :--- | :--- | :--- |
| `src/main.rs` | Точка входа бинарника, маршрутизация CLI/реестра/TUI, недельный цикл | `main()`, `should_run_weekly_auto_update()` |
| `src/lib.rs` | Корень крейта, реэкспорт модулей и типов ошибок | `Result<T>`, `TermonetError` |
| `src/error.rs` | Типизированные ошибки ввода-вывода, изображений, видео, TOML, шаблонов, реестра и IPC | `enum TermonetError` (`Io`, `Image`, `Video`, `TomlDe`, `TomlSer`, `Template`, `WallpaperNotFound`, `Config`, `Registry`) |
| `src/process.rs` | Ограниченный запуск команд (таймауты `1.5–2 с`, `SIGKILL` группы процессов) и пул хуков | `run_command_with_timeout()`, `run_shell_in_process_group()`, `spawn_shell_detached_bounded()` |
| `src/cli/mod.rs` | Автономная оркестрация (`--apply`, `--toggle-theme`, `--theme`, `-c/--color`, `--preset`, `--save`, `--list-presets`) | `struct CliArgs`, `struct CliRunContext`, `enum PresetArg`, `run_cli_mode()`, `run_cli_mode_with_options()`, `handle_list_presets()` |
| `src/cli/parser.rs` | Строгая проверка CLI-флагов, 4-категорийная матрица конфликтов и feature-проверки | `parse_cli_args()`, `enum CliAction` (`ListPresets`, `Run`, ...) |
| `src/cli/help.rs` | Форматирование справочных текстов `--help` и `--version` (EN/RU) | `format_version_string()`, `format_help_string()`, `print_help()` |
| `src/cli/registry_cmd.rs` | CLI-команды реестра (`--install`, `--update-rules`, `--list-rules`, `--sync-repos`) | `execute_install_with_io()`, `execute_remove_rule_with_io()` |
| `src/config/state.rs` | Кэширование обоев/цвета/пресета, параметров движка, темы, отпечатка правил, `last_seed_candidates` и `last_registry_sync_at` | `struct AppStateCache` (`last_seed_candidates`, `cached_seed_candidates()`), `enum CacheSource` (`Wallpaper`, `Color`, `Preset`), `is_up_to_date_with_options()`, `save()` |
| `src/config/mod.rs` | Реэкспорты модуля конфигурации (`AppPaths`, `AppConfig`, enum-ы) | Реэкспорты модуля |
| `src/config/paths.rs` | Канонические директории XDG (`~/.config/termonet/`, `~/.local/state/termonet/`) и `~` | `struct AppPaths`, `presets_dir()`, `repos_dir()`, `registry_cache_dir()`, `installed_file()`, `expand_tilde()` |
| `src/config/settings/mod.rs` | Схема настроек (`v7`), `validate()`, миграции v1..v6 -> v7, `tui_style`, `holiday_mode`, `auto_update_rules`, детектор темной темы | `struct AppConfig` (`tui_style`, `holiday_mode`, `scheme_variant`, `contrast_level`, `preset`, ...), `Language`, `TuiTheme`, `TuiStyle`, `FontMode`, `DisplayServer`, `WallpaperBackend` |
| `src/config/settings/toml.rs` | Сериализатор комментированного `config.toml` (Schema v7) | `to_commented_toml()` |
| `src/core/mod.rs` | Реэкспорты доменного ядра (`GeneratedPalette`, `HolidayId`, `HolidayMode`, `PaletteOptions`, `SchemeVariant`, `MaterialScheme`, `RgbColor`, `presets`) | Реэкспорты модуля |
| `src/core/holiday.rs` | Безусловный декларативный реестр праздников (`HOLIDAY_SPECS`), кросс-годовой `DateRange`, `libc::localtime_r`, `TERMONET_HOLIDAY` | `enum HolidayId`, `enum HolidayMode`, `struct HolidaySpec`, `resolve_active_holiday()`, `active_holiday()` |
| `src/core/image.rs` | Загрузка изображений, извлечение первого кадра GIF/WebP, сжатие | `load_and_preprocess_image()`, `to_material_pixels()`, `EXTRACTION_SIZE = 128` |
| `src/core/color.rs` | Zero-alloc сериализация RGB, безусловная математика WCAG 2.1, 19-ролевая схема MD3, парсер HEX, палитра ANSI | `struct RgbColor` (`relative_luminance`, `contrast_ratio`, `wcag_level`), `enum WcagLevel`, `from_hex()`, `struct MaterialScheme`, `struct TerminalPalette` |
| `src/core/palette.rs` | Извлечение цветов CAM16, квантование Celebi, топ-5 seed-кандидатов, 9 вариантов и контрастность MD3 + масштабирование ANSI 16 | `enum SchemeVariant`, `struct PaletteOptions`, `struct GeneratedPalette`, `from_seed_color_with_options()`, `extract_seed_candidates()`, `from_image_path_with_candidates()` |
| `src/core/presets.rs` | 13 встроенных двухрежимных пресетов (с опциональным тегом `holiday`), загрузчик `~/.config/termonet/presets/*.toml` (`deny_unknown_fields`), FNV-1a отпечатки | `struct PresetInfo`, `struct ResolvedPreset`, `resolve_preset_from()`, `list_presets_from()`, `validate_preset_name()` |
| `src/registry/mod.rs` | Координатор реестра, 7-дневное автообновление и реэкспорты операций | `struct RegistryService`, `trait RegistryOps` |
| `src/registry/{repos,catalog,install,update}.rs` | Репозитории, каталог, установка v2 (`extra_templates`, кросс-пакетное владение, откат), удаление | `prepare_install()`, `commit_install()`, `remove_program()` |
| `src/registry/storage.rs` | Работа с `installed.toml` под блокировкой `flock` (через `acquire_advisory_lock_with_timeout`) | Блокируемое чтение/запись манифестов |
| `src/registry/client.rs` | Ограниченный HTTPS-клиент (`ureq` + `rustls`), таймауты, лимиты размера | `trait RegistryTransport`, `struct HttpTransport`, `MAX_MANIFEST_BYTES`, `MAX_ASSET_BYTES` |
| `src/registry/types.rs` | Схемы реестра (v1/v2), `extra_templates`, санитайзеры ID/путей, semver, SHA-256 | `RepoConfig`, `RegistryManifest`, `RegistryTemplateAsset`, `InstalledTemplateAsset`, `PreviewFileTarget`, `PreviewPatchTarget` |
| `src/wallpaper/mod.rs` | Определение пути к обоям с учетом бэкенда и мультимониторной политики | `get_current_wallpaper()`, `get_wallpaper_monitors()`, `query_auto_monitors()` |
| `src/wallpaper/monitor.rs` | Хранение путей по мониторам, дедупликация и выбор главного экрана | `struct MonitorWallpapers`, `resolve_primary()` |
| `src/wallpaper/path.rs` | Percent-декодирование, удаление `file://`, очистка тегов геометрии, проверка файла на диске | `clean_wallpaper_path()`, `sanitize_wallpaper_path()`, `percent_decode()` |
| `src/wallpaper/provider/mod.rs` | Абстрактный интерфейс провайдеров обоев и диагностический отчет (`mod_test.rs` рядом) | `trait WallpaperProvider`, `struct ProviderDiagnostic`, `run_all_diagnostics()` |
| `src/wallpaper/wayland/mod.rs` | Интеграции `awww`/`swww`, `hyprpaper` (UNIX-сокет + конфиг), `mpvpaper`, `swaybg`, `wpaperd` | `query_awww_or_swww()`, `query_hyprpaper()`, `query_mpvpaper()`, `query_swaybg()`, `query_wpaperd()` |
| `src/wallpaper/de.rs` | Интеграции GNOME (`gsettings`) и KDE Plasma (парсер `appletsrc` и пакетов тем) | `query_gnome()`, `query_kde()`, `resolve_kde_theme_package()` |
| `src/template/mod.rs` | Реэкспорты модуля шаблонов | Реэкспорты модуля |
| `src/template/engine/` | Обертка над MiniJinja (`mod.rs`, фильтры форматирования и HCT/sRGB-трансформаций `filters.rs`, `PaletteContextObject` в `views.rs` с `is_dark`/`mode`, `mod_test.rs`) | `struct TemplateEngine`, `build_context()`, `validate_syntax()`, `render_string_with_context()` |
| `src/template/backup.rs` | Защита конфигов: атомарный вечный `.original`, временный `.bak`, общий advisory lock, атомарная запись | `ensure_master_backup()`, `create_safety_backup()`, `acquire_advisory_lock_with_timeout()`, `safe_write()` |
| `src/template/rules/` | Схема правил (`mod.rs`, `loader.rs`, `apply.rs`, `inject.rs`, `patch_{ini,json,marker}.rs`) | `ProgramRule`, `WriteMode`, `ThemeCondition`, `PatchFormat`, `RuleFileTarget`, `RulePatch`, `CommentStyle::begin_marker_for()` |
| `src/template/rules/safety.rs` | Контекст проверки путей, блокировка опасных `reload_cmd` (разбор обёрток Linux) и классификация хуков | `PathSafetyContext::check_target_path()`, `classify_reload_cmd()` |
| `src/tui/mod.rs` | Драйвер цикла событий TUI v2 (с условным 160 мс тиком анимации праздника), глобальная 1-строчная панель статуса/уведомлений, 80-col width-budgeted футер и модалки (`mod_test.rs` рядом) | `run_tui()`, `render_status_bar()`, `render_footer()` |
| `src/tui/atmosphere.rs` | Zero-idle-CPU движок праздничной атмосферы TUI (снег в полях баннера, гирлянда, компактные акценты, бейдж) | `struct AtmosphereState`, `struct AtmosphereColors`, `render_pixel_header_atmosphere()`, `render_header_separator()` |
| `src/tui/terminal.rs` | RAII-обертка для безопасного входа/выхода из raw mode и alternate screen | `struct TerminalGuard`, `struct TuiTerminal` |
| `src/tui/font.rs` | Генератор 5px битового логотипа на полублоках Unicode (█, ▀, ▄) | `struct PixelFont`, `render()`, `termonet_banner()` |
| `src/tui/app/` | Конечный автомат TUI v2 (`mod.rs`, `types.rs`, `input.rs`, `registry/`, `wizard.rs`, `wallpaper.rs`, `mod_test.rs`) | `struct AppState`, `enum Step` (`Theme`, `Preview`, `Apps`, `Apply`), `enum ActiveModal`, `struct PalettePreviewSnapshot`, `enum WizardStep`, `handle_key()` |
| `src/tui/app/theme.rs` | Контролы `1. Тема`, live-preview пикеры `SourcePicker`/`VariantPicker` с откатом без потерь по `Esc`, ленивый перебор топ-5 seed-кандидатов | `visible_theme_rows()`, `open_source_picker()`, `open_variant_picker()`, `cycle_seed_candidate()` |
| `src/tui/app/settings_modal.rs` | Компактная модалка системных настроек (`s` / `F2`, 8 настроек `0..=7`, включая `TuiStyle` и праздничный режим) + 9-я строка (индекс 8) запуска мастера | `open_settings()`, `handle_settings_modal_key()`, `struct SettingsModalState` |
| `src/tui/views/mod.rs` | Реэкспорты представлений TUI v2 | `render_apply`, `render_header`, `render_active_modal`, `render_preview`, `render_apps`, `render_theme`, `render_wizard` |
| `src/tui/views/header.rs` | Адаптивная шапка с логотипом и 4 вкладками (`1. Тема`..`4. Применить`) | `render_header()` |
| `src/tui/views/theme.rs` | Шаг 1 (`1. Тема`): скруглённая карточка контролов + карточка активной палитры и полоса 16 ANSI (`< 76` кол. — вертикальный стек) | `render_theme()` |
| `src/tui/views/preview.rs` | Шаг 2 (`2. Предпросмотр`): мокап терминала/кода Rust/UI + аудит контраста WCAG 2.1 / таблица 16 ANSI (`Tab`) | `render_preview()` |
| `src/tui/views/programs.rs` | Шаг 3 (`3. Приложения`): чистый список локальных/установленных/реестровых программ + динамическая карточка деталей (`extra_targets`, `x` для хука) | `render_apps()` |
| `src/tui/views/apply.rs` | Шаг 4 (`4. Применить`): сводка активной темы (с вложенными `extra_targets`), подтверждение и статус | `render_apply()` |
| `src/tui/views/modals.rs` | Глобальный рендерер всех вариантов `ActiveModal` (`BorderType::Rounded`) поверх основных экранов и мастера | `render_active_modal()` |
| `src/tui/views/wizard/` | Пошаговый мастер первичной настройки (`mod.rs`, `intro.rs`, `environment.rs`, `programs.rs`, `finish.rs`) | `render_wizard()` |
| `src/i18n/mod.rs` | Диспетчер локализации и состояние активного языка процесса | `active_language()`, `set_active_language()`, `current()`, `get_translations(Language)`, `render_tpl()` |
| `src/i18n/locales/` | Корневой каталог и доменные подкаталоги (`cli/`, `errors/` с `filters.rs`, `cli.rs`, `template.rs`, `core.rs`, feature-gated `wallpaper.rs` и `registry.rs`, а также feature-gated `tui/` и `wizard/`) | `struct Translations`, `EN_TRANSLATIONS`, `RU_TRANSLATIONS` |

### 2.1 Feature-флаги Cargo и границы условной компиляции

Начиная с `v1.7.0` (расширено до 8 флагов с `video`), Termonet предоставляет 8 compile-time feature-флагов Cargo в `Cargo.toml` (все включены по умолчанию):

```toml
[features]
default = ["tui", "registry", "images", "video", "wallpaper", "wayland", "x11", "de"]
tui = ["dep:ratatui", "dep:crossterm"]
registry = ["dep:ureq", "dep:sha2"]
images = ["dep:image", "material-colors/quantize"]
video = ["images", "dep:matroska-demuxer", "dep:rust_h264", "dep:rusty_h265", "dep:rusty_vp9", "dep:rav1d"]
wallpaper = ["images"]
wayland = ["wallpaper"]
x11 = ["wallpaper"]
de = ["wallpaper"]
```

```mermaid
flowchart LR
    W["wayland"] --> WP["wallpaper"]
    X["x11"] --> WP
    D["de"] --> WP
    VD["video (`matroska-demuxer`, `rust_h264`, `rusty_h265`, `rusty_vp9`, `rav1d`)"] --> IM["images (`dep:image`, `material-colors/quantize`)"]
    WP --> IM
    T["tui (`dep:ratatui`, `dep:crossterm`)"]
    R["registry (`dep:ureq`, `dep:sha2`)"]
```

#### Границы условной компиляции по модулям:

| Подсистема | Условие компиляции | Поведение при отключении |
| :--- | :--- | :--- |
| **`core`** (`src/core/`) | `core::image`, `TermonetError::Image`, `extract_seed_candidates` и `GeneratedPalette::from_image_*` закрыты флагом `images`; `core::video` и `TermonetError::Video` — флагом `video` (`images`). `From<RgbColor> for ratatui::style::Color` — флагом `tui`. | Видеофайлы возвращают понятную ошибку `TermonetError::Config` с требованием `'video'`, если включён только `images`. `RgbColor`, `SchemeVariant`, `PaletteOptions`, `GeneratedPalette::from_seed_color_with_options()`, `presets`, `MaterialScheme` и `TerminalPalette` доступны всегда. |
| **`wallpaper`** (`src/wallpaper/`) | Весь модуль в `src/lib.rs` закрыт флагом `wallpaper`; `wayland/` — `wayland`; `de.rs` — `de`; `FehProvider`/`NitrogenProvider` — `x11`. | `get_wallpaper_monitors()` возвращает `disabled_backend_error()` с именем отсутствующего флага; `query_auto_monitors()` корректно сообщает об ошибке, если не включён ни один из `wayland`/`x11`/`de`. |
| **`registry`** (`src/registry/`) | Модуль в `src/lib.rs` открывается при `any(feature = "registry", feature = "tui")`; `client`, `RegistryService`, `sha256_hex` и CLI-команды реестра требуют `registry`. | Когда включён `tui` без `registry`, компилируются только `registry::types::{CatalogEntry, CatalogStatus}`, позволяя `AppState` отображать локальные программы без `ureq` и `sha2`. |
| **`tui`** (`src/tui/`) | Весь модуль в `src/lib.rs` закрыт флагом `tui`; внутри `tui` операции реестра привязаны к `registry`, декодирование картинок — к `images`, опрос демонов — к `wallpaper`. | Запуск `termonet` без `-a`/`--toggle-theme`/`--theme` возвращает `tui_disabled_error()` (`TermonetError::Config`). Внутри `tui` отключённые опции выводят локализованный статус вместо ошибки сборки. |
| **`cli`** (`src/cli/` и `src/main.rs`) | Компилируется всегда (`cli`, `config`, `template`, `i18n`, `error`). `--variant`, `--contrast`, `--preset`, `--list-presets`, `--save` и `--lang` компилируются безусловно. `resolve_configured_wallpaper()` и `-w/--wallpaper` требуют `images`; `--debug-wallpaper` — `wallpaper`; команды `--list-rules`/`--install`/`--remove-rule`/`--update-rules`/`--reset-rules`/`--sync-repos` — `registry`; `-i/--wizard` — `tui`. | `format_version_string()` выводит `termonet 2.5.0 (+tui +registry ...)` с префиксами `+`/`-`; `format_help_string()` скрывает отключённые разделы справки; вызов отключённой опции возвращает явную ошибку `TermonetError::Config` с именем флага. |

---

## 3. Основные жизненные циклы и потоки данных

### 3.1 Автономный CLI-конвейер (`--apply`, `--toggle-theme`, `--theme`, `--color`)

Автономный режим запускается через `termonet -a` (`--apply`), `--toggle-theme` или `--theme <dark|light>` (опционально с `-c/--color <HEX>` или `-w/--wallpaper <PATH>`). Он создан для скриптов автоматизации, горячих клавиш композиторов, юнитов `systemd` и хуков смены обоев в `swww`/`hyprpaper`.

```mermaid
flowchart TD
    A["termonet -a / --toggle-theme / --theme MODE [-c HEX] [-w PATH] [--force]"] --> B["Разбор CLI-флагов (parse_cli_args)"]
    B --> C["Загрузка конфигурации (AppConfig::load)"]
    C --> D{"Источник палитры?"}
    
    D -- "-c / --color" --> E["Парсинг HEX через RgbColor::from_hex"]
    D -- "--toggle-theme / --theme" --> F["Взять кэшированный last_seed_color если обои существуют"]
    D -- "Обои (-w или бэкенд)" --> G["Определить -w или опросить бэкенд"]
    
    F -- "Кэш пуст / устарел" --> G
    E & F & G --> H["Загрузить кэш (AppStateCache::load) и config_fingerprint"]
    
    H --> I{"Кэш актуален и нет --force?"}
    I -- Да --> J["Вывод 'Theme is already up to date' -> Exit 0"]
    I -- Нет --> K["Генерация GeneratedPalette (из HEX или картинки 128x128)"]
    
    K --> L["Загрузка правил программ (ProgramRule::load_all)"]
    L --> M["Цикл по активным программам: рендер, safe_write, бэкапы и маркеры"]
    M --> N{"Задан reload_cmd?"}
    N -- Да --> O["Запуск хука с перенаправлением stdio в null"]
    N -- Нет --> P["Следующая программа"]
    O --> P
    
    P --> Q{"Был --theme / --toggle-theme?"}
    Q -- Да --> R["Транзакционно сохранить config.toml"]
    Q -- Нет --> S["Обновить и сохранить state.toml"]
    R --> S
    S --> T["Вывод итога -> Exit 0"]
```

#### 4-категорийная матрица конфликтов флагов CLI (`src/cli/parser.rs`):
`parse_cli_args()` строго проверяет 4 категории конфликтов (поддерживая `--flag value`, `--flag=value` и отрицательные значения для `--contrast`):
- **Категория A (Автономные действия)**: `--list-rules`, `--sync-repos`, `--install`, `--remove-rule`, `--update-rules`/`--reset-rules`, `--debug-wallpaper` и `--list-presets` взаимоисключающи друг с другом и несовместимы с флагами запуска, палитры, движка цветов, `--save` и `--wizard`.
- **Категория B (Триггеры выполнения и `--save`)**: запрещает `--backup` + `--no-backup`, `--theme` + `--toggle-theme`, `-i/--wizard/--init` с `--apply`/`--theme`/`--toggle-theme`/`--save`, голый `--save` без сохраняемой настройки, а также config-only `--save` вместе с разовыми `-w`/`-c` (без `-a/--apply`).
- **Категория C (Источники палитры)**: `-w/--wallpaper` (или позиционный путь), `-c/--color` и `--preset` взаимоисключающи (допускается не более одного).
- **Категория D (Настройка движка vs именованный пресет)**: `--variant` и `--contrast` нельзя комбинировать с именованным `--preset` (для сброса пресета и возврата к динамической генерации используется `--preset none` / `off`).

#### Этапы конвейера:
1. **Предварительная проверка, config-only `--save` и изоляция `persisted_config`**: флаги разбираются строго, `~/.config/termonet/config.toml` читается один раз и валидируется через `AppConfig::validate()`. Если передан `--save` без `--apply`/`--toggle-theme`/`--theme`, `handle_config_only_save()` валидирует и сохраняет только указанные постоянные настройки (`scheme_variant`, `contrast_level`, `preset`, `create_backups`) и завершается без записи целевых конфигов. В режиме применения `run_cli_mode_with_options()` клонирует `persisted_config` отдельно от runtime-переопределений, поэтому разовые флаги CLI (`--variant`, `--contrast`, `--preset`, `--backup`/`--no-backup`) никогда не утекают в `config.toml` без явного `--save`.
2. **Определение режима темы и источника**:
   - `--theme <dark|light>` или `--toggle-theme` вычисляют целевой `is_dark` в памяти, не изменяя `config.toml` до окончания применения.
   - Активный `--preset <NAME>` (или сохранённый `config.preset`, если не перекрыт `-w`, `-c` или `--preset none`/`off`) разрешает двухрежимный `ResolvedPreset` через `resolve_preset_from()` вместе с детерминированным `fingerprint`.
   - `-c/--color <HEX>` валидирует HEX-цвет и полностью пропускает опрос демонов обоев.
   - `--toggle-theme` / `--theme` без `-w` берут `last_seed_color` из `state.toml` (если файл обоев еще существует или ранее применялся автономный цвет) либо разрешённый пресет, переключая тему за миллисекунды без повторного декодирования картинки.
   - В остальных случаях используется путь из `-w` или опрос активного `WallpaperBackend`.
3. **Защита от холостых запусков**: сверяет источник (`CacheSource::Wallpaper`, `CacheSource::Color` или `CacheSource::Preset`), `PaletteOptions` (`scheme_variant`, `contrast_milli`), целевой `is_dark` и `config_fingerprint` с `~/.local/state/termonet/state.toml`. При совпадении и отсутствии `--force` сохраняет `persisted_config` (если `--theme`, `--toggle-theme` или `--save` изменили постоянные поля) и завершает работу без декодирования и рендера правил.
4. **Генерация палитры**: либо берётся палитра из `ResolvedPreset`, либо генерируется напрямую из seed-цвета (`from_seed_color_with_options`), либо декодируется картинка с жёсткими лимитами (`16384x16384` / `256 MiB`), извлечением первого кадра (GIF/WebP), `thumbnail(128, 128)`, квантованием Celebi и расчётом Material You (CAM16) и 16 цветов ANSI с учётом активных `PaletteOptions`.
5. **Рендеринг, многофайловые цели и атомарная инъекция**:
   - Применяет **все** совпадающие правила из `config.enabled_programs` (собирая ошибки в `Vec`, а не обрывая цикл на первом сбое), один раз на пакет строит контекст `PaletteContextObject` (`is_dark`, `mode`, `active`, `dark`, `light`, `terminal`, `seed_color`) и подготавливает `PathSafetyContext`.
   - В `apply_from_templates_dir_in_batch()` сначала выполняет `validate()` и pre-flight проверку `PathSafetyContext::check_target_path()` для **всех** активных путей (основного `output_path`/`target_config`, `[[files]]` с подходящим `when` и `[[patches]]` с подходящим `when`) до записи любого файла.
   - Затем применяет опциональную основную цель (`safe_write()` + `inject_import_cow()` с `.original` при `create_backups = true`), записывает активные `[[files]]` (`WriteMode::Overwrite` или `CreateIfMissing`, внешний `template` или встроенный `content`) и выполняет активные `[[patches]]` (`PatchFormat::Ini`, JSON/JSONC-патчер `PatchFormat::Json` через `serde_json` с сохранением комментариев или `PatchFormat::MarkerBlock`).
6. **Запуск хуков**: классифицирует непустой `reload_cmd` через `classify_reload_cmd()` (глобально блокируя `HookTrustLevel::Red`) и запускает допустимые хуки в отдельной процесс-группе с таймаутом 2с и `Stdio::null()`.
7. **Транзакционное сохранение**: только при отсутствии ошибок во всех правилах сохраняются `persisted_config` в `config.toml` (если `--theme`, `--toggle-theme` или `--save` изменили настройки) и `state.toml` (`CacheSource`, `PaletteOptions`, `last_config_fingerprint`) под блокировкой `state.toml.lock`; при частичном сбое оба файла остаются нетронутыми.

---

### 3.2 Жизненный цикл интерактивного TUI v2 и конечный автомат

При запуске `termonet` без headless-флагов (`-a`, `--toggle-theme`, `--theme`) открывается интерактивный 4-вкладочный дашборд **TUI v2** на `ratatui` (скруглённые карточки `BorderType::Rounded`, вертикальный стек при ширине `< 76` колонок, глобальная 1-строчная панель статуса/уведомлений и width-budgeted футер под 80 колонок) и `crossterm`.

```mermaid
flowchart TD
    A["termonet (без headless-флагов)"] --> B["Инициализация TerminalGuard (Raw Mode, Alternate Screen)"]
    B --> C["Загрузка AppConfig, правил и стартовых seed-кандидатов"]
    C --> D{"Первый запуск или флаг -i?"}
    
    D -- Да --> E["Инициализация AppState в мастере первого запуска (is_wizard = true)"]
    D -- Нет --> F["Инициализация AppState в основном режиме (Step::Theme)"]
    
    E --> G["Главный цикл событий (run_tui)"]
    F --> G
    
    subgraph EventLoop ["Событийный цикл отрисовки"]
        G --> H["Опрос фонового mpsc-воркера и draw при needs_redraw"]
        H --> I{"Активен ли мастер?"}
        I -- Да --> J["render_wizard + глобальный render_active_modal"]
        I -- Нет --> K["render_header + опц. render_status_bar + Step::{Theme|Preview|Apps|Apply} + render_footer + глобальный render_active_modal"]
        
        J --> L["crossterm::event::poll(250ms idle / 80ms worker)"]
        K --> L
        
        L --> M{"Нажатие клавиши или Resize?"}
        M -- Нет --> G
        M -- Да --> N["AppState::handle_key(KeyEvent)"]
        
        N --> O{"ActiveModal или действие вкладки?"}
        O -- Модалка --> P["Live preview / откат (Esc) / сохранение (Enter) / Settings"]
        O -- Навигация --> Q["Смена Step::{Theme,Preview,Apps,Apply} или ThemeControlRow"]
        O -- Приложения --> R["Переключение (Space/Enter), хук (x), обновление (u), удаление (d)"]
        O -- Применение --> S["Рендер + Бэкап + Инъекция + Отвязанные хуки"]
        O -- Выход --> T["is_running = false"]
        
        P & Q & R & S --> G
    end
    
    T --> U["Drop TerminalGuard -> Восстановление терминала"]
    U --> V["Выход Ok(())"]
```

#### Структура конечного автомата (`AppState` и `ActiveModal`):
- **`current_step` (`Step`)**: 4 чистых рабочих пространства с переключением `←`/`→` (`h`/`l`) или прямым переходом `1`..`4`:
  - `Step::Theme (0)` (`src/tui/views/theme.rs` и `src/tui/app/theme.rs`): фокусируемая карточка контролов (`ThemeControlRow::{Mode, Source, Monitor, Seed, Variant, Contrast}` — `Monitor` появляется при мультимониторности, а `Seed`/`Variant`/`Contrast` скрываются при активном статическом пресете) + карточка активной палитры (8 базовых ролей MD3 и полоса 16 ANSI-свотчей; свотчи `Seed` отображаются в `Theme Controls`). При ширине `< 76` колонок карточки перестраиваются в вертикальный стек. Клавиша `r` запускает автоопределение обоев, а `Seed` поддерживает ленивое извлечение топ-5 кандидатов, если старый кэш содержал лишь 1 seed-цвет.
  - `Step::Preview (1)` (`src/tui/views/preview.rs`): живой макет терминала, подсветки кода Rust и UI-элементов в паре с аудитом контраста **WCAG 2.1** (точные соотношения `21.0:1`, `12.4:1` и бейджи `[AAA]`/`[AA]`/`[AA-L]`/`[LOW]`). Клавиша `Tab` переключает правую панель (`PreviewRightPane::{Contrast, AnsiTable}`) на полную таблицу 16 ANSI (HEX + RGB).
  - `Step::Apps (2)` (`src/tui/views/programs.rs`, заменяет прежние `Programs` + `Hooks`): чистый список установленных, локальных и доступных `[↓]` программ реестра + динамическая карточка деталей с основным путём, дополнительными целями Block A (`[[files]]`/`[[patches]]`) и статусом хука перезапуска. `Space`/`Enter` включает или устанавливает, `x` переключает хук выбранного приложения, `u` обновляет правила реестра, `d`/`Delete` удаляет пакеты реестра.
  - `Step::Apply (3)` (`src/tui/views/apply.rs`): сводка активной темы (источник, режим, вариант/контраст, список файлов с вложенными `extra_targets` и активные хуки). Нажатие `Enter` записывает палитры/импорты на диск, обновляет `state.toml` (включая `last_seed_candidates`) и запускает хуки в отвязанных фоновых потоках (`spawn_reload_hook_detached()`).
- **Глобальный стек модальных окон `ActiveModal` (`src/tui/views/modals.rs`)**: рендерится глобально поверх **и основных вкладок, и мастера первого запуска** (`views::render_active_modal(frame, total_area, &state)`):
  - `ActiveModal::SourcePicker(SourcePickerState)` и `ActiveModal::VariantPicker(VariantPickerState)`: при открытии снимают снимок `PalettePreviewSnapshot`. Навигация `↑`/`↓` (`k`/`j`) мгновенно обновляет превью интерфейса; `Enter` сохраняет выбор в `config.toml`; `Esc` восстанавливает `PalettePreviewSnapshot` **без единой записи на диск**.
  - `ActiveModal::ContrastInput(ContrastInputState)`: открывается из строки `Контраст` на вкладке `1. Тема` для ручного ввода значения в `[-1.0, 1.0]` с живой валидацией и откатом `PalettePreviewSnapshot` по `Esc`.
  - `ActiveModal::Settings(SettingsModalState)` (`s` / `F2`, `src/tui/app/settings_modal.rs`): компактная модалка недублируемых системных настроек (8 настроек с индексами `0..=7`: `Язык`, `Стиль TUI` (`Expressive`/`Classic`), `Шрифт шапки`, `Праздничный режим`, `Дисплейный сервер`, `Бэкенд обоев`, `Бэкапы`, `Автообновление правил`) + 9-я строка (индекс `8`: `Запустить мастер первичной настройки…`) для вызова полного мастера.
  - `ActiveModal::WallpaperInput(WallpaperInputState)`: ввод пути к обоям или HEX-цвета (`#385e72`, `0x...`, `abc`).
  - `ActiveModal::Confirm(ConfirmModalState)`: модалка подтверждения установки/обновления/удаления пакетов реестра (работает поверх `Step::Apps` и `WizardStep::Finish`; для жёлтых хуков фокус по умолчанию на «Отмена»).
  - `ActiveModal::Help` (`F1` / `?`): справочное окно всех горячих клавиш.
- **Глобальный хром (`src/tui/mod.rs`)**:
  - **1-строчная панель статуса / уведомлений (`render_status_bar`)**: динамически занимает 1 строку сразу под шапкой при наличии `status_message` или `registry_notice` (`●` статус, `✕` ошибка, `▲` уведомление реестра в стиле `Expressive`; `[ok]`, `[!]`, `⚠` в стиле `Classic`).
  - **Width-budgeted футер под 80 колонок (`render_footer`)**: приоритизированные контекстные подсказки клавиш, которые корректно отбрасывают второстепенные пункты на узких терминалах без переносов и обрезки.
- **`is_wizard` и `wizard_step` (мастер первого запуска)**: предназначен для первичной настройки (отсутствующий `config.toml`, флаг `-i`/`--wizard` или запуск из 9-й строки (индекс `8`) `Settings`): `WizardStep::{Language, Appearance, Environment (ServerAndBackend / Monitors), Programs, Finish}`.
- **`TerminalGuard` (RAII и panic-hook)**: `TerminalGuard::new()` устанавливает обработчик паник с флагом активности `TERMINAL_ACTIVE` (`AtomicBool`), а `Drop` вызывает `restore_terminal_best_effort()` при любом возврате ошибки или панике.
- **Единый контракт взаимодействия и персистентности TUI**:
  - **Немедленное сохранение (`save_config_target()`)**: `Mode` и `Contrast` на вкладке `1. Тема`, подтверждённый выбор в `SourcePicker`/`VariantPicker`/`ContrastInput`, ручной ввод пути к файлу обоев, автоопределение обоев по `r`, все 8 строк настроек (`0..=7`) в `SettingsModal`, а также коммиты установки/удаления из реестра сразу сохраняются в `config.toml`.
  - **Сохранение при применении (`4. Применить`, `apply_theme()`)**: переключение монитора (`primary_monitor`) и включение/отключение программ на `3. Приложения` (`enabled_programs`) записываются в `config.toml` при применении темы.
  - **Только в памяти текущей сессии**: переключение хука перезапуска на `3. Приложения` (`x`, `ProgramItem::hook_enabled`) действует только для текущего применения и не изменяет `config.toml`.
  - **Откат live-preview без потерь**: открытие `SourcePicker` или `VariantPicker` сохраняет состояние палитры/источника/сессии в `PalettePreviewSnapshot`; `Esc` восстанавливает все поля без записи на диск.
  - **Изоляция сессионных переопределений CLI**: превью-флаги CLI (`--variant`, `--contrast`, `--preset`, `--no-backup`) хранятся в сессионных полях (`active_preset`, `active_preset_hash`, `session_scheme_variant`, `session_contrast_level`, `session_create_backups`) и читаются через `effective_palette_options()` и `effective_create_backups()`. Явное подтверждение нового значения в TUI очищает соответствующий сессионный оверрайд и сохраняет выбор пользователя в `config.toml`.
  - **Graceful fallback пресета и сохранение в мастере**: при старте TUI (`init_tui_palette_state`) битый или отсутствующий `config.preset` выставляет `status_is_error = true` и откатывается к обоям/палитре по умолчанию (тогда как CLI `--preset <NAME>` завершается с `Err`). В `complete_wizard_save()` изменение настроек, не затрагивающих обои, сохраняет `config.preset` и `palette`, а смена бэкенда обоев или ручного пути сбрасывает пресет и перезагружает обои.

---

### 3.3 Параллельное автоопределение обоев и приоритет окружения

При `wallpaper_backend = "auto"` (значение по умолчанию) Termonet использует **параллельные потоки** (`std::thread::scope`) и **контекстную приоритизацию по активной сессии** (`src/wallpaper/mod.rs`):

```mermaid
flowchart TD
    A["query_auto_monitors()"] --> B["Определение сессии (XDG_CURRENT_DESKTOP, HYPRLAND_INSTANCE_SIGNATURE, SWAYSOCK)"]
    
    B --> Par["std::thread::scope параллельный запуск"]
    
    subgraph ParallelWorkers ["Параллельные потоки опроса"]
        Par --> W1["Поток 1: awww / swww query"]
        Par --> W2["Поток 2: hyprpaper сокет IPC"]
        Par --> W3["Поток 3: единый скан /proc для swaybg + mpvpaper"]
        Par --> W4["Поток 4: wpaperctl CLI и симлинки"]
        Par --> W5["Поток 5: GNOME gsettings (если GNOME)"]
        Par --> W6["Поток 6: KDE Plasma appletsrc (если KDE)"]
    end
    
    W1 & W2 & W3 & W4 & W5 & W6 --> Join["Сбор результатов потоков"]
    
    Join --> Prio{"Приоритет под текущую сессию"}
    
    Prio -- "GNOME" --> O_Gnome["Порядок: gnome -> awww -> hypr -> swaybg -> wpaperd -> mpvpaper -> kde"]
    Prio -- "KDE" --> O_Kde["Порядок: kde -> awww -> hypr -> swaybg -> wpaperd -> mpvpaper -> gnome"]
    Prio -- "Hyprland" --> O_Hypr["Порядок: awww -> hypr -> swaybg -> wpaperd -> mpvpaper"]
    Prio -- "Sway" --> O_Sway["Порядок: awww -> swaybg -> wpaperd -> hypr -> mpvpaper"]
    Prio -- "Прочее" --> O_Gen["Порядок: awww -> hypr -> swaybg -> wpaperd -> mpvpaper -> gnome -> kde"]
    
    O_Gnome & O_Kde & O_Hypr & O_Sway & O_Gen --> Eval{"Первый валидный кандидат с файлом на диске?"}
    
    Eval -- Найден --> Res["Вернуть MonitorWallpapers"]
    Eval -- Нет --> X11["Откат к X11: feh -> nitrogen"]
    
    X11 -- Найден --> Res
    X11 -- Нет --> Err["TermonetError::WallpaperNotFound"]
```

---

### 3.4 Квантование Material Design 3 и генерация палитры

Конвейер генерации преобразует растровое изображение (или HEX-цвет) в согласованные светлую/темную схемы Material Design 3 и 16-цветную ANSI-палитру:

```mermaid
flowchart LR
    Img["Растр (PNG/JPG/GIF/WebP)"] --> Dec["ImageReader::open & guess_format"]
    Dec --> Frame["Извлечение 1-го кадра (если анимация)"]
    Frame --> Scale["thumbnail(128, 128)"]
    Vid["Видео (MP4/MKV/WebM/MOV/M4V)"] --> Demux["Потоковый демукс MP4/MKV + H.264/HEVC/VP9/AV1"]
    Demux --> Yuv["Прямой YUV-даунсемплинг (<= 256, без 4K RGB)"]
    Yuv --> Scale
    Scale --> Pix["to_material_pixels (RGB-срезы)"]
    Pix --> Quant["QuantizerCelebi::quantize"]
    Quant --> Score["Score::score (отбор доминантного цвета)"]
    Score --> Seed["RgbColor seed_color"]
    
    Seed --> Theme["ThemeBuilder::with_source(seed).variant(options.variant)"]
    Theme --> MLight["Светлая схема (19 ролей MD3)"]
    Theme --> MDark["Темная схема (19 ролей MD3)"]
    
    Seed --> HCT["Тональное отображение в HCT"]
    HCT --> TermDark["Темная ANSI 16 палитра"]
    HCT --> TermLight["Светлая ANSI 16 палитра"]
    
    MLight & MDark & TermDark & TermLight & Seed --> Pack["GeneratedPalette"]
```

Декодирование видео соблюдает жёсткие границы безопасности для всех кодеков (заглушенный логгер `rav1d` + `frame_size_limit`, zero-copy чтение плоскостей HEVC, проверка размеров H.264 SPS и изоляция `rusty_vp9` через `catch_unwind`).

#### Роли палитры (`MaterialScheme`):
Структура `MaterialScheme` содержит ровно **19 семантических ролей**:
- **Primary**: `primary`, `on_primary`, `primary_container`, `on_primary_container`.
- **Secondary**: `secondary`, `on_secondary`, `secondary_container`, `on_secondary_container`.
- **Tertiary**: `tertiary`, `on_tertiary`.
- **Error**: `error`, `on_error`.
- **Surface и Background**: `surface`, `on_surface`, `surface_variant`, `on_surface_variant`, `background`, `on_background`.
- **Outline**: `outline`.
- **Терминальная палитра 16 ANSI (`TerminalPalette`)**: строится по тональным срезам HCT с учетом читаемости на темном и светлом фонах (цвета `color0..color15`, а также `background`, `foreground`, `cursor`).

#### Параметры движка (`SchemeVariant` и `PaletteOptions` в `src/core/palette.rs`):
- **`SchemeVariant`**: поддерживает все 9 одноисточниковых алгоритмов Material 3 (`Content` *(по умолчанию)*, `TonalSpot`, `Vibrant`, `Expressive`, `Fidelity`, `Monochrome`, `Neutral`, `Rainbow`, `FruitSalad`) с регистронезависимым парсингом и алиасами `tonal_spot`/`fruit_salad`.
- **`PaletteOptions`**: объединяет `(variant: SchemeVariant, contrast_level: f64)`; `validate_contrast()` проверяет конечность и диапазон `-1.0..=1.0`, нормализует `-0.0` в `0.0`, а `contrast_milli()` (`i32`) обеспечивает детерминированное сравнение кэша.
- **Побайтовая совместимость при `(Content, 0.0)`**: `from_seed_color_with_options()` не вызывает `.contrast_level()` на `ThemeBuilder` при `contrast == 0.0`, сохраняя точные дефолтные роли `material-colors`.
- **Гармонизация ANSI 16, профиль хромы и нижний порог контраста (`src/core/palette.rs`)**:
  - `ansi_chroma_profile(variant, seed_chroma)` масштабирует хрому под вариант схемы (`Monochrome`: `0.0`; `Neutral`: `8.0..=18.0`; `Content`/`TonalSpot`: `24.0..=44.0`; `Fidelity`: `22.0..=52.0`; `Vibrant`/`Expressive`/`Rainbow`/`FruitSalad`: `36.0..=62.0`).
  - `harmonize_ansi_hues(seed_hue, variant)` мягко сдвигает 6 базовых семантических оттенков (`[24.0, 142.0, 92.0, 258.0, 316.0, 200.0]`) к `seed_hue`, гарантируя минимальный угловой зазор `MIN_HUE_GAP = 32.0` градуса между соседями.
  - `hct_with_contrast_floor()` бинарным поиском подбирает тон HCT (вверх на тёмном фоне, вниз на светлом) до выполнения `target_ansi_contrast(contrast)` (`4.5..=7.0` при `contrast >= 0.0`, `3.0..=4.5` при `contrast < 0.0`, `+0.5 <= 7.5` для ярких слотов, `comment_floor` = `3.0 + contrast * 1.5` / `2.4`).
  - На светлой теме яркие слоты намеренно делаются глубже обычных (`normal_tone_light = (41.0 - contrast * 13.0).clamp(22.0, 54.0)`, `bright_tone_light = (normal_tone_light - 6.0).clamp(16.0, 48.0)`), чтобы они не выцветали на светлом фоне.
- **Топ-5 seed-кандидатов обоев (`extract_seed_candidates` и `from_image_path_with_candidates`)**: под `#[cfg(feature = "images")]` метод `GeneratedPalette::extract_seed_candidates()` запускает `QuantizerCelebi::quantize` + `Score::score(..., Some(5), ...)` и возвращает до 5 уникальных кандидатов `MaterialRgb` с гарантией, что индекс `0` совпадает с `extract_best_seed()` (приоритет первого яркого кандидата с `HCT chroma >= 25.0`). `from_image_path_with_candidates()` декодирует изображение за один проход и возвращает `(GeneratedPalette, Vec<RgbColor>)` для перебора в TUI v2 и кэширования в `state.toml`.
- **Безусловная математика контраста WCAG 2.1 (`src/core/color.rs`)**: компилируется всегда (включая `--no-default-features`). `RgbColor::relative_luminance()` использует 256-элементную `LazyLock`-таблицу линеаризации sRGB, а `contrast_ratio()` / `wcag_level()` / `WcagLevel::from_ratio()` вычисляют оценку W3C WCAG 2.1 за один проход, возвращая `WcagLevel::{Aaa (>= 7.0), Aa (>= 4.5), AaLarge (>= 3.0), Fail (< 3.0)}` и компактные бейджи (`AAA`, `AA`, `AA-L`, `LOW`).

#### Встроенные и локальные двухрежимные пресеты (`src/core/presets.rs`):
- **13 встроенных двухрежимных пресетов**: `catppuccin` (Mocha/Latte; алиасы `catppuccin-mocha`, `catppuccin-latte`, `mocha`, `latte`), `dracula` (Dracula/Alucard; `dracula-dark`, `alucard`), `everforest` (Dark/Light Medium; `everforest-dark`, `everforest-light`), `gruvbox` (Dark/Light Medium; `gruvbox-dark`, `gruvbox-light`), `kanagawa` (Wave/Lotus; `kanagawa-wave`, `kanagawa-lotus`), `midnight-spark` (New Year Midnight/Champagne; `midnight_spark`, `champagne`, `nye`), `nord` (Polar Night/Snow Storm; `nord-dark`, `nord-light`), `one-dark` (One Dark/One Light; `onedark`, `one_dark`, `one-light`), `rose-pine` (Main/Dawn; `rosepine`, `rose_pine`, `rose-pine-dawn`), `solarized` (Dark/Light; `solarized-dark`, `solarized-light`), `spruce-gold` (New Year Evergreen/Frosty Pine; `spruce`, `spruce_gold`, `evergreen-gold`, `new-year`), `tokyo-night` (Night/Day; `tokyonight`, `tokyo_night`, `tokyo-night-day`) и `winter-frost` (New Year Polar Frost/Snow Crystal; `frost`, `winter_frost`, `winter-frost-dark`, `winter-frost-light`). Каждый задаёт полные `dark`, `light`, `terminal` и `terminal_light` с корректной тонировкой контейнеров Material 3 и контрастом ANSI. Праздничные пресеты доступны круглый год и автоматически поднимаются в верхнюю секцию `SourcePicker`, когда активен соответствующий `HolidayId` (`src/core/holiday.rs`).
- **Локальный TOML-загрузчик с частичным переопределением**: сканирует `~/.config/termonet/presets/*.toml` (`AppPaths::presets_dir()`) со схемой `version = 1` и `#[serde(deny_unknown_fields)]`. Строит базовую `GeneratedPalette` от `seed` (с опциональными `variant`/`contrast`), затем накатывает опциональные секции `[dark]`, `[light]`, `[terminal]` и `[terminal_light]` (синхронизируя `background`/`foreground`/`cursor` терминала при переопределении ролей схемы). Локальный файл перекрывает встроенный пресет с тем же каноническим ID. Однопроходный `list_resolved_presets_from()` читает и разрешает все пресеты за один раз, чтобы открытие `SourcePicker` не парсило локальные TOML-файлы повторно.
- **Валидация и content-фингерпринтинг**: `validate_preset_name()` нормализует ASCII lowercase, ограничивает длину 64 символами, резервирует `"none"`/`"off"` для сброса и отклоняет path traversal (`/`, `\`, `..`) и символы вне `[a-z0-9_-]`. Отпечатки кэша формируются как `"builtin:<id>:v2"` для встроенных и через 64-битный FNV-1a от сырых байтов файла (`"local:<id>:<fnv1a:016x>"`) для локальных, так что любая правка файла мгновенно инвалидирует `state.toml`.

---

### 3.5 Рендеринг шаблонов, эталонные бэкапы и инъекция маркеров

Termonet исключает повреждение конфигов благодаря pre-flight проверке границ путей, ленивому контексту MiniJinja (`PaletteContextObject` с полями `is_dark` и `mode` наряду с `active`, `theme`, `dark`, `light`, `terminal`, `terminal_dark`, `terminal_light` и `seed_color`), атомарной записи и структурному патчингу:

```mermaid
flowchart TD
    Rule["ProgramRule (основная цель, [[files]], [[patches]])"] --> PreFlight["validate() + pre-flight PathSafetyContext для всех активных путей"]
    PreFlight --> Primary{"Есть основной template + output_path?"}
    Primary -- Да --> WriteOut["Рендер MiniJinja (is_dark/mode) -> safe_write(output_path) + inject_target_import"]
    Primary -- Нет --> FilesLoop
    WriteOut --> FilesLoop["Цикл по [[files]], где when.matches(is_dark)"]
    FilesLoop --> FileWrite["WriteMode::Overwrite | CreateIfMissing -> рендер template/content -> safe_write + импорт"]
    FileWrite --> PatchesLoop["Цикл по [[patches]], где when.matches(is_dark)"]
    PatchesLoop --> PatchFmt{"Формат PatchFormat?"}
    PatchFmt -- "ini" --> Ini["patch_ini: сохранение комментариев/пробелов, .original, safe_write"]
    PatchFmt -- "json" --> Json["patch_json: strip JSONC + проверка serde_json, deep-merge TextEdit, .original"]
    PatchFmt -- "marker_block" --> Marker["patch_marker: CommentStyle::begin/end_marker_for, защита #!, .original"]
    Ini & Json & Marker --> Done["Готово"]
```

#### Конвейер многофайловых целей и структурных патчей (`src/template/rules/`):
- **Pre-flight безопасность (`PathSafetyContext`)**: `apply_from_templates_dir_in_batch()` один раз на пакет канонизирует `$HOME` и `templates_dir`, затем проверяет все активные пути (основной, `[[files]]`, `[[patches]]`) ещё до изменения первого файла на диске.
- **Дополнительные файлы (`[[files]]`)**: каждый `RuleFileTarget` рендерит внешний `template` или встроенный `content`, фильтруется по `ThemeCondition` (`always`, `dark`, `light`) и режиму `WriteMode` (`overwrite` или `create_if_missing`, где через `symlink_metadata()` пропускаются уже существующие файлы), с опциональной инъекцией `import_line` в `target_config`.
- **INI-патчер (`patch_ini.rs`)**: построчно обновляет ключи в опциональной секции `[section]` (`[patches.set]`), сохраняя комментарии, пустые строки, посторонние ключи, пробелы вокруг `=` и переводы строк (`\r\n`/`\n`). Создаёт недостающие секции/ключи, учитывает `create_if_missing`, делает `<file>.original` при `create_backups = true` и пропускает `safe_write()`, если вернулся `Cow::Borrowed`.
- **JSON / JSONC-патчер (`patch_json.rs`)**: валидирует структуру через `strip_jsonc_to_json()` (`//`, `/* ... */`, висячие запятые) и `serde_json`, рендерит строковые значения через MiniJinja, трактует все ключи как буквальные JSON-ключи (без разбиения по точкам) и рекурсивно глубоко сливает (deep-merge) вложенные TOML-таблицы (`toml::Value::Table`) во вложенные JSON-объекты, применяя точечные замены байтовых диапазонов `TextEdit` прямо к исходному тексту — сохраняя комментарии, порядок ключей и отступы при создании `.original` до первой правки.
- **Патчер блоков маркеров (`patch_marker.rs`)**: оборачивает отрендеренный многострочный `template` или `content` в `CommentStyle::begin_marker_for(label)` / `end_marker_for(label)` (`marker_id` по умолчанию `"termonet colors"`, допустимы `[a-zA-Z0-9 _-]` длиной 1..=48 символов). Сохраняет шебанг `#!` на первой строке при `ImportPosition::Top`, создаёт `.original` и пропускает запись при совпадении байтов.

---

## 4. Подсистема обнаружения обоев и мультимониторности

### 4.1 Контракт трейта `WallpaperProvider`

Все интеграции менеджеров обоев реализуют трейт `WallpaperProvider` (`src/wallpaper/provider/mod.rs`):

```rust
pub trait WallpaperProvider: Send + Sync {
    /// Уникальный идентификатор провайдера (напр. "awww", "hyprpaper", "gnome", "kde").
    fn id(&self) -> &'static str;

    /// Отображаемое имя для TUI и диагностики.
    fn display_name(&self) -> &'static str;

    /// Быстрая неблокирующая проверка наличия бинарника, сокета или конфига.
    fn is_available(&self) -> bool;

    /// Опрос провайдера и возврат карты мониторов с валидированными путями.
    fn query(&self) -> Result<MonitorWallpapers>;

    /// Подробный диагностический опрос для флага `--debug-wallpaper`.
    fn query_diagnostic(&self) -> ProviderDiagnostic;
}
```

Реестр всех зарегистрированных провайдеров доступен через `all_providers() -> Vec<Box<dyn WallpaperProvider>>`. `get_wallpaper_monitors()` маршрутизирует все бэкенды через единый путь `provider::*Provider.query()`, а `awww`, `hyprpaper`, `wpaperd` и `gnome` используют общие `query_*_detailed()` с возвратом `DetailedQueryResult`, чтобы `query()` и `query_diagnostic()` выполняли идентичную валидацию (`retain_existing`). `mpvpaper` и X11 (`feh`/`nitrogen`) переиспользуют общий `tokenize_shell_words()` из `src/wallpaper/path.rs`, а `awww` определяет сокет через `runtime_dir_or_fallback()`.

---

### 4.2 Реализации бэкендов и механизмы опроса

1. **`awww` / `swww` (`src/wallpaper/wayland/mod.rs`)**:
   - Опрашивает `awww query --all` (чтобы захватить и кастомные неймспейсы), затем `swww query`, а при необходимости проверяет кэш-файлы в `$XDG_CACHE_HOME/awww` и `$XDG_CACHE_HOME/swww` при наличии сокета в `$XDG_RUNTIME_DIR`.
   - Отбрасывает заливки цветом (`color: 000000`), отдает приоритет дефолтному неймспейсу (`: DP-1:`), очищает фильтры вроде `crop:center Lanczos3`.
2. **`hyprpaper` (`src/wallpaper/wayland/mod.rs`)**:
   - Прямой UNIX-сокет `$XDG_RUNTIME_DIR/hypr/$HYPRLAND_INSTANCE_SIGNATURE/.hyprpaper.sock` с таймаутами чтения/записи **150 мс** (`listactive\n`, и дочитка многомониторных строк с коротким таймаутом **25 мс** после первого `\n`), откат на CLI `hyprctl hyprpaper listactive`, затем парсинг `$XDG_CONFIG_HOME/hypr/hyprpaper.conf` (поддерживает и старый строчный синтаксис `wallpaper = ...`, и новый блочный `wallpaper { monitor = ... path = ... }`).
3. **`swaybg` и `mpvpaper` — единый скан `/proc` (`src/wallpaper/wayland/mod.rs`)**:
   - В режиме `auto` функция `query_swaybg_and_mpvpaper()` проходит по `/proc/[0-9]*/` за один проход (проверка UID + `/proc/<pid>/comm`), одновременно собирая кандидатов для `swaybg` и `mpvpaper` без повторного обхода `/proc`.
   - `swaybg`: извлекает пары `-o`/`--output` и `-i`/`--image` из `cmdline` (с учетом разделителей `\0` и нескольких запущенных процессов).
4. **`wpaperd` (`src/wallpaper/wayland/mod.rs`)**:
   - Запускает `wpaperctl all-wallpapers`, при откате читает симлинки из `$XDG_STATE_HOME/wpaperd/wallpapers` (`~/.local/state/wpaperd/wallpapers`) и `~/.cache/wpaperd`.
5. **`mpvpaper` (`src/wallpaper/wayland/mpvpaper.rs`)**:
   - Сканирует `/proc/[0-9]*/` (совпадение UID + fast-path по `/proc/<pid>/comm`, сортировка PID по возрастанию), парсит `cmdline` по правилам перестановки GNU `getopt_long` (`hdvfpsa:n:l:o:Z:` и длинные флаги в любом месте до `--`), раскрывает `*` / `ALL` / `all` и мультимониторные списки, разрешает относительные/`~` пути через `/proc/<pid>/cwd`.
   - Запрашивает `input-ipc-server` (из `-o` / `--mpv-options`) по JSON-IPC с `request_id: 1` (бюджет `150 мс` / `64 КиБ`, пропуск асинхронных `{"event":...}`), а для директорий и плейлистов (`.m3u`/`.m3u8`/`.pls`) сканирует `/proc/<pid>/fd` в порядке убывания дескрипторов (лимит `4096`). Отклоняет сетевые/виртуальные URI (`https://`, `ytdl://`, `-`).
6. **GNOME (`src/wallpaper/de.rs`)**:
   - `query_gnome_detailed()` параллельно в 2 потоках выполняет `gsettings list-recursively org.gnome.desktop.background` и запрос `color-scheme`, поэтому `query()` и `query_diagnostic()` используют единый быстрый путь.
7. **KDE Plasma (`src/wallpaper/de.rs`)**:
   - Использует общий список `kde_config_candidates()` (`$XDG_CONFIG_HOME/plasma-org.kde.plasma.desktop-appletsrc` и `~/.config/...`) в `KdeProvider::is_available()` и `query_kde()`, парсит секции через построчный автомат (`parse_kde_containments`), фильтруя панели и отключенные экраны (`lastScreen=-1`).
   - Если путь указывает на директорию пакета темы KDE, `resolve_kde_theme_package()` выбирает светлый/темный каталог (`contents/images/` или `contents/images_dark/`) и изображение максимального разрешения.
8. **X11 (`feh` и `nitrogen`) (`src/wallpaper/provider/mod.rs`)**:
   - `feh`: shell-парсинг `~/.fehbg` с поддержкой кавычек, пробелов и комментариев.
   - `nitrogen`: парсинг `$XDG_CONFIG_HOME/nitrogen/bg-saved.cfg` (или `~/.config/nitrogen/bg-saved.cfg`).

---

### 4.3 Арбитраж мониторов и дедупликация

Мультимониторное состояние инкапсулировано в `MonitorWallpapers` (`src/wallpaper/monitor.rs`):

```mermaid
flowchart TD
    A["MonitorWallpapers с N выходами"] --> B{"На всех мониторах одинаковый путь?"}
    B -- Да --> C["Вернуть общий PathBuf"]
    B -- Нет --> D{"В config.toml задан primary_monitor?"}
    
    D -- Да --> E{"outputs.get(primary_monitor) найден?"}
    E -- Да --> F["Вернуть PathBuf главного монитора"]
    E -- Нет --> G["Проверить ключ 'default'"]
    D -- Нет --> G
    
    G --> H{"outputs.get('default') найден?"}
    H -- Да --> I["Вернуть PathBuf по ключу 'default'"]
    H -- Нет --> J["Детерминированный откат: сортировка ключей по алфавиту -> первый экран"]
```

- `has_divergent_wallpapers()` возвращает `true` только если активно >1 монитора и пути на них различаются.
- При расхождении путей в мастере автоматически появляется шаг 3.1 (`EnvSubStep::Monitors`), а в основном TUI на шаге `1. Тема` в карточке `Theme Controls` появляется строка `Monitor` с переключением (`Tab` / `m`).

---

### 4.4 Конвейер санитизации и валидации путей

Все кандидаты из демонов и пользовательского ввода проходят 8 шагов очистки в `src/wallpaper/path.rs`:
1. Удаление пробелов и внешних кавычек (`'...'`, `"..."`).
2. Удаление префикса `file://` (включая `file://localhost/`).
3. Срез служебных тегов в конце строки вроде `(scale: 1.0)`, `(mode: fill)` (при сохранении скобок в реальных именах файлов вроде `wall (1).png`).
4. Percent-декодирование (`%20`, UTF-8 кириллица и др.).
5. Срез флагов обрезки/масштабирования (`crop:center Lanczos3 /path` -> `/path`).
6. Отбрасывание заливок цветом (`color: 000000`, `#1a2b3c`, `0x...`).
7. Раскрытие переменных окружения (`$HOME`, `${HOME}`) и тильды (`~`).
8. Проверка физического существования обычного файла на диске (`path.exists() && path.is_file()`).

---

### 4.5 Фреймворк диагностики (`--debug-wallpaper`)

Команда `termonet --debug-wallpaper` вызывает `run_all_diagnostics()` и печатает сырые ответы каждого провайдера со статусами `[OK] ACTIVE & DETECTED`, `[WAIT] AVAILABLE (Daemon/binary present, no active wallpaper)` и `[OFF] NOT FOUND / INACTIVE`, ошибки и итоговую карту мониторов для быстрой отладки проблем на системах пользователей.

---

## 5. Архитектура конфигурации и хранения состояния

### 5.1 Управление путями XDG (`AppPaths`)

| Назначение | Стандартный путь | Описание |
| :--- | :--- | :--- |
| **Директория конфигов** | `~/.config/termonet/` | Базовый каталог (`$XDG_CONFIG_HOME/termonet`) |
| **Файл конфигурации** | `~/.config/termonet/config.toml` | Основные настройки пользователя (Schema v7) |
| **Пресеты** | `~/.config/termonet/presets/` | Локальные двухрежимные TOML-пресеты (`AppPaths::presets_dir()`) |
| **Репозитории** | `~/.config/termonet/repos/` | Источники шаблонов (`official.toml` + свои `*.toml`) |
| **Шаблоны** | `~/.config/termonet/templates/` | Установленные и свои шаблоны MiniJinja (`*.tmpl`) |
| **Правила** | `~/.config/termonet/rules/` | Установленные и свои правила программ (`*.toml`) |
| **Директория состояния** | `~/.local/state/termonet/` | Каталог рантайм-состояния (`$XDG_STATE_HOME/termonet`) |
| **Кэш реестра** | `~/.local/state/termonet/registry_cache/` | Кэшированные индексы `registry.toml` репозиториев |
| **Установленные пакеты** | `~/.local/state/termonet/installed.toml` | Учёт установленных из реестра правил, версий, репо и SHA-256 |
| **Файл кэша состояния** | `~/.local/state/termonet/state.toml` | Кэш обоев, seed-цвета, темы, отпечатка правил и `last_registry_sync_at` |

---

### 5.2 Версионирование схемы конфигурации и миграции

Конфигурация в `src/config/settings/mod.rs` (генерация TOML — в `toml.rs`) использует схему версии `CONFIG_SCHEMA_VERSION = 7`:
* `AppConfig` хранит поля: `language`, `tui_theme`, `tui_style` (`"expressive"` по умолчанию | `"classic"`), `font_mode`, `holiday_mode` (`"auto"` по умолчанию, `"off"`, `"new-year"`; переопределяется переменной `TERMONET_HOLIDAY`), `display_server`, `wallpaper_backend`, `primary_monitor`, `enabled_programs` (по умолчанию `[]`), `manual_wallpaper_path`, `create_backups`, `auto_update_rules` (по умолчанию `true`, раз в 7 дней), `scheme_variant` (по умолчанию `Content`), `contrast_level` (`-1.0..=1.0`, по умолчанию `0.0`) и `preset` (`Option<String>`, по умолчанию `None`).
* `AppConfig::validate()` при загрузке проверяет `contrast_level` в `[-1.0, 1.0]` (нормализуя `-0.0` в `0.0`) и валидирует/нормализует `preset` (пустая строка или `"none"`/`"off"` -> `None`; некорректные/traversal ID отклоняются через `TermonetError::Config`).
* Устаревшие автогенерированные конфиги (`Schema Version: N` при `N < 7`, включая миграцию v1..v6 -> v7) автоматически обновляются до Schema v7 с сохранением существующих настроек и `enabled_programs` (подставляя `tui_style = "expressive"` и `holiday_mode = "auto"`).
* Все строковые значения в `to_commented_toml()` экранируются через `toml::Value::String(...).to_string()`, исключая поломку TOML при кавычках или обратных слешах в путях.
* Минимальные пользовательские конфиги без автогенерированного заголовка `Termonet Configuration` не перезаписываются принудительно (`needs_migration()` возвращает `false`).
* **Инвариант стабильности схемы при разных feature-флагах**: `AppConfig` и все перечисления (`Language`, `TuiTheme`, `TuiStyle`, `FontMode`, `HolidayMode`, `DisplayServer`, `WallpaperBackend`, `SchemeVariant`) компилируются **безусловно** независимо от флагов Cargo. Любой `config.toml` (например, с `wallpaper_backend = "swww"`, `"kde"` или `"feh"`) обязан корректно парситься и сохраняться даже при `--no-default-features`. Фильтрация на этапе компиляции происходит только в `DisplayServer::supported_backends(&self)` через `cfg!(feature = ...)` (для UI/мастера) и в `is_system_dark()` (опрос `gsettings`/`dbus-send` только под `#[cfg(all(feature = "de", target_os = "linux"))]`, иначе возвращается `true`).

---

### 5.3 Инвалидация кэша и состояния (`state.toml`)

`AppStateCache` (`src/config/state.rs`) хранит:
* `last_wallpaper_path` и `last_wallpaper_hash` (`len:mtime_nanos:ino`),
* `last_seed_color`,
* `last_is_dark`,
* `last_config_fingerprint` (детерминированный хэш от отсортированного списка `enabled_programs`, версий/содержимого правил и шаблонов),
* `last_scheme_variant` и `last_contrast_level` (для динамических источников `CacheSource::Wallpaper` и `CacheSource::Color`),
* `last_seed_candidates` (до 5 HEX-кандидатов, возвращаемых через `cached_seed_candidates()` для мгновенного старта TUI v2 без повторного декодирования обоев),
* `last_preset` и `last_preset_fingerprint` (для `CacheSource::Preset { name, fingerprint }`: `"builtin:<id>:v2"` или `"local:<id>:<fnv1a>"`).

Если изменились источник (обои / HEX-цвет / пресет или содержимое локального TOML-пресета), `scheme_variant`, `contrast_level` (сравнение в милли-единицах), режим темы или набор программ/шаблонов — `is_up_to_date_with_options()` возвращает `false`. Флаг `-f` / `--force` принудительно обходит проверку кэша.

---

## 6. Ключевые инварианты и контракты безопасности

Любое изменение в коде Termonet обязано соблюдать 8 базовых инвариантов:

1. **Zero-Panic в рабочем коде**: в production-коде запрещены `.unwrap()`, `.expect()`, `panic!()`, `todo!()`, `unimplemented!()`. Все ошибки пробрасываются через `crate::error::Result<T>` и `TermonetError`. В `[profile.release]` используется `panic = "unwind"`, чтобы `std::panic::catch_unwind` безопасно изолировал возможные паники стороннего декодера `rusty_vp9` на повреждённых видеопотоках.
2. **Неизменяемость эталонного бэкапа (`.original`)**: при `create_backups = true` файл `<name>.original` создается строго один раз при первой модификации `target_config` и никогда не перезаписывается.
3. **Изоляция блоков маркеров**: содержимое вне `# >>> termonet colors >>> ... # <<< termonet colors <<<` (и аналогов для CSS/JS/Lua) никогда не изменяется и не удаляется.
4. **Безопасная атомарная запись (`safe_write`) и политика путей**: `atomic_write_bytes()` создает временный файл эксклюзивно (`O_EXCL`), выставляет права до записи, вызывает `sync_all()` + атомарный `rename()` и очищает временный файл через RAII-гард; `ensure_master_backup()` использует атомарный временный файл `O_CREAT | O_EXCL` + `hard_link`/`rename` без TOCTOU-гонки, а файловые блокировки сведены в общий `acquire_advisory_lock_with_timeout()` (`src/template/backup.rs`). `safe_write()` разрешает симлинки через `symlink_metadata()` + `canonicalize()` (отклоняя битые симлинки и каталоги) и пропускает запись при побайтовом совпадении; `PathSafetyContext::check_target_path()` проверяет все активные пути (основной, `[[files]]`, `[[patches]]`) до первой записи, ограничивая их директорией `$HOME` и блокируя конфиги оболочек, ключи (`~/.ssh`, `~/.gnupg`), автозапуск и собственные файлы Termonet. Структурные `[[patches]]` (`ini`, `json`, `marker_block`) также вызывают `ensure_master_backup()` до первого изменения при `create_backups = true`.
5. **Обязательная санитизация путей**: ни один внешний путь из демонов или ввода не передается в декодер изображений напрямую — только через `clean_wallpaper_path()` / `validate_wallpaper_path()` с побайтовым percent-декодированием (сохраняющим non-UTF-8 пути Unix через `OsString::from_vec`) и проверкой существования файла на диске.
6. **Неблокирующий IPC и изоляция подпроцессов**: UNIX-сокеты используют таймаут `<= 150 мс` (с коротким дочитыванием `25 мс` после `\n`, чтобы не терять многомониторные ответы и не зависать без EOF); внешние команды (`sh -c`, `gsettings`, `dbus-send`, запросы демонов) выполняются через `src/process.rs` в изолированной процесс-группе (`process_group(0)`), с лимитом вывода `1 MiB`, жёстким таймаутом (`1.5 с` для запросов обоев/DE, `2 с` для хуков), `EAGAIN`-безопасной передачей `Child` в заранее созданный поток и безопасным завершением группы (`libc::kill(-pgid, SIGKILL)`) без переиспользования PID после `wait()`. Фоновые TUI-хуки ограничены пулом из 16 потоков, а сетевые операции реестра в TUI работают через фоновые `std::thread` + `mpsc::Receiver`.
7. **Безопасность внешнего реестра, pre-flight валидация и Universal Install Guard**:
   - **Транспорт и защита от SSRF**: удалённые репозитории используют регистронезависимый HTTPS (`https_only(true)`). HTTP разрешён только для loopback (`localhost`, `127.0.0.1`, `[::1]` с портом `> 0`) через `is_allowed_local_http()` с запретом userinfo (`@`); редиректы проверяются вручную до 3 переходов (без даунгрейда с HTTPS на HTTP). Объём ограничен `2 MiB` (`registry.toml`) и `512 KiB` (правила/шаблоны), пустые ответы отклоняются, действует общий таймаут 30с (5с connect / 10с read), многорепозиторный `sync_indexes` и загрузка ассетов в `prepare_install` выполняются параллельно через `std::thread::scope` (до `6` одновременных HTTP-запросов поверх общего потокобезопасного `ureq::Agent`), а userinfo/query/fragment вырезаются из текстов ошибок (`sanitize_url_for_error`).
   - **Санитизация идентификаторов и имён файлов**: все ID и пути проходят `validate_program_id()`, `sanitize_relative_repo_path()` и `sanitize_single_filename()` (запрещены `.`, `..`, `/`, `\`, NUL, `%`, `?`, `#` и управляющие символы).
   - **Registry v2 (`schema_version` 1 | 2) и pre-flight валидация**: `RegistryManifest` поддерживает `schema_version` `1` (требует верхнеуровневые `template` и `template_sha256`) и `2` (опциональный основной шаблон и `extra_templates: Vec<RegistryTemplateAsset>`). `prepare_install()` проверяет `min_termonet_version`, загружает ассеты в память, сверяет SHA-256 без учёта регистра, проверяет наличие всех шаблонов из `referenced_extra_template_names()`, валидирует MiniJinja (`SemiStrict`, включая встроенный `content` и значения `patch.set` через `validate_toml_value_jinja()`), проверяет `PathSafetyContext` по всем путям основного, `[[files]]` и `[[patches]]` блоков и классифицирует `reload_cmd` (разворачивая обёртки Linux `nice`, `ionice`, `timeout`, `setsid`, `stdbuf`, `chrt`; `HookTrustLevel::Red` блокируется глобально).
   - **Блокировки, кросс-пакетное владение и многофайловый откат**: изменения `installed.toml` и `state.toml` сериализуются через `flock` (`.toml.lock`, таймаут 5с), повреждённый `installed.toml` возвращает явную ошибку. `commit_install()` гарантирует эксклюзивное владение именами файлов внутри `templates/` между всеми установленными пакетами, удаляет устаревшие шаблоны предыдущей версии обновляемого пакета и ведёт журнал многофайлового отката (правила, шаблоны, `extra_templates`, `installed.toml`), а `remove_program()` использует аналогичный откат при удалении.
   - **Universal Install Guard и жёлтые предупреждения**: CLI (`--install` с `PreviewFileTarget`/`PreviewPatchTarget`, `--update-rules` со `skipped_hook_changed`), `Step::Apps` (карточка деталей в `views/programs.rs` и модалки v2), `Step::Apply` (`extra_targets`) и `WizardStep::Finish` выводят `output_path`, `target_config`, дополнительные файлы/патчи, `reload_cmd` и конфликты; для нестандартных хуков (`Yellow`) и обновлений с изменённым хуком фокус модального окна TUI по умолчанию устанавливается на **Отмена**.
8. **Стабильность схемы конфигурации и матрицы фич**: отключение любого подмножества флагов Cargo не должно ломать совместимость `config.toml` / `state.toml` или приводить к паникам и тихим пропускам. `AppConfig` и его enum-ы всегда доступны под `--no-default-features`, вызов отключённого CLI-флага или бэкенда обоев возвращает явный `TermonetError::Config` / `TermonetError::WallpaperNotFound` с указанием недостающего флага, а `--version` выводит точное состояние `+`/`-` всех 8 флагов.

---

## 7. Практическое руководство по расширению

### 7.1 Добавление нового бэкенда обоев

1. **Реализуйте структуру провайдера** (например, условного `MybgProvider`) в `src/wallpaper/provider/mod.rs` (используя внутренний `PATH`-хелпер `which()`, без вызова `Command::new("which")`) или в `src/wallpaper/wayland/mod.rs`:
   - вынесите общий `query_mybg_detailed()` (с возвратом `DetailedQueryResult`), чтобы `query()` и `query_diagnostic()` шли по одному пути и применяли `sanitize_wallpaper_path()`;
   - реализуйте `id()`, `display_name()`, `is_available()`, `query()` и `query_diagnostic()`.
2. **Зарегистрируйте провайдер** в `all_providers()` в `src/wallpaper/provider/mod.rs`.
3. **Добавьте вариант в enum и мастер настройки** в `src/config/settings/mod.rs`:
   - добавьте вариант в `WallpaperBackend`,
   - включите его в `DisplayServer::supported_backends()`, чтобы он появился в мастере для Wayland и/или X11.
4. **Подключите маршрутизацию** в `get_wallpaper_monitors()` (через `provider::MybgProvider.query()`) и `get_current_wallpaper()` в `src/wallpaper/mod.rs`.

### 7.2 Добавление или обновление правила и шаблона программы

Дефолтные и сторонние шаблоны больше не вшиваются в бинарник, а распространяются через внешний репозиторий [`Denxrc/termonet-apps`](https://github.com/Denxrc/termonet-apps) (и кастомные источники в `~/.config/termonet/repos/*.toml`):
1. Создайте шаблон `templates/<id>.tmpl` в `termonet-apps` с заголовком `# termonet-version: 1` (в стиле комментариев языка).
2. Создайте правило `rules/<id>.toml` с `version = 1`, `name`, `template = "<id>.tmpl"`, `output_path` и опциональными `target_config`, `import_line`, `import_position`, `comment_style`, `reload_cmd` (верхнеуровневые `template` и `output_path` можно опустить, если правило использует только `[[files]]` и/или `[[patches]]`, а шаблоны могут опираться на `is_dark` и `mode`). Для дополнительных шаблонов в `registry.toml` (`schema_version = 2`) перечислите их в `[[programs.extra_templates]]`.
3. Пересоберите и проверьте индекс: `python3 scripts/generate_registry.py && python3 scripts/generate_registry.py --check`.
4. При обновлении существующего правила или шаблона увеличьте `version` / `termonet-version` и пересоберите `registry.toml` — `termonet --update-rules` автоматически проверит SHA-256 и обновит неизменённые локальные файлы (или создаст `.bak` с `--force` / `--reset-rules`).

### 7.3 Добавление нового CLI-флага или режима работы

1. Добавьте поле `export_json: Option<PathBuf>` в `CliArgs` (`src/cli/mod.rs`).
2. Добавьте ветку в `parse_cli_args()` (`src/cli/parser.rs`) с поддержкой `--export-json <PATH>` и `--export-json=<PATH>` (отклоняя пустые или отсутствующие значения, но не отбрасывая отрицательные числа для числовых флагов по префиксу `'-'`) и возвратом `TermonetError::Config` при ошибке.
3. Обновите `format_help_string()` в `src/cli/help.rs`, а также `README.md` и `README.ru.md`.

### 7.4 Добавление нового экрана, настройки или клавиши TUI

1. Обработайте клавишу в `AppState::handle_key()` (`src/tui/app/input.rs`).
2. При необходимости добавьте подсказку в `render_footer()` (`src/tui/mod.rs`).
3. Добавьте переводы для обоих языков в нужный доменный подкаталог `src/i18n/locales/` (`tui/`, `wizard/`, `cli/` или `errors/`) — паритет ключей и плейсхолдеров проверяется автоматически в `src/i18n/mod_test.rs`.

---

## 8. Стандарты тестирования и верификации

1. **Полный прогон тестов**: `cargo test` — все юнит- и интеграционные тесты должны проходить без предупреждений.
2. **Headless-тестирование TUI**: все рендер-тесты представлений используют `ratatui::backend::TestBackend` без аллокации реального PTY.
3. **Изоляция тестов ФС**: тесты записи, бэкапов и миграций используют уникальные подкаталоги в `std::env::temp_dir()` с очисткой после завершения.
4. **Строгий линтинг, форматирование и проверка матрицы фич**:
   ```bash
   ./scripts/ci-check.sh --release
   ```
   Либо отдельные проверки матрицы фич:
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
5. **Ускоренный профиль разработки**: в `Cargo.toml` включен `[profile.dev.package."*"] opt-level = 3`, чтобы декодирование изображений и квантование в тестах выполнялись с релизной скоростью.

---
*Конец архитектурной спецификации.*
