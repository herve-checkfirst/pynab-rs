//! The colours of the LEDs in the animation of an `info` packet
//! (PROTOCOL.md): what nabd-rs accepts, shared with the services that write
//! them (nabz, the third-party applications), whose tests check what they
//! compute against it.

use serde_json::Value;

/// Red, green, blue.
pub type Rgb = (u8, u8, u8);
/// An LED off.
pub const OFF: Rgb = (0, 0, 0);

/// The heartbeat of the rabbit: the bottom LED that pulses while it is idle
/// (the state of the connection otherwise: orange, red). Violet by default,
/// as the first Nabaztag, from the company Violet, and as pynab (the
/// f-laurens fork, that nabz comes from, pulsed cyan).
/// Chosen on the Rabbit page of nabweb-rs, kept in `nabd_heartbeat.colour`
/// (`#rrggbb`, lowercase), whose default (migration 0010) is this one.
pub const DEFAULT_HEARTBEAT: &str = "#8000ff";
/// [`DEFAULT_HEARTBEAT`] read.
pub const DEFAULT_HEARTBEAT_RGB: Rgb = (0x80, 0, 0xff);

/// The colour of the heartbeat: `#rrggbb` only, as the database keeps it.
pub fn parse_heartbeat(text: &str) -> Option<Rgb> {
    text.strip_prefix('#')
        .filter(|digits| digits.len() == 6)
        .and_then(|_| parse_info_colour(text))
}

/// The colour of an LED, from a text: exactly 6 hexadecimal digits after
/// `#` or `0x` (`#rrggbb`, `0xrrggbb`), or 1 to 6 alone (`rrggbb`, read as
/// pynab's `int(c, 16)`: its weather writes `"00000"`). `"#fff"` is not
/// white: refused, as every other text.
pub fn parse_info_colour(text: &str) -> Option<Rgb> {
    let (digits, lengths) = match text.strip_prefix('#').or_else(|| text.strip_prefix("0x")) {
        Some(digits) => (digits, 6..=6),
        None => (text, 1..=6),
    };
    if !lengths.contains(&digits.len()) || !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let [_, red, green, blue] = u32::from_str_radix(digits, 16).ok()?.to_be_bytes();
    Some((red, green, blue))
}

/// The colour of an LED in a step: absent, `null` or `""` is off (as nabz
/// 1.0 read them), a text is [`parse_info_colour`]; `None` for anything
/// else.
pub fn led_colour(value: Option<&Value>) -> Option<Rgb> {
    match value {
        None | Some(Value::Null) => Some(OFF),
        Some(Value::String(text)) if text.is_empty() => Some(OFF),
        Some(Value::String(text)) => parse_info_colour(text),
        Some(_) => None,
    }
}

/// Why the `colors` of an info are refused (nabd-rs answers an error of
/// class `MalformedPacket`): a list of objects, whose `left`, `center` and
/// `right` are colours ([`led_colour`]); other keys are ignored.
pub fn check_info_colours(colors: &Value) -> Result<(), &'static str> {
    let steps = colors
        .as_array()
        .ok_or("Invalid colors slot in animation, expected a list")?;
    for step in steps {
        let leds = step
            .as_object()
            .ok_or("Invalid colors slot in animation, expected a list of dicts")?;
        for led in ["left", "center", "right"] {
            if led_colour(leds.get(led)).is_none() {
                return Err(
                    "Invalid color in animation, expected \"rrggbb\", \"#rrggbb\" or \"0xrrggbb\"",
                );
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn heartbeat() {
        assert_eq!(
            parse_heartbeat(DEFAULT_HEARTBEAT),
            Some(DEFAULT_HEARTBEAT_RGB)
        );
        assert_eq!(parse_heartbeat("#00FFff"), Some((0, 255, 255)));
        for refused in [
            "", "#", "8000ff", "0x8000ff", "#80f", "#8000ff0", "#80 0ff", "#8000fg",
        ] {
            assert_eq!(parse_heartbeat(refused), None, "{refused:?}");
        }
    }

    #[test]
    fn couleurs() {
        assert_eq!(parse_info_colour("ff0000"), Some((255, 0, 0)));
        assert_eq!(parse_info_colour("#00ff10"), Some((0, 255, 16)));
        assert_eq!(parse_info_colour("0x00ff10"), Some((0, 255, 16)));
        // As pynab: 1 to 6 digits alone (its weather writes "00000").
        assert_eq!(parse_info_colour("00000"), Some(OFF));
        assert_eq!(parse_info_colour("fff"), Some((0, 0x0f, 0xff)));
        assert_eq!(parse_info_colour("FFCC00"), Some((0xff, 0xcc, 0)));
        for refused in [
            "",
            "#",
            "0x",
            "#fff",
            "0xfff",
            "#fffff",
            "1000000",
            "#fffffff",
            "0x1000000",
            "red",
            "#red",
            "ff 000",
            "+ff",
            "-1",
            "0X00ff10",
            "##ff0000",
            "#0xff0000",
            " ff0000",
        ] {
            assert_eq!(parse_info_colour(refused), None, "{refused:?}");
        }
    }

    #[test]
    fn leds() {
        assert_eq!(led_colour(None), Some(OFF));
        assert_eq!(led_colour(Some(&Value::Null)), Some(OFF));
        assert_eq!(led_colour(Some(&json!(""))), Some(OFF));
        assert_eq!(led_colour(Some(&json!("ff0000"))), Some((255, 0, 0)));
        for refused in [
            json!(15),
            json!("orange"),
            json!(true),
            json!([]),
            json!({}),
        ] {
            assert_eq!(led_colour(Some(&refused)), None, "{refused}");
        }
    }

    #[test]
    fn animations() {
        assert_eq!(check_info_colours(&json!([])), Ok(()));
        assert_eq!(
            check_info_colours(&json!([
                {},
                {"left": "#ff0000", "nose": 3},
                {"left": null, "center": "", "right": "00000"}
            ])),
            Ok(()),
            "a missing, null or empty LED is off; other keys are ignored"
        );
        for colors in [
            json!("ff0000"),
            json!(["ff0000"]),
            json!([{"left": 15}]),
            json!([{"center": "orange"}]),
            json!([{"right": "#fff"}]),
            json!([{"left": "1ffffff"}]),
        ] {
            assert!(check_info_colours(&colors).is_err(), "{colors}");
        }
    }
}
