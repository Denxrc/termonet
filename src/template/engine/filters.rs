//! Custom MiniJinja color formatting and HCT/sRGB transformation filters
//! (`hex`, `strip`, `rgb`, `rgba`, `hex_alpha`, `argb`, `hypr_rgb`, `hypr_rgba`,
//! `lighten`, `darken`, `saturate`, `desaturate`, `mix`, `auto_fg`).

use material_colors::color::Rgb as MaterialRgb;
use material_colors::hct::Hct;
use minijinja::value::{Rest, ValueKind};
use minijinja::{Environment, Error, ErrorKind, Value};

use crate::core::RgbColor;
use crate::i18n::{FilterErrorStrings, render_tpl};

use super::views::RgbColorObject;

fn fe() -> &'static FilterErrorStrings {
    &crate::i18n::current().err.filters
}

fn invalid_op(tpl: &str, vars: &[(&str, &str)]) -> Error {
    Error::new(ErrorKind::InvalidOperation, render_tpl(tpl, vars))
}

fn undefined_err(tpl: &str, vars: &[(&str, &str)]) -> Error {
    Error::new(ErrorKind::UndefinedError, render_tpl(tpl, vars))
}

fn is_valid_hex_len(s: &str, len: usize) -> bool {
    s.len() == len && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn parse_u8_channel(val: &Value, channel: &str) -> std::result::Result<u8, Error> {
    if val.kind() == ValueKind::Number
        && let Ok(byte) = u8::try_from(val.clone())
    {
        return Ok(byte);
    }
    let val_str = val.to_string();
    Err(invalid_op(
        fe().invalid_channel,
        &[("{channel}", channel), ("{val}", &val_str)],
    ))
}

fn parse_hex_attr(
    val: &Value,
    attr: &str,
    require_hash: bool,
) -> std::result::Result<RgbColor, Error> {
    let raw = val.as_str();
    let is_valid = raw.is_some_and(|s| {
        let rest = if require_hash {
            s.strip_prefix('#')
        } else {
            Some(s)
        };
        rest.is_some_and(|digits| is_valid_hex_len(digits, 6))
    });
    if is_valid && let Some(s) = raw {
        return RgbColor::from_hex(s)
            .map_err(|e| Error::new(ErrorKind::InvalidOperation, e.display_current().to_string()));
    }
    let val_str = val.to_string();
    Err(invalid_op(
        fe().invalid_hex_attr,
        &[("{attr}", attr), ("{val}", &val_str)],
    ))
}

fn extract_rgb(val: &Value) -> std::result::Result<RgbColor, Error> {
    if val.is_undefined() {
        return Err(undefined_err(fe().undefined_color, &[]));
    }

    if let Some(obj) = val.downcast_object_ref::<RgbColorObject>() {
        return Ok(obj.color());
    }

    if let Some(s) = val.as_str() {
        return RgbColor::from_hex(s)
            .map_err(|e| Error::new(ErrorKind::InvalidOperation, e.display_current().to_string()));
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
            return parse_hex_attr(&hex_val, "hex", true);
        }

        if let Ok(strip_val) = val.get_attr("strip")
            && !strip_val.is_undefined()
        {
            return parse_hex_attr(&strip_val, "strip", false);
        }
    }

    let val_str = val.to_string();
    Err(invalid_op(fe().expected_color, &[("{val}", &val_str)]))
}

fn parse_bounded_number(
    val: &Value,
    min: f64,
    max: f64,
    filter_name: &str,
) -> std::result::Result<f64, Error> {
    if val.is_undefined() {
        return Err(undefined_err(
            fe().undefined_arg,
            &[("{filter}", filter_name)],
        ));
    }
    if val.kind() == ValueKind::Number
        && let Ok(n) = f64::try_from(val.clone())
        && n.is_finite()
        && (min..=max).contains(&n)
    {
        return Ok(if n == 0.0 { 0.0 } else { n });
    }
    let min_str = min.to_string();
    let max_str = max.to_string();
    let val_str = val.to_string();
    Err(invalid_op(
        fe().expected_number_range,
        &[
            ("{min}", &min_str),
            ("{max}", &max_str),
            ("{filter}", filter_name),
            ("{val}", &val_str),
        ],
    ))
}

fn parse_alpha_byte(val: Option<Value>, filter_name: &str) -> std::result::Result<u8, Error> {
    let Some(v) = val else {
        return Ok(0xff);
    };
    if v.is_undefined() {
        return Err(undefined_err(
            fe().undefined_alpha,
            &[("{filter}", filter_name)],
        ));
    }
    match v.kind() {
        ValueKind::String => {
            let a = v.as_str().unwrap_or("").trim();
            if is_valid_hex_len(a, 2)
                && let Ok(byte) = u8::from_str_radix(a, 16)
            {
                return Ok(byte);
            }
            Err(invalid_op(
                fe().invalid_hex_alpha,
                &[("{filter}", filter_name), ("{val}", a)],
            ))
        }
        ValueKind::Number => {
            let f = parse_bounded_number(&v, 0.0, 1.0, filter_name)?;
            Ok((f * 255.0).round() as u8)
        }
        _ => {
            let val_str = v.to_string();
            Err(invalid_op(
                fe().invalid_alpha_type,
                &[("{filter}", filter_name), ("{val}", &val_str)],
            ))
        }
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

fn too_many_args_err(filter_name: &str, max: &str) -> Error {
    Error::new(
        ErrorKind::TooManyArguments,
        render_tpl(
            fe().too_many_args,
            &[("{filter}", filter_name), ("{max}", max)],
        ),
    )
}

fn single_optional_arg(
    args: Rest<Value>,
    filter_name: &str,
) -> std::result::Result<Option<Value>, Error> {
    let mut iter = args.0.into_iter();
    let first = iter.next();
    if iter.next().is_some() {
        return Err(too_many_args_err(filter_name, "1"));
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
            Ok(format!("#{:02x}{:02x}{:02x}{a:02x}", c.r, c.g, c.b))
        },
    );

    // Filter: argb (returns "#aarrggbb")
    env.add_filter(
        "argb",
        |val: &Value, args: Rest<Value>| -> std::result::Result<String, Error> {
            let c = extract_rgb(val)?;
            let alpha = single_optional_arg(args, "argb")?;
            let a = parse_alpha_byte(alpha, "argb")?;
            Ok(format!("#{a:02x}{:02x}{:02x}{:02x}", c.r, c.g, c.b))
        },
    );

    // Filter: hypr_rgb (returns "rgb(stripped)")
    env.add_filter(
        "hypr_rgb",
        |val: &Value| -> std::result::Result<String, Error> {
            let c = extract_rgb(val)?;
            Ok(format!("rgb({:02x}{:02x}{:02x})", c.r, c.g, c.b))
        },
    );

    // Filter: hypr_rgba (returns "rgba(stripped<alpha>)")
    env.add_filter(
        "hypr_rgba",
        |val: &Value, args: Rest<Value>| -> std::result::Result<String, Error> {
            let c = extract_rgb(val)?;
            let alpha = single_optional_arg(args, "hypr_rgba")?;
            let a = parse_alpha_byte(alpha, "hypr_rgba")?;
            Ok(format!("rgba({:02x}{:02x}{:02x}{a:02x})", c.r, c.g, c.b))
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
                return Err(too_many_args_err("auto_fg", "2"));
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
