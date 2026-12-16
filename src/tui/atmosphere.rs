//! Lightweight TUI Atmosphere Engine for active seasonal and holiday events.

use crate::core::holiday::{AtmosphereKind, HolidayId};
use crate::i18n::get_translations;
use crate::tui::app::AppState;
use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use std::time::{Duration, Instant};

/// Fixed animation cadence (~6.25 FPS) active only when a holiday atmosphere is enabled.
pub const ANIMATION_INTERVAL_MS: u64 = 160;

const BANNER_SAFETY_GAP_COLS: u16 = 2;
const BADGE_MIN_TERMINAL_WIDTH: u16 = 72;
const COMPACT_ACCENT_MIN_WIDTH: u16 = 24;
const SNOW_GLYPHS: [char; 4] = ['*', '·', '+', '.'];
const GARLAND_BULBS: [char; 3] = ['o', '*', '·'];

/// Deterministic animation clock state stored in `AppState`.
#[derive(Debug, Clone)]
pub struct AtmosphereState {
    tick: u64,
    last_tick_at: Instant,
}

impl Default for AtmosphereState {
    fn default() -> Self {
        Self::new()
    }
}

impl AtmosphereState {
    /// Creates a new atmosphere state anchored at `Instant::now()`.
    #[must_use]
    pub fn new() -> Self {
        Self::new_at(Instant::now())
    }

    /// Creates a new atmosphere state anchored at an explicit timestamp.
    #[must_use]
    pub fn new_at(now: Instant) -> Self {
        Self {
            tick: 0,
            last_tick_at: now,
        }
    }

    /// Returns the current deterministic animation frame index.
    #[must_use]
    pub const fn tick(&self) -> u64 {
        self.tick
    }

    /// Resets animation phase and timestamp (called when holiday effects are disabled).
    pub fn reset(&mut self, now: Instant) {
        self.tick = 0;
        self.last_tick_at = now;
    }

    /// Advances the animation frame if `ANIMATION_INTERVAL_MS` has elapsed since the last tick.
    pub fn advance_if_due(&mut self, now: Instant) -> bool {
        let interval = Duration::from_millis(ANIMATION_INTERVAL_MS);
        if now.saturating_duration_since(self.last_tick_at) >= interval {
            self.tick = self.tick.wrapping_add(1);
            self.last_tick_at = now;
            true
        } else {
            false
        }
    }

    /// Returns remaining duration until the next scheduled animation frame.
    #[must_use]
    pub fn remaining_until_next_tick(&self, now: Instant) -> Duration {
        let interval = Duration::from_millis(ANIMATION_INTERVAL_MS);
        let elapsed = now.saturating_duration_since(self.last_tick_at);
        interval.saturating_sub(elapsed)
    }
}

/// Palette-harmonized colors used by seasonal TUI decorations.
#[derive(Debug, Clone, Copy)]
pub struct AtmosphereColors {
    pub snow_primary: Color,
    pub snow_muted: Color,
    pub garland: [Color; 3],
    pub badge: Color,
}

impl AtmosphereColors {
    /// Derives gentle holiday colors from the active Material scheme with safe Dark/Light fallbacks.
    #[must_use]
    pub fn from_app_state(state: &AppState) -> Self {
        if let Some(scheme) = state.active_scheme() {
            let snow_primary = if state.is_dark_mode() {
                Color::from(scheme.on_surface_variant)
            } else {
                Color::from(scheme.secondary)
            };
            let snow_muted = state.text_dim();
            let garland = [
                Color::from(scheme.primary),
                Color::from(scheme.secondary),
                Color::from(scheme.tertiary),
            ];
            let badge = Color::from(scheme.tertiary);
            Self {
                snow_primary,
                snow_muted,
                garland,
                badge,
            }
        } else if state.is_dark_mode() {
            Self {
                snow_primary: Color::Rgb(190, 214, 240),
                snow_muted: Color::DarkGray,
                garland: [
                    Color::Rgb(242, 197, 102),
                    Color::Rgb(124, 224, 247),
                    Color::Rgb(240, 138, 138),
                ],
                badge: Color::Rgb(136, 236, 212),
            }
        } else {
            Self {
                snow_primary: Color::Rgb(70, 98, 130),
                snow_muted: Color::Rgb(125, 135, 145),
                garland: [
                    Color::Rgb(140, 92, 8),
                    Color::Rgb(14, 102, 148),
                    Color::Rgb(166, 46, 68),
                ],
                badge: Color::Rgb(13, 116, 109),
            }
        }
    }
}

/// Deterministic integer hash used for snowflake column/row scheduling.
const fn splitmix_hash(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

/// Renders drifting margin snowflakes and optional holiday badge around the pixel banner.
pub fn render_pixel_header_atmosphere(
    frame: &mut Frame,
    banner_area: Rect,
    banner_width: u16,
    holiday: HolidayId,
    state: &AppState,
) {
    if banner_area.width == 0 || banner_area.height == 0 {
        return;
    }

    let spec = holiday.spec();
    match spec.atmosphere {
        AtmosphereKind::WinterSnowAndGarland => {
            render_winter_banner_snow_and_badge(frame, banner_area, banner_width, holiday, state);
        }
    }
}

fn render_winter_banner_snow_and_badge(
    frame: &mut Frame,
    banner_area: Rect,
    banner_width: u16,
    holiday: HolidayId,
    state: &AppState,
) {
    let area_left = banner_area.x;
    let area_right = banner_area.x.saturating_add(banner_area.width);
    let banner_start = area_left + banner_area.width.saturating_sub(banner_width) / 2;
    let banner_end = banner_start.saturating_add(banner_width).min(area_right);

    let left_end = banner_start.saturating_sub(BANNER_SAFETY_GAP_COLS);
    let right_start = banner_end
        .saturating_add(BANNER_SAFETY_GAP_COLS)
        .min(area_right);

    let colors = AtmosphereColors::from_app_state(state);
    let tick = state.atmosphere.tick();
    let t = get_translations(state.config.language);

    // Reserve top-right holiday badge when horizontal space allows without crowding the banner.
    let mut badge_start_x = area_right;
    let badge_text = format!("{} {}", t.preset_badge_holiday, t.holiday_name(holiday));
    let badge_cols = u16::try_from(badge_text.chars().count()).unwrap_or(u16::MAX);
    let right_margin = area_right.saturating_sub(right_start);
    if banner_area.width >= BADGE_MIN_TERMINAL_WIDTH && right_margin > badge_cols {
        badge_start_x = area_right.saturating_sub(badge_cols.saturating_add(1));
    }

    let buf = frame.buffer_mut();

    // Draw deterministic sparse snowflakes in left and right margins.
    render_snow_margin(buf, area_left, left_end, banner_area, tick, 0, colors, None);
    render_snow_margin(
        buf,
        right_start,
        area_right,
        banner_area,
        tick,
        101,
        colors,
        Some((banner_area.y, badge_start_x)),
    );

    // Draw localized holiday badge in the reserved top-right slot.
    if badge_start_x < area_right && badge_start_x >= right_start {
        let style = Style::default().fg(colors.badge);
        for (offset, ch) in badge_text.chars().enumerate() {
            let x = badge_start_x.saturating_add(offset as u16);
            if x >= area_right {
                break;
            }
            if let Some(cell) = buf.cell_mut((x, banner_area.y)) {
                let mut sym = [0u8; 4];
                cell.set_symbol(ch.encode_utf8(&mut sym));
                cell.set_style(style);
            }
        }
    }
}

pub(crate) const fn snow_lane_coords(
    h: u64,
    phase_tick: u64,
    margin_w: u16,
    height: u16,
) -> (u16, u16) {
    let x_offset = ((h >> 8).wrapping_add((phase_tick / 3) % 2) % (margin_w as u64)) as u16;
    let y_offset = ((h >> 16).wrapping_add(phase_tick) % (height as u64)) as u16;
    (x_offset, y_offset)
}

#[allow(clippy::too_many_arguments)]
fn render_snow_margin(
    buf: &mut ratatui::buffer::Buffer,
    x_start: u16,
    x_end: u16,
    area: Rect,
    tick: u64,
    seed_salt: u64,
    colors: AtmosphereColors,
    reserved_top_right: Option<(u16, u16)>,
) {
    let margin_w = x_end.saturating_sub(x_start);
    if margin_w == 0 || area.height == 0 {
        return;
    }

    let max_lanes = usize::from((margin_w / 3).clamp(1, 5));

    for lane in 0..max_lanes {
        let lane_u64 = lane as u64;
        let h = splitmix_hash(lane_u64.wrapping_add(seed_salt));
        let step_div = 1 + (h % 2);
        let phase_tick = tick / step_div;

        let (x_offset, y_offset) = snow_lane_coords(h, phase_tick, margin_w, area.height);
        let x = x_start.saturating_add(x_offset);
        let y = area.y.saturating_add(y_offset);

        if let Some((res_y, res_x_start)) = reserved_top_right
            && y == res_y
            && x >= res_x_start
        {
            continue;
        }

        let glyph = SNOW_GLYPHS[((h >> 24).wrapping_add(phase_tick) as usize) % SNOW_GLYPHS.len()];
        let fg = if glyph == '*' || glyph == '+' {
            colors.snow_primary
        } else {
            colors.snow_muted
        };

        if let Some(cell) = buf.cell_mut((x, y)) {
            let mut sym = [0u8; 4];
            cell.set_symbol(glyph.encode_utf8(&mut sym));
            cell.set_style(Style::default().fg(fg));
        }
    }
}

/// Builds the single-line compact title with subtle single-width holiday accents when budget allows.
#[must_use]
pub fn render_compact_holiday_title(
    title_area: Rect,
    holiday: HolidayId,
    state: &AppState,
) -> Line<'static> {
    let (primary_color, _) = state.ui_colors();
    let title_style = Style::default()
        .fg(primary_color)
        .add_modifier(Modifier::BOLD);

    if title_area.width < COMPACT_ACCENT_MIN_WIDTH {
        return Line::from(vec![Span::styled("TERMONET", title_style)]);
    }

    let colors = AtmosphereColors::from_app_state(state);
    let tick = state.atmosphere.tick();
    let spec = holiday.spec();

    match spec.atmosphere {
        AtmosphereKind::WinterSnowAndGarland => {
            let (left_sym, right_sym) = if (tick / 2).is_multiple_of(2) {
                ("* · ", " · *")
            } else {
                ("· * ", " * ·")
            };
            let accent_style = Style::default().fg(colors.snow_primary);
            Line::from(vec![
                Span::styled(left_sym, accent_style),
                Span::styled("TERMONET", title_style),
                Span::styled(right_sym, accent_style),
            ])
        }
    }
}

/// Renders the 1-line bottom header separator (plain line when inactive, gentle twinkling garland when active).
pub fn render_header_separator(frame: &mut Frame, area: Rect, state: &AppState) {
    if area.width == 0 || area.height == 0 {
        return;
    }

    let dim_style = Style::default().fg(state.text_dim());
    let active_holiday = if state.is_atmosphere_active() {
        state.active_holiday
    } else {
        None
    };

    let Some(holiday) = active_holiday else {
        let plain = "─".repeat(usize::from(area.width));
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(plain, dim_style))),
            area,
        );
        return;
    };

    if area.width < COMPACT_ACCENT_MIN_WIDTH {
        let plain = "─".repeat(usize::from(area.width));
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(plain, dim_style))),
            area,
        );
        return;
    }

    let colors = AtmosphereColors::from_app_state(state);
    let tick = state.atmosphere.tick();
    let width = usize::from(area.width);
    let spec = holiday.spec();

    match spec.atmosphere {
        AtmosphereKind::WinterSnowAndGarland => {
            let phase = (tick / 2) as usize;
            let mut spans: Vec<Span<'static>> = Vec::with_capacity(width);
            let mut run = String::new();

            for col in 0..width {
                let is_bulb = col > 1 && col + 2 < width && col % 7 == 3;
                if is_bulb {
                    if !run.is_empty() {
                        spans.push(Span::styled(std::mem::take(&mut run), dim_style));
                    }
                    let bulb_slot = col / 7;
                    let bulb_char = GARLAND_BULBS[(bulb_slot + phase) % GARLAND_BULBS.len()];
                    let bulb_color = colors.garland[(bulb_slot + phase) % colors.garland.len()];
                    let mut tmp = [0u8; 4];
                    spans.push(Span::styled(
                        bulb_char.encode_utf8(&mut tmp).to_string(),
                        Style::default().fg(bulb_color),
                    ));
                } else {
                    run.push('─');
                }
            }
            if !run.is_empty() {
                spans.push(Span::styled(run, dim_style));
            }
            frame.render_widget(Paragraph::new(Line::from(spans)), area);
        }
    }
}

#[cfg(test)]
#[path = "atmosphere_tests.rs"]
mod tests;
