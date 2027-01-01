//! `/journal` (the remote help, new in 1.19): the last warnings and errors
//! of the services of the rabbit, written for a private message. Root reads
//! them (`nabz-aide-distance`: journalctl with fixed arguments, the last 24
//! hours, the units of nabz, the lines of a warning or an error), one JSON
//! object per line; here each becomes a short entry, what could name the
//! house masked ([`masked`]): the person is trusted (the owner switched the
//! remote help on), but the answer goes through a server of Telegram or
//! of Nostr, and the journal may name the network of the house (its Wi-Fi
//! among them: [`known_networks`]).

use std::collections::HashMap;
use std::time::Duration;

use jiff::Timestamp;
use jiff::tz::TimeZone;
use nabweb_settings::address::is_house_host;
use serde_json::Value;
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value as DbusValue};

use crate::speaker::bus::{Bus, inner};

/// The entries of the answer at most: the most recent ones.
pub const MAX_LINES: usize = 20;
/// The characters of a message at most (then « … »).
pub const MAX_MESSAGE: usize = 160;

/// Nothing to tell.
pub const NOTHING: &str =
    "Rien à signaler : aucune erreur ni aucun avertissement du lapin ces dernières 24 heures.";
/// The first line of the answer (no count: one entry or twenty).
const HEADING: &str =
    "Erreurs et avertissements du lapin des dernières 24 heures, le plus récent en bas :";
/// A message beyond 4096 bytes, which journalctl writes `null` (without
/// `--all`).
const TOO_LONG: &str = "(message trop long)";

/// One entry of the journal, as shown.
struct Entry {
    at: Timestamp,
    unit: String,
    /// « avertissement » or « erreur », if the message says it.
    level: Option<&'static str>,
    message: String,
}

/// The answer to `/journal`: the entries of journalctl (`-o json`, one
/// per line) by their time, the most recent last, at most [`MAX_LINES`],
/// a blank line between two (read on a phone); a line that is no entry
/// (cut by the bound of root) is left out. Root asks journalctl for the
/// most recent first (`--reverse`): sorted again here. `networks`: the
/// Wi-Fi networks known to the rabbit ([`known_networks`]), masked
/// wherever they are written.
pub fn text(entries: &str, zone: &TimeZone, networks: &[String]) -> String {
    let mut entries: Vec<Entry> = entries
        .lines()
        .filter_map(|line| entry(line, networks))
        .collect();
    entries.sort_by_key(|entry| entry.at);
    if entries.is_empty() {
        return NOTHING.to_owned();
    }
    let mut text = HEADING.to_owned();
    for entry in &entries[entries.len().saturating_sub(MAX_LINES)..] {
        let level = entry
            .level
            .map(|level| format!(", {level}"))
            .unwrap_or_default();
        text.push_str(&format!(
            "\n\n{}, {}{level} :\n{}",
            entry.at.to_zoned(zone.clone()).strftime("%d/%m %H:%M"),
            entry.unit,
            entry.message
        ));
    }
    text
}

/// An entry of journalctl: its time, its unit (`UNIT` for what systemd
/// says of a unit, else the unit that wrote it), its level, its message on
/// one line, masked and shortened.
fn entry(line: &str, networks: &[String]) -> Option<Entry> {
    let fields: Value = serde_json::from_str(line).ok()?;
    let microseconds: i64 = fields.get("__REALTIME_TIMESTAMP")?.as_str()?.parse().ok()?;
    let at = Timestamp::from_microsecond(microseconds).ok()?;
    let unit = ["UNIT", "_SYSTEMD_UNIT"]
        .iter()
        .find_map(|field| fields.get(field)?.as_str())
        .unwrap_or("?");
    let message = match fields.get("MESSAGE")? {
        Value::String(message) => message.clone(),
        // Not UTF-8: journalctl writes its bytes.
        Value::Array(bytes) => {
            let bytes: Vec<u8> = bytes
                .iter()
                .filter_map(|byte| u8::try_from(byte.as_u64()?).ok())
                .collect();
            String::from_utf8_lossy(&bytes).into_owned()
        }
        Value::Null => TOO_LONG.to_owned(),
        _ => return None,
    };
    let one_line = one_line(&message);
    let (level, message) = level(&one_line);
    Some(Entry {
        at,
        unit: unit.strip_suffix(".service").unwrap_or(unit).to_owned(),
        level,
        message: super::shortened(&masked(message, networks), MAX_MESSAGE),
    })
}

/// `text` on one line, as shown: trimmed, each control character a space.
fn one_line(text: &str) -> String {
    text.trim()
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

/// The level tracing writes at the head of a line, in words, and the rest
/// of the line.
fn level(message: &str) -> (Option<&'static str>, &str) {
    let trimmed = message.trim_start();
    [("WARN ", "avertissement"), ("ERROR ", "erreur")]
        .iter()
        .find_map(|(word, said)| Some((Some(*said), trimmed.strip_prefix(word)?.trim_start())))
        .unwrap_or((None, message))
}

/// What a name of a network is replaced by.
const NETWORK: &str = "[réseau]";

/// `text`, what could name the house masked, in five passes:
/// 1. the Wi-Fi networks known to the rabbit (`networks`), wherever they
///    are written: « [réseau] »;
/// 2. a quoted text after `SSID`, `network`, `connection` or `réseau`, as
///    the daemons of the Wi-Fi write the name of a network (wpa_supplicant:
///    `SSID 'Maison'`, NetworkManager: `connection 'Maison'`):
///    « [réseau] », between its quotes;
/// 3. the credentials of a URL (`//user:secret@`): « [identifiants] »;
/// 4. the value of each `key=value` (a field of tracing, a parameter of a
///    URL): « [valeur] » (« [réseau] » for `ssid`), but for a number,
///    `true`, `false` and the text of `error=`, left to the fifth pass;
/// 5. the words that are an IP address (v4, v6, with a port or a zone,
///    within a name of reverse DNS), a MAC address (also as BlueZ writes
///    it), an e-mail, a name of the house (`nas.local`) or a token:
///    « [IP] », « [MAC] », « [e-mail] », « [machine] », « [jeton] ».
///
/// The fourth pass hides by default: a field added later shows no value
/// until it is known to be harmless, while the message, its target and
/// its error stay readable.
pub fn masked(text: &str, networks: &[String]) -> String {
    let named = quoted_networks_hidden(&networks_hidden(text, networks));
    words_masked(&values_hidden(&credentials_hidden(&named)))
}

/// The characters of a name of a network at least, for the first pass: a
/// shorter one (`a`, `5G`) would mask the words of every message, and so
/// would a name without a letter or a digit (`-`). The quoted names and
/// `ssid=` are masked all the same.
const NETWORK_MIN: usize = 4;

/// `text`, each of `networks` written in it replaced by « [réseau] », the
/// longest first (`Maison 5G` before `Maison`), never within a word
/// (`Maison` stays in `Maisonneuve`, `wifi` in `nabz-wifi`); but for the
/// names too short or without a letter or a digit ([`NETWORK_MIN`]).
fn networks_hidden(text: &str, networks: &[String]) -> String {
    let mut names: Vec<&str> = networks
        .iter()
        .map(String::as_str)
        .filter(|name| {
            name.chars().count() >= NETWORK_MIN && name.chars().any(char::is_alphanumeric)
        })
        .collect();
    names.sort_by_key(|name| std::cmp::Reverse(name.len()));
    let mut hidden = String::with_capacity(text.len());
    let mut rest = text;
    let mut before = None;
    while let Some(c) = rest.chars().next() {
        let found = names
            .iter()
            .find(|name| rest.starts_with(**name) && apart(before, name, &rest[name.len()..]));
        let taken = match found {
            Some(name) => {
                hidden.push_str(NETWORK);
                name
            }
            None => {
                hidden.push(c);
                &rest[..c.len_utf8()]
            }
        };
        before = taken.chars().last();
        rest = &rest[taken.len()..];
    }
    hidden
}

/// `name`, found after `before` and before `after`, is not within a word:
/// neither of its ends, when a letter or a digit, touches another one, or
/// a `-` or a `_` that joins it to another word (`nabz-wifi`,
/// `wpa_supplicant`).
fn apart(before: Option<char>, name: &str, after: &str) -> bool {
    let joined = |end: Option<char>, next: Option<char>| {
        end.is_some_and(char::is_alphanumeric)
            && next.is_some_and(|c| c.is_alphanumeric() || c == '-' || c == '_')
    };
    !joined(name.chars().next(), before) && !joined(name.chars().last(), after.chars().next())
}

/// The words after which the daemons of the Wi-Fi write the name of a
/// network between quotes, in lower case.
const NETWORK_WORDS: [&str; 4] = ["ssid", "network", "connection", "réseau"];

/// `text`, each quoted text after one of [`NETWORK_WORDS`] (then spaces,
/// `:` or `=`) replaced by « [réseau] », its quotes kept.
fn quoted_networks_hidden(text: &str) -> String {
    let mut hidden = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find(['\'', '"']) {
        let (before, quoted) = rest.split_at(start);
        hidden.push_str(before);
        let quote = &quoted[..1];
        hidden.push_str(quote);
        rest = &quoted[1..];
        if let (true, Some(end)) = (after_network_word(&hidden), quoted_end(quoted)) {
            hidden.push_str(NETWORK);
            hidden.push_str(quote);
            rest = &quoted[end..];
        }
    }
    hidden.push_str(rest);
    hidden
}

/// Does `text` end with one of [`NETWORK_WORDS`], then one space, `:` or
/// `=` at least (`network's` is no name)?
fn after_network_word(text: &str) -> bool {
    let words = text[..text.len() - 1].trim_end_matches([' ', ':', '=']);
    let word = words
        .rsplit(|c: char| !c.is_alphanumeric())
        .next()
        .unwrap_or_default();
    words.len() + 1 < text.len() && NETWORK_WORDS.contains(&word.to_lowercase().as_str())
}

/// `text`, the credentials of each URL (between `//` and the last `@` of
/// its host) replaced by « [identifiants] ».
fn credentials_hidden(text: &str) -> String {
    let mut hidden = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("//") {
        let (before, after) = rest.split_at(start + 2);
        hidden.push_str(before);
        let host_end = after
            .find(|c: char| c.is_whitespace() || "/?#".contains(c))
            .unwrap_or(after.len());
        rest = match after[..host_end].rfind('@') {
            Some(at) => {
                hidden.push_str("[identifiants]");
                &after[at..]
            }
            None => after,
        };
    }
    hidden.push_str(rest);
    hidden
}

/// `text`, the value of each `key=value` hidden but for a number, `true`,
/// `false` and the text of `error=`.
fn values_hidden(text: &str) -> String {
    let mut hidden = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(equals) = rest.find('=') {
        let (before, after) = (&rest[..equals], &rest[equals + 1..]);
        hidden.push_str(before);
        hidden.push('=');
        let key = before
            .rsplit(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '.'))
            .next()
            .unwrap_or_default();
        rest = after;
        // No key, or the text of an error: read on, its own fields hidden.
        if key.is_empty() || key == "error" {
            continue;
        }
        let end = value_end(after);
        let value = &after[..end];
        let kept = value.is_empty() || ["true", "false"].contains(&value) || is_number(value);
        hidden.push_str(match (kept, key.eq_ignore_ascii_case("ssid")) {
            (true, _) => value,
            (false, true) => NETWORK,
            (false, false) => "[valeur]",
        });
        rest = &after[end..];
    }
    hidden.push_str(rest);
    hidden
}

/// Where the value at the head of `text` ends: a quoted one (tracing
/// writes `?field` so) after its closing quote, else before a space or a
/// mark that ends a field or a parameter.
fn value_end(text: &str) -> usize {
    if text.starts_with(['"', '\'']) {
        return quoted_end(text).unwrap_or(text.len());
    }
    text.find(|c: char| c.is_whitespace() || "&,;)]}\"'".contains(c))
        .unwrap_or(text.len())
}

/// Where the quoted text at the head of `text` ends, after its closing
/// quote (the same as its opening one, `"` or `'`, not escaped by `\`):
/// None if it never closes.
fn quoted_end(text: &str) -> Option<usize> {
    let quote = text.chars().next()?;
    let mut escaped = false;
    for (index, c) in text.char_indices().skip(1) {
        match c {
            '\\' if !escaped => escaped = true,
            _ if c == quote && !escaped => return Some(index + c.len_utf8()),
            _ => escaped = false,
        }
    }
    None
}

/// A number, with its unit if any (`3`, `-12`, `1.5ms`).
fn is_number(value: &str) -> bool {
    let number = value.trim_end_matches(char::is_alphabetic);
    !number.is_empty() && number.parse::<f64>().is_ok()
}

/// The characters that make up an address, an e-mail or a token.
fn in_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || ".:@_-+%".contains(c)
}

/// `text`, its words that are an address, an e-mail or a token masked.
fn words_masked(text: &str) -> String {
    let mut masked = String::with_capacity(text.len());
    let mut rest = text;
    // A word never starts with `@` (`//[identifiants]@nas.local`).
    while let Some(start) = rest.find(|c| in_word(c) && c != '@') {
        masked.push_str(&rest[..start]);
        rest = &rest[start..];
        let end = rest.find(|c| !in_word(c)).unwrap_or(rest.len());
        let word = &rest[..end];
        // A sentence may end on the address (« … from 192.0.2.7. »), but
        // `2001:db8::` is one.
        let core = word.trim_end_matches(['.', ':', '-', '_']);
        match (hidden(core), hidden(word)) {
            (Some(hidden), _) => {
                masked.push_str(hidden);
                masked.push_str(&word[core.len()..]);
            }
            (None, Some(hidden)) => masked.push_str(hidden),
            (None, None) => masked.push_str(word),
        }
        rest = &rest[end..];
    }
    masked.push_str(rest);
    masked
}

/// What `word` is replaced by, if it is to be masked.
fn hidden(word: &str) -> Option<&'static str> {
    if is_email(word) {
        Some("[e-mail]")
    } else if is_mac(word) {
        Some("[MAC]")
    } else if is_ip(word) {
        Some("[IP]")
    } else if word.trim_matches('.').contains('.') && is_house_host(without_port(word)) {
        Some("[machine]")
    } else if is_token(word) {
        Some("[jeton]")
    } else {
        None
    }
}

/// An e-mail, its `@` written as such or as `%40` (in a URL).
fn is_email(word: &str) -> bool {
    let word = word.replace("%40", "@");
    word.split_once('@').is_some_and(|(local, domain)| {
        !local.is_empty()
            && domain.contains('.')
            && domain.split('.').all(|part| {
                !part.is_empty() && part.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
            })
    })
}

/// `word` without its port (`:443`), if any.
fn without_port(word: &str) -> &str {
    word.rsplit_once(':')
        .filter(|(_, port)| !port.is_empty() && port.chars().all(|c| c.is_ascii_digit()))
        .map_or(word, |(address, _)| address)
}

/// An address alone, with its zone (`fe80::1%wlan0`), or IPv4 with its
/// port (`192.0.2.7:443`; IPv6 takes brackets, which end the word), with
/// zeros ahead (`192.000.002.007`), or within a name (`192-0-2-7.rev…`,
/// `7.2.0.192.in-addr.arpa`). A version of four numbers (`1.18.0.1`) is
/// an address as well: nothing tells them apart.
fn is_ip(word: &str) -> bool {
    let address = word.split_once('%').map_or(word, |(address, _)| address);
    let labels: Vec<&str> = without_port(word).split('.').collect();
    address.parse::<std::net::IpAddr>().is_ok()
        || four_bytes(&labels)
        || labels
            .iter()
            .any(|label| four_bytes(&label.split('-').collect::<Vec<_>>()))
}

/// Four numbers of 0 to 255 in a row among `parts`.
fn four_bytes(parts: &[&str]) -> bool {
    parts.windows(4).any(|four| {
        four.iter().all(|part| {
            (1..=3).contains(&part.len())
                && part.chars().all(|c| c.is_ascii_digit())
                && part.parse::<u8>().is_ok()
        })
    })
}

/// Six pairs of hexadecimal digits, by `:`, `-`, `_` or `.` (BlueZ:
/// `dev_00_00_5E_00_53_2A`), or twelve digits in a row, one decimal at
/// least.
fn is_mac(word: &str) -> bool {
    let address = word.strip_prefix("dev_").unwrap_or(word);
    let hexadecimal =
        |part: &str, length| part.len() == length && part.chars().all(|c| c.is_ascii_hexdigit());
    [':', '-', '_', '.'].iter().any(|&separator| {
        let pairs: Vec<&str> = address.split(separator).collect();
        pairs.len() == 6 && pairs.iter().all(|pair| hexadecimal(pair, 2))
    }) || (hexadecimal(address, 12) && address.chars().any(|c| c.is_ascii_digit()))
}

/// A run of 24 letters and digits or more, with both: a token of a bot, a
/// key, a password made by a machine (no word of a message looks so).
fn is_token(word: &str) -> bool {
    word.split(['.', ':', '@', '+', '%']).any(|run| {
        run.len() >= 24
            && run.chars().any(|c| c.is_ascii_digit())
            && run.chars().any(|c| c.is_ascii_alphabetic())
    })
}

/// NetworkManager, where nabz-wifi keeps the Wi-Fi networks the rabbit
/// joins. Its names and the reading below repeat a little of
/// `nabz-wifi/src/nm.rs` (`all_settings`, `known_from_settings`): nabz-wifi
/// is a program, not a library, and making it one would bring its portal
/// (askama, hyper) into nabz for three calls. Keep both in step.
const NM: &str = "org.freedesktop.NetworkManager";
const NM_SETTINGS_PATH: &str = "/org/freedesktop/NetworkManager/Settings";
const NM_SETTINGS: &str = "org.freedesktop.NetworkManager.Settings";
const NM_CONNECTION: &str = "org.freedesktop.NetworkManager.Settings.Connection";

/// The longest wait for the networks known, all the calls together: beyond,
/// `/journal` answers with the quoted names masked only.
const NETWORKS_WAIT: Duration = Duration::from_secs(5);

/// The settings of a connection of NetworkManager, by group.
type Settings = HashMap<String, HashMap<String, OwnedValue>>;

/// The Wi-Fi networks known to the rabbit, for [`masked`]: the names of
/// the Wi-Fi connections of NetworkManager ([`network_names`]), read over
/// the system bus, as any user may (no password among them), within
/// [`NETWORKS_WAIT`]. Empty when NetworkManager does not answer (a rabbit
/// on dhcpcd): the quoted names are masked all the same.
pub async fn known_networks() -> Vec<String> {
    let error = match tokio::time::timeout(NETWORKS_WAIT, read_networks()).await {
        Ok(Ok(networks)) => return networks,
        Ok(Err(error)) => format!("{error:#}"),
        Err(_) => format!("no answer within {NETWORKS_WAIT:?}"),
    };
    // Never a name of a network here: neither asked nor in the errors.
    tracing::warn!(
        error,
        "journal: the Wi-Fi networks known not read, only the quoted names masked"
    );
    Vec::new()
}

/// The names of every Wi-Fi connection of NetworkManager, as
/// `nabz-wifi/src/nm.rs` reads them (`all_settings`).
async fn read_networks() -> anyhow::Result<Vec<String>> {
    let bus = Bus::connect().await?;
    let paths: Vec<OwnedObjectPath> = bus
        .call(NM, NM_SETTINGS_PATH, NM_SETTINGS, "ListConnections", &())
        .await?;
    let mut networks = Vec::new();
    for path in paths {
        // One not readable (kept for another user): the others still.
        match bus
            .call::<_, Settings>(NM, path.as_str(), NM_CONNECTION, "GetSettings", &())
            .await
        {
            Ok(settings) => networks.extend(network_names(&settings)),
            Err(error) => {
                tracing::debug!(error = format!("{error:#}"), "journal: connection skipped")
            }
        }
    }
    Ok(networks)
}

/// The names of a Wi-Fi connection that joins a network, as nabz-wifi
/// tells them (`known_from_settings`): its SSID and its name
/// (`connection.id`, often the same), each as the journal may write it
/// ([`written_forms`]). Empty for another connection: Ethernet, or the
/// access point of nabz-wifi (its name is written on the rabbit).
fn network_names(settings: &Settings) -> Vec<String> {
    let joins = setting_text(settings, "connection", "type") == Some("802-11-wireless")
        && setting_text(settings, "802-11-wireless", "mode")
            .is_none_or(|mode| mode == "infrastructure");
    if !joins {
        return Vec::new();
    }
    let ssid = match setting(settings, "802-11-wireless", "ssid") {
        Some(DbusValue::Array(bytes)) => bytes
            .iter()
            .map(|byte| match byte {
                DbusValue::U8(byte) => Some(*byte),
                _ => None,
            })
            .collect::<Option<Vec<u8>>>(),
        _ => None,
    };
    let id = setting_text(settings, "connection", "id").map(str::as_bytes);
    let mut names: Vec<String> = ssid
        .as_deref()
        .into_iter()
        .chain(id)
        .flat_map(written_forms)
        .filter(|name| !name.is_empty())
        .collect();
    names.sort();
    names.dedup();
    names
}

/// The ways the journal may write a name of a network (`bytes`, UTF-8 or
/// not), each once:
/// - as is, on one line ([`one_line`], what is not UTF-8 as U+FFFD);
/// - as Rust debugs it (a field `?ssid` of tracing), without its quotes:
///   `\"`, `\\`, `\t`…;
/// - as wpa_supplicant does (`printf_encode`): `\"`, `\\`, `\t`…, and
///   `\xNN` for each other byte beyond printable ASCII (`Caf\xc3\xa9`).
fn written_forms(bytes: &[u8]) -> Vec<String> {
    let text = String::from_utf8_lossy(bytes);
    let debugged = format!("{text:?}");
    let debugged = debugged[1..debugged.len() - 1].to_owned();
    let mut wpa = String::with_capacity(bytes.len());
    for &byte in bytes {
        match byte {
            b'"' | b'\\' => {
                wpa.push('\\');
                wpa.push(char::from(byte));
            }
            b' '..=b'~' => wpa.push(char::from(byte)),
            b'\n' => wpa.push_str("\\n"),
            b'\r' => wpa.push_str("\\r"),
            b'\t' => wpa.push_str("\\t"),
            0x1b => wpa.push_str("\\e"),
            _ => wpa.push_str(&format!("\\x{byte:02x}")),
        }
    }
    let mut forms = vec![one_line(&text)];
    for form in [debugged, wpa] {
        if !forms.contains(&form) {
            forms.push(form);
        }
    }
    forms
}

/// The value of `key` in the `group` of `settings`.
fn setting<'a>(settings: &'a Settings, group: &str, key: &str) -> Option<&'a DbusValue<'a>> {
    Some(inner(settings.get(group)?.get(key)?))
}

/// The text of `key` in the `group` of `settings`.
fn setting_text<'a>(settings: &'a Settings, group: &str, key: &str) -> Option<&'a str> {
    match setting(settings, group, key)? {
        DbusValue::Str(text) => Some(text.as_str()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::desk::tests::paris;

    /// An entry of journalctl at 2026-12-30 14:05:00 UTC plus `minute`.
    fn line(minute: i64, unit: &str, message: &str) -> String {
        let at = 1_798_639_500_000_000 + minute * 60_000_000;
        serde_json::json!({
            "__REALTIME_TIMESTAMP": at.to_string(),
            "_SYSTEMD_UNIT": unit,
            "MESSAGE": message,
        })
        .to_string()
    }

    #[test]
    fn nothing_to_tell() {
        let zone = paris();
        assert_eq!(text("", &zone, &[]), NOTHING);
        // Lines that are no entry: nothing either.
        assert_eq!(
            text("{\"MESSAGE\":\"sans date\"}\n{\"__REAL", &zone, &[]),
            NOTHING
        );
    }

    #[test]
    fn entries_in_order_for_a_phone() {
        let entries = [
            line(0, "nabz.service", " WARN nabz::people: relay lost"),
            line(1, "nabd-rs.service", "ERROR nabd: ears\nstuck"),
            // What systemd says of a unit: the unit it names.
            serde_json::json!({
                "__REALTIME_TIMESTAMP": "1798639620000000",
                "_SYSTEMD_UNIT": "init.scope",
                "UNIT": "nabweb.service",
                "MESSAGE": "nabweb.service: Failed with result 'exit-code'.",
            })
            .to_string(),
        ]
        .join("\n");
        let expected = text(&entries, &paris(), &[]);
        // Root asks the most recent first.
        let reversed: Vec<&str> = entries.lines().rev().collect();
        assert_eq!(text(&reversed.join("\n"), &paris(), &[]), expected);
        assert_eq!(
            expected,
            "Erreurs et avertissements du lapin des dernières 24 heures, le plus récent en bas :\n\
             \n\
             30/12 15:05, nabz, avertissement :\n\
             nabz::people: relay lost\n\
             \n\
             30/12 15:06, nabd-rs, erreur :\n\
             nabd: ears stuck\n\
             \n\
             30/12 15:07, nabweb :\n\
             nabweb.service: Failed with result 'exit-code'."
        );
        // One entry: the same heading, no count to agree with.
        let one = text(&line(0, "nabz.service", "ERROR x"), &paris(), &[]);
        assert!(one.starts_with(HEADING), "{one}");
    }

    #[test]
    fn the_last_twenty_each_shortened() {
        let long = "x".repeat(MAX_MESSAGE * 3);
        let entries: Vec<String> = (0..30)
            .map(|minute| line(minute, "nabz.service", &format!("WARN {minute} {long}")))
            .collect();
        // The bound of root may cut the last line: left out.
        let answer = text(
            &format!("{}\n{{\"__REALTIME", entries.join("\n")),
            &paris(),
            &[],
        );
        let blocks: Vec<&str> = answer.split("\n\n").collect();
        assert_eq!(blocks.len(), 1 + MAX_LINES);
        assert_eq!(blocks[0], HEADING);
        assert!(blocks[1].contains("\n10 xxx"), "{}", blocks[1]);
        assert!(blocks[MAX_LINES].contains("\n29 xxx"));
        for block in &blocks[1..] {
            let (heading, message) = block.split_once('\n').unwrap_or_default();
            assert!(heading.ends_with(", nabz, avertissement :"), "{heading}");
            assert_eq!(message.chars().count(), MAX_MESSAGE + 1, "{block}");
            assert!(message.ends_with('…'));
        }
        // Bounded for a private message.
        assert!(answer.len() < 5 * 1024, "{}", answer.len());
    }

    #[test]
    fn not_utf8_and_odd_entries() {
        let bytes = serde_json::json!({
            "__REALTIME_TIMESTAMP": "1798639500000000",
            "_SYSTEMD_UNIT": "nabz-wifi.service",
            "MESSAGE": [87, 65, 82, 78, 32, 255],
        })
        .to_string();
        let answer = text(&bytes, &paris(), &[]);
        assert!(
            answer.ends_with("nabz-wifi, avertissement :\n\u{fffd}"),
            "{answer}"
        );
        let no_unit = serde_json::json!({
            "__REALTIME_TIMESTAMP": "1798639500000000",
            "MESSAGE": "ERROR x",
        })
        .to_string();
        assert!(text(&no_unit, &paris(), &[]).ends_with("?, erreur :\nx"));
        // Beyond 4096 bytes, journalctl writes null: the entry is still told.
        let too_long = serde_json::json!({
            "__REALTIME_TIMESTAMP": "1798639500000000",
            "_SYSTEMD_UNIT": "nabz.service",
            "MESSAGE": null,
        })
        .to_string();
        assert!(
            text(&too_long, &paris(), &[]).ends_with("15:05, nabz :\n(message trop long)"),
            "{}",
            text(&too_long, &paris(), &[])
        );
        let no_message = serde_json::json!({
            "__REALTIME_TIMESTAMP": "1798639500000000",
            "MESSAGE": 12,
        })
        .to_string();
        assert_eq!(text(&no_message, &paris(), &[]), NOTHING);
    }

    #[test]
    fn addresses_masked() {
        for (said, shown) in [
            ("connect to 192.0.2.7 failed", "connect to [IP] failed"),
            ("from 192.0.2.7.", "from [IP]."),
            ("http://192.0.2.7:8080/nabz", "http://[IP]/nabz"),
            ("relay [2001:db8::1]:443 lost", "relay [[IP]]:443 lost"),
            ("via fe80::1%wlan0, then 2001:db8::", "via [IP], then [IP]"),
            ("::1 refused", "[IP] refused"),
            // Zeros ahead, a name of reverse DNS.
            ("to 192.000.002.007 and 010.0.0.1", "to [IP] and [IP]"),
            ("host 192-0-2-7.rev.example.net down", "host [IP] down"),
            ("ip-192-0-2-7.eu-west.compute: ok", "[IP]: ok"),
            ("7.2.0.192.in-addr.arpa", "[IP]"),
            // A version of four numbers cannot be told from an address.
            ("version 1.18.0.1", "version [IP]"),
            ("phone 00:00:5E:00:53:2a gone", "phone [MAC] gone"),
            ("phone 00-00-5e-00-53-2A gone", "phone [MAC] gone"),
            (
                "/org/bluez/hci0/dev_00_00_5E_00_53_2A lost",
                "/org/bluez/hci0/[MAC] lost",
            ),
            (
                "speaker 00.00.5e.00.53.2a, 00005E00532A",
                "speaker [MAC], [MAC]",
            ),
            ("mail to lea.martin+nabz@example.org.", "mail to [e-mail]."),
            ("GET /lea.martin%40example.org/x", "GET /[e-mail]/x"),
            (
                "GET /bot42:FAKEtokenFAKEtokenFAKEtoken000000/getUpdates",
                "GET /[jeton]/getUpdates",
            ),
            // The names of the house.
            ("nas.local:8080 refused", "[machine] refused"),
            ("radio.home.arpa, box.lan.", "[machine], [machine]."),
            // The credentials of a URL, before the words.
            (
                "wss://lea:s3cr(e)t@relay.example/x",
                "wss://[identifiants]@relay.example/x",
            ),
            ("http://lea@nas.local/", "http://[identifiants]@[machine]/"),
            // The values of the fields and of the parameters.
            ("peer=192.0.2.7:443 refused", "peer=[valeur] refused"),
            (
                "GET /radio?token=abc&id=12&user=lea",
                "GET /radio?token=[valeur]&id=12&user=[valeur]",
            ),
            (
                "join ssid=\"Maison \\\"Dupont\\\" 5G\" failed",
                "join ssid=[réseau] failed",
            ),
            ("ssid=Livebox-1234, failure", "ssid=[réseau], failure"),
            (
                "people{relay=wss://relay.example}: lost",
                "people{relay=[valeur]}: lost",
            ),
            // The text of an error stays, masked by the words.
            (
                "error=error sending request for url (http://lea:x@192.0.2.7/?key=abc)",
                "error=error sending request for url (http://[identifiants]@[IP]/?key=[valeur])",
            ),
            (
                "error=\"refused by 192.0.2.7, ssid=Maison\"",
                "error=\"refused by [IP], ssid=[réseau]\"",
            ),
        ] {
            assert_eq!(masked(said, &[]), shown, "{said}");
        }
    }

    #[test]
    fn ordinary_words_kept() {
        for said in [
            " WARN nabz::people::letters: relay lost (wss://relay.example), retry in 30 s",
            "version 1.18.0, v1.18.0.1, at 14:05:03, 3 of 4, -12 dB, on 2026-12-30",
            "nabweb.service: Failed with result 'exit-code'.",
            "… a dot alone . or two .. kept",
            "café: la météo d'aujourd'hui @ Paris",
            "a@b, user@localhost, deadbeef, deadbeefcafe",
            "lost=3 elapsed=1.5ms retry=true x == y",
            "",
        ] {
            assert_eq!(masked(said, &[]), said);
        }
    }

    /// The Wi-Fi of the house, written in free text (names made up): the
    /// networks known to the rabbit wherever they are, the others when
    /// quoted as the daemons of the Wi-Fi write them.
    #[test]
    fn wifi_networks_masked() {
        let known = [
            "Maison".to_owned(),
            "Maison Dupont 5G".to_owned(),
            "Chez Léa".to_owned(),
        ];
        for (said, shown) in [
            (
                "wlan0: Trying to associate with SSID 'Maison Dupont 5G'",
                "wlan0: Trying to associate with SSID '[réseau]'",
            ),
            (
                "connected to Maison, at last",
                "connected to [réseau], at last",
            ),
            ("réseau « Chez Léa » perdu", "réseau « [réseau] » perdu"),
            (
                "attempt id=\"Chez Léa\" error=activation of Chez Léa failed",
                "attempt id=[valeur] error=activation of [réseau] failed",
            ),
            // Never within a word.
            (
                "Maisonneuve, maison, Maisons",
                "Maisonneuve, maison, Maisons",
            ),
        ] {
            assert_eq!(masked(said, &known), shown, "{said}");
        }
        for (said, shown) in [
            (
                "wlan0: Trying to associate with SSID 'Café du coin'",
                "wlan0: Trying to associate with SSID '[réseau]'",
            ),
            (
                "policy: auto-activating connection \"Salon\" (a1b2)",
                "policy: auto-activating connection \"[réseau]\" (a1b2)",
            ),
            ("network: 'Salon d\\'été' lost", "network: '[réseau]' lost"),
            (
                "CTRL-EVENT-SSID-TEMP-DISABLED id=0 ssid=\"Salon\" auth_failures=1 reason=WRONG_KEY",
                "CTRL-EVENT-SSID-TEMP-DISABLED id=0 ssid=[réseau] auth_failures=1 reason=[valeur]",
            ),
            ("join ssid='Salon 5G' failed", "join ssid=[réseau] failed"),
            ("attempt id='Salon 5G' failed", "attempt id=[valeur] failed"),
            // Not the name of a network.
            ("the network's name 'x'", "the network's name 'x'"),
            ("connection lost 'now'", "connection lost 'now'"),
            ("unclosed SSID 'Salon", "unclosed SSID 'Salon"),
        ] {
            assert_eq!(masked(said, &[]), shown, "{said}");
        }
        // The entries of /journal, with the networks known.
        let answer = text(
            &line(0, "nabz-wifi.service", "WARN known network Maison failed"),
            &paris(),
            &known,
        );
        assert!(
            answer.ends_with("nabz-wifi, avertissement :\nknown network [réseau] failed"),
            "{answer}"
        );
    }

    /// The names too short or without a letter or a digit are not looked
    /// for alone: the words of the messages stay; the quoted names are
    /// masked all the same.
    #[test]
    fn short_names_left_to_the_quotes() {
        let odd = ["-".to_owned(), ".".to_owned()];
        assert_eq!(masked("2027-01-01 1.5ms", &odd), "2027-01-01 1.5ms");
        let common = ["a".to_owned(), "wifi".to_owned()];
        for said in [
            "nabz-wifi: a network lost",
            "wifi_scan done, a b c",
            "restart nabz-wifi.service",
        ] {
            assert_eq!(masked(said, &common), said, "{said}");
        }
        for (said, shown) in [
            ("the wifi is down", "the [réseau] is down"),
            ("join SSID 'a' failed", "join SSID '[réseau]' failed"),
            ("ssid=a lost", "ssid=[réseau] lost"),
        ] {
            assert_eq!(masked(said, &common), shown, "{said}");
        }
    }

    /// A name with quotes or beyond ASCII, as tracing debugs it (`?ssid`)
    /// or as wpa_supplicant escapes it, in free text: masked all the same.
    #[test]
    fn ssid_debug_escaped_masked() {
        let known = written_forms("Maison \"Léa\" \\ 5G".as_bytes());
        for (said, shown) in [
            (
                r#"error=activation of "Maison \"Léa\" \\ 5G" failed"#,
                r#"error=activation of "[réseau]" failed"#,
            ),
            (
                r#"wlan0: CTRL-EVENT-CONNECTED to Maison \"L\xc3\xa9a\" \\ 5G now"#,
                "wlan0: CTRL-EVENT-CONNECTED to [réseau] now",
            ),
            ("connected to Maison \"Léa\" \\ 5G", "connected to [réseau]"),
        ] {
            assert_eq!(masked(said, &known), shown, "{said}");
        }
    }

    /// The lines of NetworkManager as they are, without the networks known
    /// (NetworkManager did not answer): the quoted names masked.
    #[test]
    fn network_manager_lines_masked_without_the_bus() {
        for (said, shown) in [
            (
                "<warn>  [1767225600.1234] device (wlan0): Activation: failed for connection 'Maison'",
                "<warn>  [1767225600.1234] device (wlan0): Activation: failed for connection '[réseau]'",
            ),
            (
                "<info>  [1767225600.1234] device (wlan0): supplicant: network 'Maison' lost",
                "<info>  [1767225600.1234] device (wlan0): supplicant: network '[réseau]' lost",
            ),
        ] {
            assert_eq!(masked(said, &[]), shown, "{said}");
        }
    }

    /// The names of the connections of NetworkManager: a Wi-Fi client's
    /// SSID and name, nothing of Ethernet nor of the access point.
    #[test]
    fn network_names_of_the_connections() -> anyhow::Result<()> {
        let settings = |kind: &str, mode: Option<&str>, id: &str, ssid: &[u8]| {
            let mut all = Settings::new();
            let mut connection = HashMap::new();
            connection.insert(
                "type".to_owned(),
                OwnedValue::try_from(DbusValue::from(kind))?,
            );
            connection.insert("id".to_owned(), OwnedValue::try_from(DbusValue::from(id))?);
            all.insert("connection".to_owned(), connection);
            let mut wifi = HashMap::new();
            wifi.insert(
                "ssid".to_owned(),
                OwnedValue::try_from(DbusValue::from(ssid.to_vec()))?,
            );
            if let Some(mode) = mode {
                wifi.insert(
                    "mode".to_owned(),
                    OwnedValue::try_from(DbusValue::from(mode))?,
                );
            }
            all.insert("802-11-wireless".to_owned(), wifi);
            anyhow::Ok(all)
        };
        assert_eq!(
            network_names(&settings(
                "802-11-wireless",
                None,
                "Maison",
                b"Maison Dupont\t5G"
            )?),
            // The tab as the journal shows it, and as it is written.
            ["Maison", "Maison Dupont 5G", "Maison Dupont\\t5G"]
        );
        assert_eq!(
            network_names(&settings(
                "802-11-wireless",
                Some("infrastructure"),
                "Chez L\u{e9}a",
                b"Chez L\xc3\xa9a \xff"
            )?),
            // What is not ASCII also as wpa_supplicant writes it.
            [
                "Chez L\\xc3\\xa9a",
                "Chez L\\xc3\\xa9a \\xff",
                "Chez Léa",
                "Chez Léa \u{fffd}"
            ]
        );
        for (kind, mode) in [("802-11-wireless", Some("ap")), ("802-3-ethernet", None)] {
            assert!(
                network_names(&settings(kind, mode, "nabz-wifi-ap", b"Nabaztag-664")?).is_empty()
            );
        }
        Ok(())
    }

    /// Each service writes its level at the head of a line, with neither
    /// date (systemd dates the lines) nor colour: what the pattern of root
    /// looks for. A date or colours would hide every line.
    #[test]
    fn journal_sees_the_alerts_of_each_service() -> anyhow::Result<()> {
        for (binary, main) in [
            ("nabz", include_str!("../main.rs")),
            ("nabd-rs", include_str!("../../nabd-rs/src/main.rs")),
            ("nabweb-rs", include_str!("../../nabweb-rs/src/main.rs")),
            ("nabz-wifi", include_str!("../../nabz-wifi/src/main.rs")),
            ("nabz-bt", include_str!("../../nabz-bt/src/main.rs")),
        ] {
            let format = main
                .split_once("tracing_subscriber::fmt()")
                .and_then(|(_, rest)| rest.split_once(".init()"))
                .map_or("", |(format, _)| format);
            assert!(
                format.contains(".without_time()")
                    && [
                        ".with_ansi(false)",
                        ".with_ansi(std::io::stderr().is_terminal())"
                    ]
                    .iter()
                    .any(|ansi| format.contains(ansi)),
                "{binary}: {format}"
            );
        }
        let script = include_str!("../../paquet/nabz-aide-distance");
        let alerts = script
            .lines()
            .find_map(|line| line.strip_prefix("ALERTES='")?.strip_suffix('\''))
            .unwrap_or_default();
        assert!(alerts.contains("WARN"), "{alerts}");
        let lines = |with_time: bool, with_ansi: bool| {
            let logs = crate::testlogs::Logs::default();
            let writer = logs.clone();
            let format = tracing_subscriber::fmt()
                .with_ansi(with_ansi)
                .with_writer(move || writer.clone());
            let emit = || {
                tracing::warn!(lost = 3, "relay lost");
                tracing::error!(error = "refused", "ears stuck");
            };
            if with_time {
                tracing::subscriber::with_default(format.finish(), emit);
            } else {
                tracing::subscriber::with_default(format.without_time().finish(), emit);
            }
            logs.text()
        };
        let folder = tempfile::tempdir()?;
        let matched = |lines: String| -> anyhow::Result<String> {
            let path = folder.path().join("journal");
            std::fs::write(&path, lines)?;
            let grep = std::process::Command::new("grep")
                .args(["-c", "-E", "-e", alerts])
                .arg(&path)
                .output()?;
            Ok(String::from_utf8_lossy(&grep.stdout).trim().to_owned())
        };
        assert_eq!(matched(lines(false, false))?, "2");
        assert_eq!(matched(lines(true, false))?, "0");
        assert_eq!(matched(lines(false, true))?, "0");
        Ok(())
    }
}
