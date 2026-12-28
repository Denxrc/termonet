//! Localized error templates for MiniJinja color filters.

/// Error message templates for `src/template/engine/filters.rs`.
pub struct FilterErrorStrings {
    pub undefined_color: &'static str,
    pub invalid_channel: &'static str,
    pub invalid_hex_attr: &'static str,
    pub expected_color: &'static str,
    pub undefined_arg: &'static str,
    pub expected_number_range: &'static str,
    pub undefined_alpha: &'static str,
    pub invalid_hex_alpha: &'static str,
    pub invalid_alpha_type: &'static str,
    pub too_many_args: &'static str,
}

impl FilterErrorStrings {
    /// Returns all `(key, value)` pairs for automated parity checks.
    #[cfg(test)]
    #[must_use]
    pub fn entries(&self) -> Vec<(&'static str, &'static str)> {
        vec![
            ("filters.undefined_color", self.undefined_color),
            ("filters.invalid_channel", self.invalid_channel),
            ("filters.invalid_hex_attr", self.invalid_hex_attr),
            ("filters.expected_color", self.expected_color),
            ("filters.undefined_arg", self.undefined_arg),
            ("filters.expected_number_range", self.expected_number_range),
            ("filters.undefined_alpha", self.undefined_alpha),
            ("filters.invalid_hex_alpha", self.invalid_hex_alpha),
            ("filters.invalid_alpha_type", self.invalid_alpha_type),
            ("filters.too_many_args", self.too_many_args),
        ]
    }
}

pub(super) const EN: FilterErrorStrings = FilterErrorStrings {
    undefined_color: "Color filter cannot be applied to an undefined value",
    invalid_channel: "Expected integer channel '{channel}' in 0..=255, got '{val}'",
    invalid_hex_attr: "Invalid 6-digit hex color in '{attr}': '{val}'",
    expected_color: "Expected color object or HEX string, got '{val}'",
    undefined_arg: "{filter} filter argument is undefined",
    expected_number_range: "Expected finite number in [{min}, {max}] for {filter}, got '{val}'",
    undefined_alpha: "{filter} alpha argument is undefined",
    invalid_hex_alpha: "Expected 2-digit hex alpha for {filter}, got '{val}'",
    invalid_alpha_type: "Expected 2-digit hex string or float in [0.0, 1.0] for {filter}, got '{val}'",
    too_many_args: "{filter} filter accepts at most {max} argument(s)",
};

pub(super) const RU: FilterErrorStrings = FilterErrorStrings {
    undefined_color: "Цветовой фильтр нельзя применить к неопределённому значению",
    invalid_channel: "Ожидалось целое значение канала '{channel}' в 0..=255, получено '{val}'",
    invalid_hex_attr: "Некорректный 6-значный HEX-цвет в '{attr}': '{val}'",
    expected_color: "Ожидался объект цвета или HEX-строка, получено '{val}'",
    undefined_arg: "Аргумент фильтра {filter} не определён",
    expected_number_range: "Ожидалось конечное число в [{min}, {max}] для {filter}, получено '{val}'",
    undefined_alpha: "Аргумент прозрачности фильтра {filter} не определён",
    invalid_hex_alpha: "Ожидалась 2-значная HEX-прозрачность для {filter}, получено '{val}'",
    invalid_alpha_type: "Ожидалась 2-значная HEX-строка или число в [0.0, 1.0] для {filter}, получено '{val}'",
    too_many_args: "Фильтр {filter} принимает не более {max} аргумент(ов)",
};
