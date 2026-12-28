//! Russian localization strings for `errors`.

use super::ErrorStrings;

pub const ERROR_RU: ErrorStrings = ErrorStrings {
    prefix_io: "Ошибка ввода-вывода",
    prefix_image: "Ошибка обработки изображения",
    prefix_video: "Ошибка декодирования видео",
    prefix_toml_de: "Ошибка чтения TOML",
    prefix_toml_ser: "Ошибка записи TOML",
    prefix_template: "Ошибка шаблонизатора",
    prefix_wallpaper: "Ошибка определения обоев",
    prefix_config: "Ошибка конфигурации",
    prefix_registry: "Ошибка реестра",
    filters: super::filters::RU,
    cli: super::cli::RU,
    template: super::template::RU,
    core: super::core::RU,
    #[cfg(feature = "wallpaper")]
    wallpaper: super::wallpaper::RU,
    #[cfg(any(feature = "registry", feature = "tui"))]
    registry: super::registry::RU,
};
