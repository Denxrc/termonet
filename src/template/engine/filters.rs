//! Custom MiniJinja color formatting and HCT/sRGB transformation filters
//! (`hex`, `strip`, `rgb`, `rgba`, `hex_alpha`, `argb`, `hypr_rgb`, `hypr_rgba`,
//! `lighten`, `darken`, `saturate`, `desaturate`, `mix`, `auto_fg`).

use material_colors::color::Rgb as MaterialRgb;
use material_colors::hct::Hct;
use minijinja::value::{Rest, ValueKind};
use minijinja::{Environment, Error, ErrorKind, Value};

use crate::core::RgbColor;

use super::views::RgbColorObject;

fn is_valid_hex_len(s: &str, len: usize) -> bool {
    s.len() == len && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn parse_u8_channel(val: &Value, channel: &str) -> std::result::Result<u8, Error> {
    if val.kind() != ValueKind::Number {
        return Err(Error::new(
            ErrorKind::InvalidOperation,
            format!("Expected integer channel '{channel}' in 0..=255, got '{val}'"),
        ));
    }
    u8::try_from(val.clone()).map_err(|_| {
        Error::new(
            ErrorKind::InvalidOperation,
            format!("Expected integer channel '{channel}' in 0..=255, got '{val}'"),
        )
    })
}

fn extract_rgb(val: &Value) -> std::result::Result<RgbColor, Error> {
    if val.is_undefined() {
        return Err(Error::new(
            ErrorKind::UndefinedError,
            "Color filter cannot be applied to an undefined value",
        ));
    }

    if let Some(obj) = val.downcast_object_ref::<RgbColorObject>() {
        return Ok(obj.color());
    }

    if let Some(s) = val.as_str() {
        return RgbColor::from_hex(s)
            .map_err(|e| Error::new(ErrorKind::InvalidOperation, e.to_string()));
    }

    if val.kind() == ValueKind::Map {
        if let (Ok(r), Ok(g), Ok(b)) = (val.get_attr("r"), val.get_attr("g"), val.get_attr("b"))
            && !r.is_undefined()
            && !g.is_undefined()
            && !b.is_undefined()
        {
            return Ok(RgbColor::new(
                parse_u8_channel(&r, "r")?,
                parse_u8_channel(&g, "g")?,
                parse_u8_channel(&b, "b")?,
            ));
        }

        if let Ok(hex_val) = val.get_attr("hex")
            && !hex_val.is_undefined()
        {
            let Some(s) = hex_val.as_str() else {
                return Err(Error::new(
                    ErrorKind::InvalidOperation,
                    format!("Invalid 6-digit hex color in 'hex': '{hex_val}'"),
                ));
            };
            if let Some(rest) = s.strip_prefix('#')
                && is_valid_hex_len(rest, 6)
            {
                return RgbColor::from_hex(s)
                    .map_err(|e| Error::new(ErrorKind::InvalidOperation, e.to_string()));
            }
            return Err(Error::new(
                ErrorKind::InvalidOperation,
                format!("Invalid 6-digit hex color in 'hex': '{s}'"),
            ));
        }

        if let Ok(strip_val) = val.get_attr("strip")
            && !strip_val.is_undefined()
        {
            let Some(s) = strip_val.as_str() else {
                return Err(Error::new(
                    ErrorKind::InvalidOperation,
                    format!("Invalid 6-digit hex color in 'strip': '{strip_val}'"),
                ));
            };
            if is_valid_hex_len(s, 6) {
                return RgbColor::from_hex(s)
                    .map_err(|e| Error::new(ErrorKind::InvalidOperation, e.to_string()));
            }
            return Err(Error::new(
                ErrorKind::InvalidOperation,
                format!("Invalid 6-digit hex color in 'strip': '{s}'"),
            ));
        }
    }

    Err(Error::new(
        ErrorKind::InvalidOperation,
        format!("Expected color object or HEX string, got '{val}'"),
    ))
}

fn parse_bounded_number(
    val: &Value,
    min: f64,
    max: f64,
    filter_name: &str,
) -> std::result::Result<f64, Error> {
    if val.is_undefined() {
        return Err(Error::new(
            ErrorKind::UndefinedError,
            format!("{filter_name} filter argument is undefined"),
        ));
    }
    if val.kind() != ValueKind::Number {
        return Err(Error::new(
            ErrorKind::InvalidOperation,
            format!("Expected numeric argument in [{min}, {max}] for {filter_name}, got '{val}'"),
        ));
    }
    let n = f64::try_from(val.clone()).map_err(|_| {
        Error::new(
            ErrorKind::InvalidOperation,
            format!("Expected numeric argument in [{min}, {max}] for {filter_name}, got '{val}'"),
        )
    })?;
    if !n.is_finite() || !(min..=max).contains(&n) {
        return Err(Error::new(
            ErrorKind::InvalidOperation,
            format!(
                "Argument for {filter_name} must be a finite number in [{min}, {max}], got '{n}'"
            ),
        ));
    }
    Ok(if n == 0.0 { 0.0 } else { n })
}

fn parse_alpha_byte(val: Option<Value>, filter_name: &str) -> std::result::Result<u8, Error> {
    let Some(v) = val else {
        return Ok(0xff);
    };
    if v.is_undefined() {
        return Err(Error::new(
            ErrorKind::UndefinedError,
            format!("{filter_name} alpha argument is undefined"),
        ));
    }
    match v.kind() {
        ValueKind::String => {
            let raw = v.as_str().unwrap_or("");
            let a = raw.trim();
            if !is_valid_hex_len(a, 2) {
                return Err(Error::new(
                    ErrorKind::InvalidOperation,
                    format!("Expected 2-digit hex alpha for {filter_name}, got '{a}'"),
                ));
            }
            u8::from_str_radix(a, 16).map_err(|_| {
                Error::new(
                    ErrorKind::InvalidOperation,
                    format!("Expected 2-digit hex alpha for {filter_name}, got '{a}'"),
                )
            })
        }
        ValueKind::Number => {
            let f = parse_bounded_number(&v, 0.0, 1.0, filter_name)?;
            Ok((f * 255.0).round() as u8)
        }
        _ => Err(Error::new(
            ErrorKind::InvalidOperation,
            format!(
                "Expected 2-digit hex string or float in [0.0, 1.0] for {filter_name}, got '{v}'"
            ),
        )),
    }
}

fn format_css_alpha(alpha: f64) -> String {
    let formatted = format!("{alpha:.4}");
    let trimmed = formatted.trim_end_matches('0').trim_end_matches('.');
    trimmed.to_string()
}

fn adjust_hct_tone(color: RgbColor, delta: f64) -> RgbColor {
    if delta == 0.0 {
        return color;
    }
    let hct = Hct::new(MaterialRgb::from(color));
    let new_tone = (hct.get_tone() + delta).clamp(0.0, 100.0);
    MaterialRgb::from(Hct::from(hct.get_hue(), hct.get_chroma(), new_tone)).into()
}

fn adjust_hct_chroma(color: RgbColor, delta: f64) -> RgbColor {
    if delta == 0.0 {
        return color;
    }
    let hct = Hct::new(MaterialRgb::from(color));
    let new_chroma = (hct.get_chroma() + delta).clamp(0.0, 150.0);
    MaterialRgb::from(Hct::from(hct.get_hue(), new_chroma, hct.get_tone())).into()
}

fn mix_channel(a: u8, b: u8, t: f64) -> u8 {
    (f64::from(a) * (1.0 - t) + f64::from(b) * t)
        .round()
        .clamp(0.0, 255.0) as u8
}

fn single_optional_arg(
    args: Rest<Value>,
    filter_name: &str,
) -> std::result::Result<Option<Value>, Error> {
    let mut iter = args.0.into_iter();
    let first = iter.next();
    if iter.next().is_some() {
        return Err(Error::new(
            ErrorKind::TooManyArguments,
            format!("{filter_name} filter accepts at most 1 argument"),
        ));
    }
    Ok(first)
}

fn strip_filter(val: &Value) -> std::result::Result<String, Error> {
    Ok(extract_rgb(val)?.to_hex_stripped())
}

pub(super) fn register_filters(env: &mut Environment<'static>) {
    // Filter: hex (ensures `#rrggbb`)
    env.add_filter("hex", |val: &Value| -> std::result::Result<String, Error> {
        Ok(extract_rgb(val)?.to_hex())
    });

    // Filter: strip and stripped (removes leading `#`)
    env.add_filter("strip", strip_filter);
    env.add_filter("stripped", strip_filter);

    // Filter: rgb (returns "r, g, b")
    env.add_filter("rgb", |val: &Value| -> std::result::Result<String, Error> {
        let c = extract_rgb(val)?;
        Ok(format!("{}, {}, {}", c.r, c.g, c.b))
    });

    // Filter: rgba (returns "rgba(r, g, b, a)")
    env.add_filter(
        "rgba",
        |val: &Value, args: Rest<Value>| -> std::result::Result<String, Error> {
            let c = extract_rgb(val)?;
            let a = match single_optional_arg(args, "rgba")? {
                Some(v) => parse_bounded_number(&v, 0.0, 1.0, "rgba")?,
                None => 1.0,
            };
            Ok(format!(
                "rgba({}, {}, {}, {})",
                c.r,
                c.g,
                c.b,
                format_css_alpha(a)
            ))
        },
    );

    // Filter: hex_alpha (returns "#rrggbbaa")
    env.add_filter(
        "hex_alpha",
        |val: &Value, args: Rest<Value>| -> std::result::Result<String, Error> {
            let c = extract_rgb(val)?;
            let alpha = single_optional_arg(args, "hex_alpha")?;
            let a = parse_alpha_byte(alpha, "hex_alpha")?;
            Ok(format!("#{}{a:02x}", c.to_hex_stripped()))
        },
    );

    // Filter: argb (returns "#aarrggbb")
    env.add_filter(
        "argb",
        |val: &Value, args: Rest<Value>| -> std::result::Result<String, Error> {
            let c = extract_rgb(val)?;
            let alpha = single_optional_arg(args, "argb")?;
            let a = parse_alpha_byte(alpha, "argb")?;
            Ok(format!("#{a:02x}{}", c.to_hex_stripped()))
        },
    );

    // Filter: hypr_rgb (returns "rgb(stripped)")
    env.add_filter(
        "hypr_rgb",
        |val: &Value| -> std::result::Result<String, Error> {
            Ok(format!("rgb({})", extract_rgb(val)?.to_hex_stripped()))
        },
    );

    // Filter: hypr_rgba (returns "rgba(stripped<alpha>)")
    env.add_filter(
        "hypr_rgba",
        |val: &Value, args: Rest<Value>| -> std::result::Result<String, Error> {
            let c = extract_rgb(val)?;
            let alpha = single_optional_arg(args, "hypr_rgba")?;
            let a = parse_alpha_byte(alpha, "hypr_rgba")?;
            Ok(format!("rgba({}{a:02x})", c.to_hex_stripped()))
        },
    );

    // Filter: lighten (increases HCT tone by `amount` in [0.0, 100.0])
    env.add_filter(
        "lighten",
        |val: &Value, amount: &Value| -> std::result::Result<Value, Error> {
            let c = extract_rgb(val)?;
            let delta = parse_bounded_number(amount, 0.0, 100.0, "lighten")?;
            Ok(RgbColorObject::into_value(adjust_hct_tone(c, delta)))
        },
    );

    // Filter: darken (decreases HCT tone by `amount` in [0.0, 100.0])
    env.add_filter(
        "darken",
        |val: &Value, amount: &Value| -> std::result::Result<Value, Error> {
            let c = extract_rgb(val)?;
            let delta = parse_bounded_number(amount, 0.0, 100.0, "darken")?;
            Ok(RgbColorObject::into_value(adjust_hct_tone(c, -delta)))
        },
    );

    // Filter: saturate (increases HCT chroma by `amount` in [0.0, 150.0])
    env.add_filter(
        "saturate",
        |val: &Value, amount: &Value| -> std::result::Result<Value, Error> {
            let c = extract_rgb(val)?;
            let delta = parse_bounded_number(amount, 0.0, 150.0, "saturate")?;
            Ok(RgbColorObject::into_value(adjust_hct_chroma(c, delta)))
        },
    );

    // Filter: desaturate (decreases HCT chroma by `amount` in [0.0, 150.0])
    env.add_filter(
        "desaturate",
        |val: &Value, amount: &Value| -> std::result::Result<Value, Error> {
            let c = extract_rgb(val)?;
            let delta = parse_bounded_number(amount, 0.0, 150.0, "desaturate")?;
            Ok(RgbColorObject::into_value(adjust_hct_chroma(c, -delta)))
        },
    );

    // Filter: mix (linearly mixes two colors in sRGB with `ratio` in [0.0, 1.0])
    env.add_filter(
        "mix",
        |val: &Value, other: &Value, args: Rest<Value>| -> std::result::Result<Value, Error> {
            let a = extract_rgb(val)?;
            let b = extract_rgb(other)?;
            let t = match single_optional_arg(args, "mix")? {
                Some(v) => parse_bounded_number(&v, 0.0, 1.0, "mix")?,
                None => 0.5,
            };
            let result = if t == 0.0 {
                a
            } else if t == 1.0 {
                b
            } else {
                RgbColor::new(
                    mix_channel(a.r, b.r, t),
                    mix_channel(a.g, b.g, t),
                    mix_channel(a.b, b.b, t),
                )
            };
            Ok(RgbColorObject::into_value(result))
        },
    );

    // Filter: auto_fg (selects higher WCAG 2.1 contrast foreground between `light` and `dark`)
    env.add_filter(
        "auto_fg",
        |val: &Value, args: Rest<Value>| -> std::result::Result<Value, Error> {
            let bg = extract_rgb(val)?;
            let mut iter = args.0.into_iter();
            let light_c = match iter.next() {
                Some(v) => extract_rgb(&v)?,
                None => RgbColor::new(0xff, 0xff, 0xff),
            };
            let dark_c = match iter.next() {
                Some(v) => extract_rgb(&v)?,
                None => RgbColor::new(0x00, 0x00, 0x00),
            };
            if iter.next().is_some() {
                return Err(Error::new(
                    ErrorKind::TooManyArguments,
                    "auto_fg filter accepts at most 2 arguments",
                ));
            }
            let chosen = if bg.contrast_ratio(&light_c) >= bg.contrast_ratio(&dark_c) {
                light_c
            } else {
                dark_c
            };
            Ok(RgbColorObject::into_value(chosen))
        },
    );
}
