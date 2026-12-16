use super::*;
use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize, Serialize)]
struct ModeWrapper {
    holiday_mode: HolidayMode,
}

#[test]
fn test_date_range_cross_year_and_invalid_dates() {
    let winter = DateRange {
        start: CalendarDate { month: 12, day: 15 },
        end: CalendarDate { month: 1, day: 15 },
    };

    assert!(winter.contains(CalendarDate { month: 12, day: 15 }));
    assert!(winter.contains(CalendarDate { month: 12, day: 31 }));
    assert!(winter.contains(CalendarDate { month: 1, day: 1 }));
    assert!(winter.contains(CalendarDate { month: 1, day: 15 }));

    assert!(!winter.contains(CalendarDate { month: 12, day: 14 }));
    assert!(!winter.contains(CalendarDate { month: 1, day: 16 }));
    assert!(!winter.contains(CalendarDate { month: 2, day: 29 }));
    assert!(!winter.contains(CalendarDate { month: 0, day: 0 }));
    assert!(!winter.contains(CalendarDate { month: 13, day: 1 }));
    assert!(!winter.contains(CalendarDate { month: 2, day: 32 }));

    let leap_window = DateRange {
        start: CalendarDate { month: 2, day: 28 },
        end: CalendarDate { month: 3, day: 1 },
    };
    assert!(leap_window.contains(CalendarDate { month: 2, day: 29 }));
    assert!(!leap_window.contains(CalendarDate { month: 3, day: 2 }));
}

#[test]
fn test_holiday_env_override_and_resolution_precedence() {
    assert_eq!(parse_holiday_env_override("auto"), Some(HolidayMode::Auto));
    assert_eq!(parse_holiday_env_override("OFF"), Some(HolidayMode::Off));
    assert_eq!(parse_holiday_env_override("none"), Some(HolidayMode::Off));
    assert_eq!(parse_holiday_env_override("0"), Some(HolidayMode::Off));
    assert_eq!(parse_holiday_env_override("false"), Some(HolidayMode::Off));
    assert_eq!(
        parse_holiday_env_override("new-year"),
        Some(HolidayMode::Forced(HolidayId::NewYear))
    );
    assert_eq!(
        parse_holiday_env_override(" New_Year "),
        Some(HolidayMode::Forced(HolidayId::NewYear))
    );
    assert_eq!(
        parse_holiday_env_override("newyear"),
        Some(HolidayMode::Forced(HolidayId::NewYear))
    );

    assert_eq!(parse_holiday_env_override(""), None);
    assert_eq!(parse_holiday_env_override("   "), None);
    assert_eq!(parse_holiday_env_override("christmas"), None);

    let in_season = Some(CalendarDate { month: 12, day: 25 });
    let off_season = Some(CalendarDate { month: 7, day: 10 });

    // Valid env overrides config_mode
    assert_eq!(
        resolve_active_holiday(HolidayMode::Off, Some("new-year"), off_season),
        Some(HolidayId::NewYear)
    );
    assert_eq!(
        resolve_active_holiday(
            HolidayMode::Forced(HolidayId::NewYear),
            Some("off"),
            in_season
        ),
        None
    );

    // Invalid or empty env falls back cleanly to config_mode
    assert_eq!(
        resolve_active_holiday(HolidayMode::Auto, Some(""), in_season),
        Some(HolidayId::NewYear)
    );
    assert_eq!(
        resolve_active_holiday(
            HolidayMode::Forced(HolidayId::NewYear),
            Some("   "),
            off_season
        ),
        Some(HolidayId::NewYear)
    );
    assert_eq!(
        resolve_active_holiday(HolidayMode::Auto, Some("christmas"), in_season),
        Some(HolidayId::NewYear)
    );

    // Config mode behavior without env override
    assert_eq!(
        resolve_active_holiday(HolidayMode::Off, None, in_season),
        None
    );
    assert_eq!(
        resolve_active_holiday(HolidayMode::Forced(HolidayId::NewYear), None, off_season),
        Some(HolidayId::NewYear)
    );
    assert_eq!(
        resolve_active_holiday(HolidayMode::Auto, None, in_season),
        Some(HolidayId::NewYear)
    );
    assert_eq!(
        resolve_active_holiday(HolidayMode::Auto, None, off_season),
        None
    );
    assert_eq!(resolve_active_holiday(HolidayMode::Auto, None, None), None);
}

#[test]
fn test_holiday_mode_cycle_and_serde() {
    assert_eq!(
        HolidayMode::Auto.cycle_next(),
        HolidayMode::Forced(HolidayId::NewYear)
    );
    assert_eq!(
        HolidayMode::Forced(HolidayId::NewYear).cycle_next(),
        HolidayMode::Off
    );
    assert_eq!(HolidayMode::Off.cycle_next(), HolidayMode::Auto);

    assert_eq!(HolidayMode::Auto.cycle_prev(), HolidayMode::Off);
    assert_eq!(
        HolidayMode::Off.cycle_prev(),
        HolidayMode::Forced(HolidayId::NewYear)
    );
    assert_eq!(
        HolidayMode::Forced(HolidayId::NewYear).cycle_prev(),
        HolidayMode::Auto
    );

    for (raw, expected) in [
        ("auto", HolidayMode::Auto),
        ("off", HolidayMode::Off),
        ("none", HolidayMode::Off),
        ("new-year", HolidayMode::Forced(HolidayId::NewYear)),
        ("NEW_YEAR", HolidayMode::Forced(HolidayId::NewYear)),
    ] {
        let parsed: ModeWrapper =
            ::toml::from_str(&format!("holiday_mode = \"{raw}\"")).expect("valid holiday_mode");
        assert_eq!(parsed.holiday_mode, expected);
    }

    let serialized = ::toml::to_string(&ModeWrapper {
        holiday_mode: HolidayMode::Forced(HolidayId::NewYear),
    })
    .expect("serialize HolidayMode");
    assert!(serialized.contains("holiday_mode = \"new-year\""));

    let err = ::toml::from_str::<ModeWrapper>("holiday_mode = \"unknown-holiday\"")
        .expect_err("unknown holiday must fail");
    let msg = err.to_string();
    assert!(msg.contains("auto") && msg.contains("off") && msg.contains("new-year"));
}

#[test]
fn test_all_holiday_ids_have_matching_spec_and_slug_roundtrip() {
    for &id in HolidayId::ALL {
        let spec = id.spec();
        assert_eq!(spec.id, id);
        assert_eq!(spec.slug, id.slug());
        assert_eq!(HolidayId::from_slug(id.slug()), Some(id));
        assert_eq!(
            HOLIDAY_SPECS.iter().filter(|entry| entry.id == id).count(),
            1,
            "Each HolidayId must appear exactly once in HOLIDAY_SPECS"
        );
    }
}
