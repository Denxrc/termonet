//! Declarative holiday and seasonal event registry.

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Environment variable overriding runtime holiday activation without modifying `config.toml`.
pub const HOLIDAY_ENV_VAR: &str = "TERMONET_HOLIDAY";

/// Canonical identifier for a built-in seasonal or holiday event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum HolidayId {
    /// New Year winter celebration (December 15 – January 15).
    NewYear,
}

impl HolidayId {
    /// All built-in holidays in deterministic display/cycle order.
    pub const ALL: &'static [HolidayId] = &[Self::NewYear];

    /// Canonical lowercase slug used in configuration, CLI output, and environment overrides.
    #[must_use]
    pub const fn slug(self) -> &'static str {
        match self {
            Self::NewYear => "new-year",
        }
    }

    /// Parses a holiday identifier case-insensitively from its slug or common aliases.
    #[must_use]
    pub fn from_slug(raw: &str) -> Option<Self> {
        let normalized = raw.trim().to_ascii_lowercase();
        match normalized.as_str() {
            "new-year" | "new_year" | "newyear" => Some(Self::NewYear),
            _ => None,
        }
    }

    /// Returns the static declarative specification for this holiday.
    #[must_use]
    pub fn spec(self) -> &'static HolidaySpec {
        for spec in HOLIDAY_SPECS {
            if spec.id == self {
                return spec;
            }
        }
        &HOLIDAY_SPECS[0]
    }
}

/// User-configured holiday activation preference persisted in `config.toml`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HolidayMode {
    /// Activate automatically when the local system date falls inside a holiday window.
    #[default]
    Auto,
    /// Disable all holiday UI decorations and seasonal promotion.
    Off,
    /// Force a specific built-in holiday regardless of system date.
    Forced(HolidayId),
}

impl HolidayMode {
    /// Returns the canonical string representation used in `config.toml`.
    #[must_use]
    pub const fn as_config_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Off => "off",
            Self::Forced(id) => id.slug(),
        }
    }

    /// Cycles forward: `Auto -> Forced(first) -> ... -> Forced(last) -> Off -> Auto`.
    #[must_use]
    pub fn cycle_next(self) -> Self {
        let all = HolidayId::ALL;
        match self {
            Self::Auto => all.first().copied().map_or(Self::Off, Self::Forced),
            Self::Forced(id) => {
                if let Some(pos) = all.iter().position(|&item| item == id)
                    && let Some(&next) = all.get(pos + 1)
                {
                    Self::Forced(next)
                } else {
                    Self::Off
                }
            }
            Self::Off => Self::Auto,
        }
    }

    /// Cycles backward: `Auto -> Off -> Forced(last) -> ... -> Forced(first) -> Auto`.
    #[must_use]
    pub fn cycle_prev(self) -> Self {
        let all = HolidayId::ALL;
        match self {
            Self::Auto => Self::Off,
            Self::Off => all.last().copied().map_or(Self::Auto, Self::Forced),
            Self::Forced(id) => {
                if let Some(pos) = all.iter().position(|&item| item == id)
                    && pos > 0
                {
                    Self::Forced(all[pos - 1])
                } else {
                    Self::Auto
                }
            }
        }
    }
}

impl Serialize for HolidayMode {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(self.as_config_str())
    }
}

impl<'de> Deserialize<'de> for HolidayMode {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let raw = String::deserialize(deserializer)?;
        let normalized = raw.trim().to_ascii_lowercase();
        match normalized.as_str() {
            "auto" => Ok(Self::Auto),
            "off" | "none" => Ok(Self::Off),
            _ => HolidayId::from_slug(&normalized).map(Self::Forced).ok_or_else(|| {
                serde::de::Error::custom(format!(
                    "unknown holiday_mode '{raw}' (expected one of: \"auto\", \"off\", \"new-year\")"
                ))
            }),
        }
    }
}

/// Month/day pair (1-indexed: month `1..=12`, day `1..=31`) independent of year.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CalendarDate {
    pub month: u8,
    pub day: u8,
}

impl CalendarDate {
    /// Returns `true` when `month` is in `1..=12` and `day` is valid for that calendar month
    /// (allowing Feb 29 for leap years).
    #[must_use]
    pub const fn is_valid(self) -> bool {
        if self.month < 1 || self.month > 12 || self.day < 1 {
            return false;
        }
        let max_day = match self.month {
            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
            4 | 6 | 9 | 11 => 30,
            2 => 29,
            _ => 0,
        };
        self.day <= max_day
    }

    const fn key(self) -> (u8, u8) {
        (self.month, self.day)
    }
}

/// Inclusive calendar window supporting cross-year wrap-around (e.g., Dec 15 ..= Jan 15).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DateRange {
    pub start: CalendarDate,
    pub end: CalendarDate,
}

impl DateRange {
    /// Returns `true` if `date` is valid and falls inclusively inside `[start, end]`.
    #[must_use]
    pub const fn contains(&self, date: CalendarDate) -> bool {
        if !date.is_valid() || !self.start.is_valid() || !self.end.is_valid() {
            return false;
        }
        let d = date.key();
        let s = self.start.key();
        let e = self.end.key();
        let d_ord = (d.0 as u16) * 32 + (d.1 as u16);
        let s_ord = (s.0 as u16) * 32 + (s.1 as u16);
        let e_ord = (e.0 as u16) * 32 + (e.1 as u16);

        if s_ord <= e_ord {
            d_ord >= s_ord && d_ord <= e_ord
        } else {
            // Cross-year range (e.g. Dec 15 ..= Jan 15)
            d_ord >= s_ord || d_ord <= e_ord
        }
    }
}

/// Visual atmosphere rendering strategy used by the TUI Atmosphere Engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AtmosphereKind {
    /// Gentle margin snowfall and soft twinkling garland in the TUI header.
    WinterSnowAndGarland,
}

/// Static declarative specification of a built-in holiday.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HolidaySpec {
    pub id: HolidayId,
    pub slug: &'static str,
    pub date_range: DateRange,
    pub atmosphere: AtmosphereKind,
}

/// Declarative registry of all built-in holidays.
pub const HOLIDAY_SPECS: &[HolidaySpec] = &[HolidaySpec {
    id: HolidayId::NewYear,
    slug: "new-year",
    date_range: DateRange {
        start: CalendarDate { month: 12, day: 15 },
        end: CalendarDate { month: 1, day: 15 },
    },
    atmosphere: AtmosphereKind::WinterSnowAndGarland,
}];

/// Reads the current local calendar month and day via `libc::localtime_r`.
///
/// Returns `None` if the system clock or local timezone conversion fails.
#[must_use]
pub fn current_local_date() -> Option<CalendarDate> {
    #[cfg(unix)]
    {
        // SAFETY: `time` and `localtime_r` operate on stack-owned POD structs; return values are checked.
        unsafe {
            let now = libc::time(std::ptr::null_mut());
            if now == -1 {
                return None;
            }
            let mut tm: libc::tm = std::mem::zeroed();
            if libc::localtime_r(&now, &mut tm).is_null() {
                return None;
            }
            let month = u8::try_from(tm.tm_mon.checked_add(1)?).ok()?;
            let day = u8::try_from(tm.tm_mday).ok()?;
            let date = CalendarDate { month, day };
            date.is_valid().then_some(date)
        }
    }
    #[cfg(not(unix))]
    {
        None
    }
}

/// Returns the matching built-in holiday for `date`, if any.
#[must_use]
pub fn holiday_for_date(date: CalendarDate) -> Option<HolidayId> {
    HOLIDAY_SPECS
        .iter()
        .find(|spec| spec.date_range.contains(date))
        .map(|spec| spec.id)
}

/// Parses an environment override string (`TERMONET_HOLIDAY`).
///
/// Empty or unrecognized values return `None` so callers can fall back to `config.holiday_mode`.
#[must_use]
pub fn parse_holiday_env_override(raw: &str) -> Option<HolidayMode> {
    let normalized = raw.trim().to_ascii_lowercase();
    match normalized.as_str() {
        "" => None,
        "auto" => Some(HolidayMode::Auto),
        "off" | "none" | "0" | "false" => Some(HolidayMode::Off),
        _ => HolidayId::from_slug(&normalized).map(HolidayMode::Forced),
    }
}

/// Pure resolver computing the active holiday from config preference, optional env override, and date.
#[must_use]
pub fn resolve_active_holiday(
    config_mode: HolidayMode,
    env_override: Option<&str>,
    today: Option<CalendarDate>,
) -> Option<HolidayId> {
    let effective_mode = env_override
        .and_then(parse_holiday_env_override)
        .unwrap_or(config_mode);

    match effective_mode {
        HolidayMode::Off => None,
        HolidayMode::Forced(id) => Some(id),
        HolidayMode::Auto => today.and_then(holiday_for_date),
    }
}

/// Resolves the currently active holiday using `TERMONET_HOLIDAY` and local system time.
#[must_use]
pub fn active_holiday(config_mode: HolidayMode) -> Option<HolidayId> {
    let env_val = std::env::var(HOLIDAY_ENV_VAR).ok();
    resolve_active_holiday(config_mode, env_val.as_deref(), current_local_date())
}

#[cfg(test)]
#[path = "holiday_tests.rs"]
mod tests;
