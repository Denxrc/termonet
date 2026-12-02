//! Custom MiniJinja color formatting filters (`hex`, `strip`, `rgb`, `hypr_rgb`, `hypr_rgba`).

use minijinja::{Environment, Value};

fn is_valid_hex_len(s: &str, len: usize) -> bool {
    s.len() == len && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn extract_stripped(val: &Value) -> std::result::Result<String, minijinja::Error> {
    if val.is_undefined() {
        return Err(minijinja::Error::new(
            minijinja::ErrorKind::UndefinedError,
            "Color filter cannot be applied to an undefined value",
        ));
    }
    if let Ok(strip_str) = val.get_attr("strip")
        && !strip_str.is_undefined()
    {
        let s = strip_str.to_string();
        if is_valid_hex_len(&s, 6) {
            return Ok(s);
        }
        return Err(minijinja::Error::new(
            minijinja::ErrorKind::InvalidOperation,
            format!("Invalid 6-digit hex color in 'strip': '{s}'"),
        ));
    }
    let raw = val.to_string();
    let trimmed = raw.trim();
    let candidate = trimmed.strip_prefix('#').unwrap_or(trimmed);
    if !is_valid_hex_len(candidate, 6) {
        return Err(minijinja::Error::new(
            minijinja::ErrorKind::InvalidOperation,
            format!("Expected 6-digit hex color, got '{raw}'"),
        ));
    }
    Ok(candidate.to_string())
}

fn strip_filter(val: &Value) -> std::result::Result<String, minijinja::Error> {
    extract_stripped(val)
}

pub(super) fn register_filters(env: &mut Environment<'static>) {
    // Filter: hex (ensures `#rrggbb`)
    env.add_filter(
        "hex",
        |val: &Value| -> std::result::Result<String, minijinja::Error> {
            if val.is_undefined() {
                return Err(minijinja::Error::new(
                    minijinja::ErrorKind::UndefinedError,
                    "hex filter cannot be applied to an undefined value",
                ));
            }
            if let Ok(hex_str) = val.get_attr("hex")
                && !hex_str.is_undefined()
            {
                let s = hex_str.to_string();
                if let Some(rest) = s.strip_prefix('#')
                    && is_valid_hex_len(rest, 6)
                {
                    return Ok(s);
                }
                return Err(minijinja::Error::new(
                    minijinja::ErrorKind::InvalidOperation,
                    format!("Invalid 6-digit hex color in 'hex': '{s}'"),
                ));
            }
            let stripped = extract_stripped(val)?;
            Ok(format!("#{stripped}"))
        },
    );

    // Filter: strip and stripped (removes leading `#`)
    env.add_filter("strip", strip_filter);
    env.add_filter("stripped", strip_filter);

    // Filter: rgb (returns "r, g, b")
    env.add_filter(
        "rgb",
        |val: &Value| -> std::result::Result<String, minijinja::Error> {
            if val.is_undefined() {
                return Err(minijinja::Error::new(
                    minijinja::ErrorKind::UndefinedError,
                    "rgb filter cannot be applied to an undefined value",
                ));
            }
            if let Ok(rgb_str) = val.get_attr("rgb")
                && !rgb_str.is_undefined()
            {
                return Ok(rgb_str.to_string());
            }
            if let (Ok(r), Ok(g), Ok(b)) = (val.get_attr("r"), val.get_attr("g"), val.get_attr("b"))
                && !r.is_undefined()
                && !g.is_undefined()
                && !b.is_undefined()
            {
                return Ok(format!("{r}, {g}, {b}"));
            }
            Err(minijinja::Error::new(
                minijinja::ErrorKind::InvalidOperation,
                format!("Expected color object with rgb or r/g/b fields, got '{val}'"),
            ))
        },
    );

    // Filter: hypr_rgb (returns "rgb(stripped)")
    env.add_filter(
        "hypr_rgb",
        |val: &Value| -> std::result::Result<String, minijinja::Error> {
            let stripped = extract_stripped(val)?;
            Ok(format!("rgb({stripped})"))
        },
    );

    // Filter: hypr_rgba (returns "rgba(stripped<alpha>)")
    env.add_filter(
        "hypr_rgba",
        |val: &Value, alpha: Option<&str>| -> std::result::Result<String, minijinja::Error> {
            let stripped = extract_stripped(val)?;
            let a = alpha.unwrap_or("ff").trim();
            if !is_valid_hex_len(a, 2) {
                return Err(minijinja::Error::new(
                    minijinja::ErrorKind::InvalidOperation,
                    format!("Expected 2-digit hex alpha for hypr_rgba, got '{a}'"),
                ));
            }
            Ok(format!("rgba({stripped}{a})"))
        },
    );
}
