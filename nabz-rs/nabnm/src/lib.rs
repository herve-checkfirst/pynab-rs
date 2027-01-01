//! The settings of the connections of NetworkManager, as `GetSettings`
//! returns them, shared by nabz-wifi (which joins and forgets the Wi-Fi
//! networks) and nabz (which masks their names in `/journal`), without
//! input or output: the names of NetworkManager on the bus, and the reading
//! of a connection (its name, its SSID, whether it joins a network), and of
//! the values of D-Bus ([`inner`], for BlueZ too). Each program keeps its
//! own calls over the bus.

use std::collections::HashMap;

use zvariant::{OwnedValue, Value};

/// The name of NetworkManager on the system bus.
pub const SERVICE: &str = "org.freedesktop.NetworkManager";
/// The object of its saved connections.
pub const SETTINGS_PATH: &str = "/org/freedesktop/NetworkManager/Settings";
/// The interface of that object (`ListConnections`, `AddConnectionUnsaved`).
pub const SETTINGS: &str = "org.freedesktop.NetworkManager.Settings";
/// The interface of one saved connection (`GetSettings`, `Delete`…).
pub const CONNECTION: &str = "org.freedesktop.NetworkManager.Settings.Connection";

/// The type of a Wi-Fi connection, and the group of its Wi-Fi settings.
pub const WIFI: &str = "802-11-wireless";

/// The settings of a connection, by group, as `GetSettings` returns them.
pub type Settings = HashMap<String, HashMap<String, OwnedValue>>;

/// The value inside a variant, however deep: any value of D-Bus may come
/// wrapped (a property read by `Get`, a setting of NetworkManager, of
/// BlueZ for the speaker of nabz).
pub fn inner<'a>(value: &'a Value<'a>) -> &'a Value<'a> {
    match value {
        Value::Value(boxed) => inner(boxed),
        other => other,
    }
}

/// The text of a value, if it is one.
pub fn as_str<'a>(value: &'a Value<'a>) -> Option<&'a str> {
    match inner(value) {
        Value::Str(text) => Some(text.as_str()),
        _ => None,
    }
}

/// The bytes of a value, if it is an array of bytes (an SSID).
pub fn as_bytes(value: &Value) -> Option<Vec<u8>> {
    match inner(value) {
        Value::Array(array) => array
            .iter()
            .map(|item| match item {
                Value::U8(byte) => Some(*byte),
                _ => None,
            })
            .collect(),
        _ => None,
    }
}

/// The value of `key` in the `group` of `settings`.
pub fn setting<'a>(settings: &'a Settings, group: &str, key: &str) -> Option<&'a Value<'a>> {
    Some(inner(settings.get(group)?.get(key)?))
}

/// The text of `key` in the `group` of `settings`.
pub fn text<'a>(settings: &'a Settings, group: &str, key: &str) -> Option<&'a str> {
    setting(settings, group, key).and_then(as_str)
}

/// The name of the connection (`connection.id`).
pub fn id(settings: &Settings) -> Option<&str> {
    text(settings, "connection", "id")
}

/// The Wi-Fi mode of the connection: `infrastructure` (a client), `ap`
/// (an access point)…; None when absent.
pub fn mode(settings: &Settings) -> Option<&str> {
    text(settings, WIFI, "mode")
}

/// The SSID of a Wi-Fi connection, as bytes (not always UTF-8).
pub fn ssid(settings: &Settings) -> Option<Vec<u8>> {
    setting(settings, WIFI, "ssid").and_then(as_bytes)
}

/// A Wi-Fi connection, whatever its mode.
pub fn is_wifi(settings: &Settings) -> bool {
    text(settings, "connection", "type") == Some(WIFI)
}

/// A Wi-Fi connection that joins a network: the mode is infrastructure, or
/// absent (the same). Neither an access point nor Ethernet.
pub fn is_wifi_client(settings: &Settings) -> bool {
    is_wifi(settings) && mode(settings).is_none_or(|mode| mode == "infrastructure")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The settings of a connection of `kind`, with a Wi-Fi `mode` if any.
    fn connection(kind: &str, mode: Option<&str>) -> Result<Settings, zvariant::Error> {
        let mut connection = HashMap::new();
        connection.insert("type".to_owned(), OwnedValue::try_from(Value::from(kind))?);
        connection.insert(
            "id".to_owned(),
            OwnedValue::try_from(Value::from("Maison"))?,
        );
        let mut wifi = HashMap::new();
        wifi.insert(
            "ssid".to_owned(),
            OwnedValue::try_from(Value::from(b"Maison\xff".to_vec()))?,
        );
        if let Some(mode) = mode {
            wifi.insert("mode".to_owned(), OwnedValue::try_from(Value::from(mode))?);
        }
        Ok(Settings::from([
            ("connection".to_owned(), connection),
            (WIFI.to_owned(), wifi),
        ]))
    }

    #[test]
    fn a_wifi_client_is_in_infrastructure_mode_or_without_one() -> Result<(), zvariant::Error> {
        assert!(is_wifi_client(&connection(WIFI, None)?));
        assert!(is_wifi_client(&connection(WIFI, Some("infrastructure"))?));
        for (kind, mode) in [
            (WIFI, Some("ap")),
            (WIFI, Some("adhoc")),
            ("802-3-ethernet", None),
        ] {
            assert!(!is_wifi_client(&connection(kind, mode)?), "{kind} {mode:?}");
        }
        assert!(is_wifi(&connection(WIFI, Some("ap"))?));
        assert!(!is_wifi(&connection("802-3-ethernet", None)?));
        Ok(())
    }

    #[test]
    fn the_name_and_the_ssid() -> Result<(), zvariant::Error> {
        let settings = connection(WIFI, Some("ap"))?;
        assert_eq!(id(&settings), Some("Maison"));
        assert_eq!(mode(&settings), Some("ap"));
        // Not UTF-8: the bytes as they are.
        assert_eq!(ssid(&settings).as_deref(), Some(&b"Maison\xff"[..]));
        assert_eq!(ssid(&Settings::new()), None);
        assert_eq!(text(&settings, WIFI, "ssid"), None);
        Ok(())
    }

    #[test]
    fn a_wrapped_value_is_read_inside() {
        let wrapped = Value::Value(Box::new(Value::from("infrastructure")));
        assert_eq!(as_str(&wrapped), Some("infrastructure"));
        assert_eq!(as_bytes(&Value::from(vec![1u8, 2])), Some(vec![1, 2]));
        assert_eq!(as_bytes(&Value::from("12")), None);
    }
}
