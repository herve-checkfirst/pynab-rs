//! Configuration: `/etc/nabz-wifi.conf`, in the syntax of `/etc/comitup.conf`
//! (`key: value` lines, `#` comments), and the identifier of the rabbit that
//! names its access point (`Nabaztag-<nnn>`).

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

/// Default configuration file; `NABZ_WIFI_CONF` replaces it.
pub const CONF_PATH: &str = "/etc/nabz-wifi.conf";
/// Identifier of the rabbit, kept by nabz-wifi.
pub const ID_PATH: &str = "/var/lib/nabz/wifi.json";
/// Identifier written by comitup: read when nabz-wifi has none, so that an
/// installed rabbit keeps the name of its access point.
pub const COMITUP_ID_PATH: &str = "/var/lib/comitup/comitup.json";

/// Longest SSID allowed by 802.11.
pub const SSID_MAX: usize = 32;

#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    /// Name of the access point; `<n>`…`<nnnn>` take the first digits of the
    /// identifier, `<hostname>` the host name (as comitup).
    pub ap_name: String,
    /// Password of the access point (WPA2, 8 characters at least); empty:
    /// open access point, as on the rabbit.
    pub ap_password: String,
    /// Optional script called with HOTSPOT, CONNECTING or CONNECTED.
    pub external_callback: Option<PathBuf>,
    /// Wi-Fi interface; empty: the first Wi-Fi device of NetworkManager.
    pub primary_wifi_device: String,
}

impl Default for Config {
    /// The values of the rabbit's `/etc/comitup.conf`, except the external
    /// callback: nabz-wifi does what `comitup-callback.sh` did.
    fn default() -> Config {
        Config {
            ap_name: "Nabaztag-<nnn>".to_owned(),
            ap_password: String::new(),
            external_callback: None,
            primary_wifi_device: String::new(),
        }
    }
}

impl Config {
    /// Reads `path`; a missing file gives the defaults.
    pub fn load(path: &Path) -> Result<Config> {
        match std::fs::read_to_string(path) {
            Ok(text) => {
                let (config, ignored) = Config::parse(&text);
                for key in ignored {
                    tracing::warn!(%key, file = %path.display(), "unknown key ignored");
                }
                Ok(config)
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                tracing::info!(file = %path.display(), "no configuration file, defaults used");
                Ok(Config::default())
            }
            Err(error) => Err(error).with_context(|| format!("reading {}", path.display())),
        }
    }

    /// Parses the text of a configuration file; returns the keys it ignored.
    pub fn parse(text: &str) -> (Config, Vec<String>) {
        let mut config = Config::default();
        let mut ignored = Vec::new();
        for line in text.lines().map(str::trim) {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((key, value)) = line.split_once(':') else {
                ignored.push(line.to_owned());
                continue;
            };
            let value = value.trim().to_owned();
            match key.trim() {
                "ap_name" => config.ap_name = value,
                "ap_password" => config.ap_password = value,
                "external_callback" => {
                    config.external_callback = (!value.is_empty()).then(|| PathBuf::from(value));
                }
                "primary_wifi_device" => config.primary_wifi_device = value,
                other => ignored.push(other.to_owned()),
            }
        }
        (config, ignored)
    }
}

/// Name of the access point: `<n>`, `<nn>`, `<nnn>`, `<nnnn>` take that many
/// first characters of `id`, `<hostname>` the host name (comitup:
/// `statemgr.expand_ap`). Fails beyond 32 bytes, the limit of an SSID.
pub fn expand_ap_name(template: &str, id: &str, hostname: &str) -> Result<String> {
    let mut name = template.to_owned();
    for width in (1..=4).rev() {
        let prefix: String = id.chars().take(width).collect();
        name = name.replace(&format!("<{}>", "n".repeat(width)), &prefix);
    }
    let name = name.replace("<hostname>", hostname);
    if name.is_empty() || name.len() > SSID_MAX {
        bail!("access point name {name:?}: 1 to {SSID_MAX} bytes expected");
    }
    Ok(name)
}

/// The host name of the rabbit on the network: `nabaztag-<nnn>`, the first
/// three characters of its identifier, like its access point
/// (`Nabaztag-<nnn>`). The only place that makes it (`nabz-wifi hostname`,
/// called by the first boot of the image).
pub fn host_name(id: &str) -> String {
    let prefix: String = id.chars().take(3).collect();
    format!("nabaztag-{}", prefix.to_ascii_lowercase())
}

/// The identifier in a JSON file `{"id": "6646"}` (comitup's format): ASCII
/// letters and digits only, since it goes into the SSID.
pub fn parse_id(text: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    let id = value.get("id")?.as_str()?;
    let valid = !id.is_empty() && id.len() <= 16 && id.chars().all(|c| c.is_ascii_alphanumeric());
    valid.then(|| id.to_owned())
}

/// Where the identifier of the rabbit comes from.
#[derive(Debug, Clone, PartialEq)]
pub enum Id {
    /// nabz-wifi's own file.
    Own(String),
    /// comitup's file (nabz-wifi has none yet): the same access point name.
    Comitup(String),
    /// Neither.
    None,
}

/// The identifier of the rabbit, read only: nabz-wifi's own file, else
/// comitup's.
pub fn find_id(own: &Path, comitup: &Path) -> Id {
    match (read_id(own), read_id(comitup)) {
        (Some(id), _) => Id::Own(id),
        (None, Some(id)) => Id::Comitup(id),
        (None, None) => Id::None,
    }
}

/// The identifier of the rabbit (`find_id`), else a new random one (4
/// digits, as comitup); saved in `own` when it was not there, written next
/// to it then renamed, on disk: a power cut never leaves half a file (the
/// name of the rabbit would change at the next boot).
pub fn load_id(own: &Path, comitup: &Path) -> Result<String> {
    let id = match find_id(own, comitup) {
        Id::Own(id) => return Ok(id),
        Id::Comitup(id) => {
            tracing::info!(%id, file = %comitup.display(), "identifier taken from comitup");
            id
        }
        Id::None => fastrand::u32(1000..10000).to_string(),
    };
    if let Some(parent) = own.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("creating {}", parent.display()))?;
    }
    let text = serde_json::json!({ "id": id }).to_string() + "\n";
    let new = own.with_extension("json.nouveau");
    std::fs::File::create(&new)
        .and_then(|mut file| {
            std::io::Write::write_all(&mut file, text.as_bytes())?;
            file.sync_all()
        })
        .and_then(|()| std::fs::rename(&new, own))
        .with_context(|| format!("writing {}", own.display()))?;
    Ok(id)
}

/// The identifier in `path`, if it holds a valid one.
pub fn read_id(path: &Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    let id = parse_id(&text);
    if id.is_none() {
        tracing::warn!(file = %path.display(), "invalid identifier ignored");
    }
    id
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rabbit_s_comitup_conf() {
        let text = "# comment\nweb_service: nginx.service\nap_name: Nabaztag-<nnn>\n\
                    service_name: Nabaztag\nexternal_callback: /opt/pynab/comitup-callback.sh\n";
        let (config, ignored) = Config::parse(text);
        assert_eq!(config.ap_name, "Nabaztag-<nnn>");
        assert_eq!(
            config.external_callback,
            Some(PathBuf::from("/opt/pynab/comitup-callback.sh"))
        );
        // nginx is the web service of the rabbit: not configurable.
        assert_eq!(ignored, ["web_service", "service_name"]);
    }

    #[test]
    fn defaults_and_empty_values() {
        assert_eq!(Config::parse("").0, Config::default());
        let (config, ignored) = Config::parse("external_callback:\nnonsense\n");
        assert_eq!(config.external_callback, None);
        assert_eq!(ignored, ["nonsense"]);
    }

    #[test]
    fn a_value_may_contain_a_colon() {
        let (config, _) = Config::parse("ap_password: a:b:c\n");
        assert_eq!(config.ap_password, "a:b:c");
    }

    #[test]
    fn access_point_names() -> Result<()> {
        assert_eq!(
            expand_ap_name("Nabaztag-<nnn>", "6646", "lapin")?,
            "Nabaztag-664"
        );
        assert_eq!(expand_ap_name("N-<n>-<nnnn>", "6646", "lapin")?, "N-6-6646");
        assert_eq!(
            expand_ap_name("<hostname>-<nn>", "6646", "lapin")?,
            "lapin-66"
        );
        assert_eq!(expand_ap_name("Nabaztag", "6646", "lapin")?, "Nabaztag");
        assert!(expand_ap_name("<hostname>", "1", &"x".repeat(33)).is_err());
        assert!(expand_ap_name("<hostname>", "1", "").is_err());
        Ok(())
    }

    #[test]
    fn host_names() {
        assert_eq!(host_name("6646"), "nabaztag-664");
        assert_eq!(host_name("Ab9"), "nabaztag-ab9");
        assert_eq!(host_name("12"), "nabaztag-12");
    }

    #[test]
    fn identifiers() {
        assert_eq!(parse_id(r#"{"id": "6646"}"#), Some("6646".to_owned()));
        assert_eq!(parse_id(r#"{"id": "66 46"}"#), None);
        assert_eq!(parse_id(r#"{"id": "<script>"}"#), None);
        assert_eq!(parse_id(r#"{"id": 6646}"#), None);
        assert_eq!(parse_id(r#"{"id": ""}"#), None);
        assert_eq!(parse_id("not json"), None);
    }

    #[test]
    fn the_identifier_of_comitup_is_kept() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let own = dir.path().join("nabz/wifi.json");
        let comitup = dir.path().join("comitup.json");
        std::fs::write(&comitup, r#"{"id": "6646"}"#)?;
        assert_eq!(find_id(&own, &comitup), Id::Comitup("6646".to_owned()));
        assert_eq!(load_id(&own, &comitup)?, "6646");
        assert_eq!(find_id(&own, &comitup), Id::Own("6646".to_owned()));
        assert_eq!(
            parse_id(&std::fs::read_to_string(&own)?),
            Some("6646".to_owned())
        );
        // Ours wins afterwards, even if comitup's changes.
        std::fs::write(&comitup, r#"{"id": "1234"}"#)?;
        assert_eq!(load_id(&own, &comitup)?, "6646");
        Ok(())
    }

    #[test]
    fn a_new_identifier_without_comitup() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let own = dir.path().join("wifi.json");
        let id = load_id(&own, &dir.path().join("absent.json"))?;
        assert_eq!(id.len(), 4);
        assert!(id.chars().all(|c| c.is_ascii_digit()));
        assert_eq!(load_id(&own, &dir.path().join("absent.json"))?, id);
        assert!(!dir.path().join("wifi.json.nouveau").exists());
        Ok(())
    }
}
