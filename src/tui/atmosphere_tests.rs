use super::*;
use crate::config::{AppConfig, FontMode, Language, TuiTheme};
use crate::core::HolidayId;
use crate::tui::app::AppState;
use crate::tui::font::PixelFont;
use crate::tui::views;
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::layout::Rect;
use std::time::{Duration, Instant};

fn buffer_row_text(buf: &ratatui::buffer::Buffer, y: u16, width: u16) -> String {
    let mut row = String::with_capacity(usize::from(width));
    for x in 0..width {
        row.push_str(buf[(x, y)].symbol());
    }
    row
}

#[test]
fn test_atmosphere_state_cadence_and_reset() {
    let base = Instant::now();
    let mut atmo = AtmosphereState::new_at(base);
    assert_eq!(atmo.tick(), 0);
    assert!(!atmo.advance_if_due(base + Duration::from_millis(80)));
    assert_eq!(atmo.tick(), 0);

    let rem_mid = atmo.remaining_until_next_tick(base + Duration::from_millis(80));
    let rem_near = atmo.remaining_until_next_tick(base + Duration::from_millis(140));
    assert!(rem_mid > rem_near);
    assert!(rem_near <= Duration::from_millis(25));

    assert!(atmo.advance_if_due(base + Duration::from_millis(ANIMATION_INTERVAL_MS)));
    assert_eq!(atmo.tick(), 1);
    assert!(!atmo.advance_if_due(base + Duration::from_millis(ANIMATION_INTERVAL_MS + 40)));
    assert_eq!(atmo.tick(), 1);

    atmo.reset(base + Duration::from_millis(300));
    assert_eq!(atmo.tick(), 0);
}

#[test]
fn test_pixel_header_snow_respects_banner_clearance_and_badge_threshold() {
    let banner_w = PixelFont::termonet_banner_width();

    for theme in [TuiTheme::Dark, TuiTheme::Light] {
        for width in [48u16, 71, 72, 80, 120] {
            let mut plain_state = AppState::new(AppConfig {
                language: Language::En,
                tui_theme: theme,
                font_mode: FontMode::Pixel,
                ..Default::default()
            });
            plain_state.active_holiday = None;

            let mut holiday_state = AppState::new(AppConfig {
                language: Language::En,
                tui_theme: theme,
                font_mode: FontMode::Pixel,
                ..Default::default()
            });
            holiday_state.active_holiday = Some(HolidayId::NewYear);
            holiday_state
                .atmosphere
                .advance_if_due(Instant::now() + Duration::from_millis(ANIMATION_INTERVAL_MS * 2));

            let mut plain_term = Terminal::new(TestBackend::new(width, 5)).unwrap();
            plain_term
                .draw(|f| views::render_header(f, Rect::new(0, 0, width, 5), &plain_state))
                .unwrap();

            let mut holiday_term = Terminal::new(TestBackend::new(width, 5)).unwrap();
            holiday_term
                .draw(|f| views::render_header(f, Rect::new(0, 0, width, 5), &holiday_state))
                .unwrap();

            let plain_buf = plain_term.backend().buffer();
            let hol_buf = holiday_term.backend().buffer();

            let banner_start = width.saturating_sub(banner_w) / 2;
            let banner_end = (banner_start + banner_w).min(width);
            let clear_start = banner_start.saturating_sub(2);
            let clear_end = banner_end.saturating_add(2).min(width);

            for y in 0..3u16 {
                for x in clear_start..clear_end {
                    assert_eq!(
                        hol_buf[(x, y)].symbol(),
                        plain_buf[(x, y)].symbol(),
                        "Banner or 2-col clearance touched at ({x}, {y}) for width {width}"
                    );
                }
                for x in 0..width {
                    let sym = hol_buf[(x, y)].symbol();
                    assert_eq!(
                        sym.chars().count(),
                        1,
                        "Non-single-width symbol {sym:?} at ({x}, {y})"
                    );
                }
            }

            let top_row = buffer_row_text(hol_buf, 0, width);
            if width >= 72 {
                assert!(
                    top_row.contains("New Year"),
                    "Expected New Year badge at width {width}, got: {top_row:?}"
                );
            } else {
                assert!(
                    !top_row.contains("New Year"),
                    "Badge must not appear at width {width}, got: {top_row:?}"
                );
            }
        }
    }
}

#[test]
fn test_compact_and_narrow_header_never_panics_or_overflows() {
    for width in [16u16, 23, 24, 40, 80] {
        let mut state = AppState::new(AppConfig {
            language: Language::Ru,
            font_mode: FontMode::Standard,
            ..Default::default()
        });
        state.active_holiday = Some(HolidayId::NewYear);

        let mut term = Terminal::new(TestBackend::new(width, 3)).unwrap();
        term.draw(|f| views::render_header(f, Rect::new(0, 0, width, 3), &state))
            .unwrap();

        let top_row = buffer_row_text(term.backend().buffer(), 0, width);
        assert!(
            top_row.contains("TERMONET"),
            "Compact title missing at width {width}: {top_row:?}"
        );
        if width >= 24 {
            assert!(
                top_row.contains('*'),
                "Compact holiday accent missing at width {width}: {top_row:?}"
            );
        } else {
            assert!(
                !top_row.contains('*'),
                "Compact holiday accent must not crowd width {width}: {top_row:?}"
            );
        }
    }

    // 40x12 narrow layout sanity check
    let mut narrow_state = AppState::new(AppConfig {
        font_mode: FontMode::Pixel,
        ..Default::default()
    });
    narrow_state.active_holiday = Some(HolidayId::NewYear);
    let mut term = Terminal::new(TestBackend::new(40, 12)).unwrap();
    term.draw(|f| views::render_header(f, Rect::new(0, 0, 40, 3), &narrow_state))
        .unwrap();
}

#[test]
fn test_inactive_holiday_renders_plain_header_and_disables_tick() {
    let mut state = AppState::new(AppConfig::default());
    state.active_holiday = None;
    state.is_wizard = false;
    assert!(!state.is_atmosphere_active());

    let mut term = Terminal::new(TestBackend::new(80, 5)).unwrap();
    term.draw(|f| views::render_header(f, Rect::new(0, 0, 80, 5), &state))
        .unwrap();
    let sep_row = buffer_row_text(term.backend().buffer(), 4, 80);
    assert!(sep_row.chars().all(|c| c == '─'));

    // Even in First-Run Wizard, active_holiday drives is_atmosphere_active()
    state.active_holiday = Some(HolidayId::NewYear);
    assert!(state.is_atmosphere_active());
    state.is_wizard = true;
    assert!(state.is_atmosphere_active());
    state.active_holiday = None;
    assert!(!state.is_atmosphere_active());
}

#[test]
fn test_wizard_header_renders_holiday_snow_and_badge_when_active() {
    let banner_w = PixelFont::termonet_banner_width();

    let mut plain_wiz = AppState::new_wizard(AppConfig {
        language: Language::En,
        font_mode: FontMode::Pixel,
        ..Default::default()
    });
    plain_wiz.active_holiday = None;

    let mut holiday_wiz = AppState::new_wizard(AppConfig {
        language: Language::En,
        font_mode: FontMode::Pixel,
        ..Default::default()
    });
    holiday_wiz.active_holiday = Some(HolidayId::NewYear);
    holiday_wiz
        .atmosphere
        .advance_if_due(Instant::now() + Duration::from_millis(ANIMATION_INTERVAL_MS * 2));

    let width = 100u16;
    let height = 30u16;
    let mut plain_term = Terminal::new(TestBackend::new(width, height)).unwrap();
    plain_term
        .draw(|f| views::render_wizard(f, f.area(), &plain_wiz))
        .unwrap();

    let mut holiday_term = Terminal::new(TestBackend::new(width, height)).unwrap();
    holiday_term
        .draw(|f| views::render_wizard(f, f.area(), &holiday_wiz))
        .unwrap();

    let plain_buf = plain_term.backend().buffer();
    let hol_buf = holiday_term.backend().buffer();

    let banner_start = width.saturating_sub(banner_w) / 2;
    let banner_end = (banner_start + banner_w).min(width);
    let clear_start = banner_start.saturating_sub(2);
    let clear_end = banner_end.saturating_add(2).min(width);

    let mut margin_snow_diffs = 0usize;
    for y in 0..3u16 {
        for x in clear_start..clear_end {
            assert_eq!(
                hol_buf[(x, y)].symbol(),
                plain_buf[(x, y)].symbol(),
                "Wizard banner or 2-col clearance touched at ({x}, {y})"
            );
        }
        for x in (0..clear_start).chain(clear_end..width) {
            let sym = hol_buf[(x, y)].symbol();
            assert_eq!(sym.chars().count(), 1);
            if sym != plain_buf[(x, y)].symbol() {
                margin_snow_diffs += 1;
            }
        }
    }
    assert!(
        margin_snow_diffs > 0,
        "Wizard header must render snowflakes in margins"
    );

    let top_row = buffer_row_text(hol_buf, 0, width);
    assert!(
        top_row.contains("New Year"),
        "Wizard header must show New Year badge at width {width}, got: {top_row:?}"
    );

    let hol_garland_row = buffer_row_text(hol_buf, 5, width);
    assert!(
        hol_garland_row.contains('─')
            && (hol_garland_row.contains('o') || hol_garland_row.contains('*')),
        "Wizard header must render twinkling garland on row 5, got: {hol_garland_row:?}"
    );
    let plain_garland_row = buffer_row_text(plain_buf, 5, width);
    assert!(
        plain_garland_row.trim().is_empty(),
        "Plain wizard header row 5 must remain blank, got: {plain_garland_row:?}"
    );

    // Compact Standard font & narrow wizard layout must render cleanly
    for (w, h) in [(80u16, 20u16), (40, 12)] {
        let mut compact_wiz = AppState::new_wizard(AppConfig {
            language: Language::Ru,
            font_mode: FontMode::Standard,
            ..Default::default()
        });
        compact_wiz.active_holiday = Some(HolidayId::NewYear);
        let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
        term.draw(|f| views::render_wizard(f, f.area(), &compact_wiz))
            .unwrap();
        if w >= 80 && h >= 20 {
            let row0 = buffer_row_text(term.backend().buffer(), 0, w);
            assert!(row0.contains("TERMONET"));
            assert!(row0.contains('*'));
        }
    }
}

#[test]
fn test_snow_lane_coords_does_not_overflow_on_max_hash_bits() {
    let (x, y) = snow_lane_coords(0xFFFF << 8, 3, 10, 3);
    assert!(x < 10);
    assert!(y < 3);
}
