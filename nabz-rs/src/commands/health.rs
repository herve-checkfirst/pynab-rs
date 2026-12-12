//! Health of the rabbit for /etat (Telegram, Nostr): figures read from /proc, /sys and the
//! DietPi files, and their French summary.

use std::fs;
use std::path::Path;

/// Figures of the rabbit; a figure that cannot be read is `None`.
#[derive(Debug, Default, PartialEq)]
pub struct Health {
    pub uptime_s: Option<u64>,
    pub load: Option<[String; 3]>,
    pub memory_total_kb: Option<u64>,
    pub memory_available_kb: Option<u64>,
    /// SD card: (total, free) in bytes.
    pub disk: Option<(u64, u64)>,
    pub temperature_c: Option<f64>,
    /// Link quality of wlan0, as a percentage (the driver reports it out of 70).
    pub wifi_quality: Option<u32>,
    pub dietpi_version: Option<String>,
    /// Written by DietPi when a new version is available.
    pub dietpi_update: Option<String>,
    pub apt_updates: Option<u32>,
    /// Version of nabz installed (`/opt/nabz/VERSION`, written by its
    /// installation).
    pub nabz_version: Option<String>,
}

fn read(root: &Path, path: &str) -> Option<String> {
    fs::read_to_string(root.join(path))
        .ok()
        .map(|text| text.trim().to_owned())
}

fn meminfo(text: &str, key: &str) -> Option<u64> {
    text.lines()
        .find_map(|line| line.strip_prefix(key)?.strip_prefix(':'))
        .and_then(|rest| rest.split_whitespace().next()?.parse().ok())
}

fn wifi_quality(text: &str) -> Option<u32> {
    let line = text
        .lines()
        .find(|line| line.trim_start().starts_with("wlan0:"))?;
    let quality: f64 = line
        .split_whitespace()
        .nth(2)?
        .trim_end_matches('.')
        .parse()
        .ok()?;
    // Bounded 0-100: the cast cannot truncate.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    Some((quality * 100.0 / 70.0).round().clamp(0.0, 100.0) as u32)
}

fn dietpi_version(text: &str) -> Option<String> {
    let value = |key: &str| {
        text.lines()
            .find_map(|line| line.strip_prefix(key)?.strip_prefix('='))
            .map(|value| value.trim_matches('\'').to_owned())
    };
    Some(format!(
        "{}.{}.{}",
        value("G_DIETPI_VERSION_CORE")?,
        value("G_DIETPI_VERSION_SUB")?,
        value("G_DIETPI_VERSION_RC")?
    ))
}

/// Where the version of nabz is, under the root of the system.
const NABZ_VERSION: &str = "opt/nabz/VERSION";

/// Reads the figures under `root`, the root of the system (blocking).
pub fn read_health(root: &Path) -> Health {
    let meminfo_text = read(root, "proc/meminfo").unwrap_or_default();
    Health {
        uptime_s: read(root, "proc/uptime")
            .and_then(|text| text.split_whitespace().next()?.parse::<f64>().ok())
            .map(|seconds| seconds as u64),
        load: read(root, "proc/loadavg").and_then(|text| {
            let mut fields = text.split_whitespace().map(str::to_owned);
            Some([fields.next()?, fields.next()?, fields.next()?])
        }),
        memory_total_kb: meminfo(&meminfo_text, "MemTotal"),
        memory_available_kb: meminfo(&meminfo_text, "MemAvailable"),
        disk: rustix::fs::statvfs(root).ok().map(|stats| {
            (
                stats.f_blocks * stats.f_frsize,
                stats.f_bavail * stats.f_frsize,
            )
        }),
        temperature_c: read(root, "sys/class/thermal/thermal_zone0/temp")
            .and_then(|text| text.parse::<f64>().ok())
            .map(|millidegrees| millidegrees / 1000.0),
        wifi_quality: read(root, "proc/net/wireless").and_then(|text| wifi_quality(&text)),
        dietpi_version: read(root, "boot/dietpi/.version").and_then(|text| dietpi_version(&text)),
        dietpi_update: read(root, "run/dietpi/.update_available").filter(|text| !text.is_empty()),
        apt_updates: read(root, "run/dietpi/.apt_updates").and_then(|text| text.parse().ok()),
        nabz_version: read(root, NABZ_VERSION).filter(|text| !text.is_empty()),
    }
}

fn duration(seconds: u64) -> String {
    let (days, hours, minutes) = (
        seconds / 86_400,
        seconds % 86_400 / 3600,
        seconds % 3600 / 60,
    );
    if days > 0 {
        format!("{days} j {hours} h")
    } else {
        format!("{hours} h {minutes:02}")
    }
}

fn state_name(state: &str) -> &str {
    match state {
        "idle" => "réveillé",
        "asleep" => "endormi",
        "playing" => "en train de jouer",
        "recording" => "à l'écoute",
        "interactive" => "occupé",
        other => other,
    }
}

/// The French text of `/etat` (Telegram, Nostr).
pub fn format_health(health: &Health, name: &str, state: Option<&str>) -> String {
    let mut lines = vec![format!("🐰 {name}")];
    if let Some(state) = state {
        lines.push(format!("État : {}", state_name(state)));
    }
    if let Some(uptime) = health.uptime_s {
        lines.push(format!("Allumé depuis : {}", duration(uptime)));
    }
    if let Some(load) = &health.load {
        lines.push(format!("Charge : {}", load.join(" / ")));
    }
    if let (Some(total), Some(available)) = (health.memory_total_kb, health.memory_available_kb) {
        lines.push(format!(
            "Mémoire : {} / {} Mo utilisés",
            total.saturating_sub(available) / 1024,
            total / 1024
        ));
    }
    if let Some((total, free)) = health.disk {
        #[allow(clippy::cast_precision_loss)] // display only
        let (total, free) = (total as f64 / 1e9, free as f64 / 1e9);
        lines.push(format!("Carte SD : {free:.1} Go libres sur {total:.1}"));
    }
    if let Some(temperature) = health.temperature_c {
        lines.push(format!("Température : {temperature:.0} °C"));
    }
    if let Some(quality) = health.wifi_quality {
        lines.push(format!("Wi-Fi : {quality} %"));
    }
    if let Some(version) = &health.dietpi_version {
        let update = health
            .dietpi_update
            .as_ref()
            .map(|update| format!(" (mise à jour disponible : {update})"))
            .unwrap_or_default();
        lines.push(format!("DietPi {version}{update}"));
    }
    if let Some(count) = health.apt_updates.filter(|count| *count > 0) {
        lines.push(format!("Paquets à mettre à jour : {count}"));
    }
    if let Some(version) = &health.nabz_version {
        lines.push(format!("nabz : {version}"));
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(root: &Path, path: &str, content: &str) {
        let path = root.join(path);
        fs::create_dir_all(path.parent().unwrap_or(root)).unwrap_or_default();
        fs::write(path, content).unwrap_or_default();
    }

    #[test]
    fn read_and_format() {
        let root = tempfile::tempdir().unwrap_or_else(|_| std::process::abort());
        let root = root.path();
        write(root, "proc/uptime", "93784.5 100.0");
        write(root, "proc/loadavg", "1.10 1.36 1.38 1/175 22249");
        write(
            root,
            "proc/meminfo",
            "MemTotal: 438000 kB\nMemAvailable: 238000 kB",
        );
        write(root, "sys/class/thermal/thermal_zone0/temp", "50800");
        write(
            root,
            "proc/net/wireless",
            "h\nh\n wlan0: 0000   63.  -40.  -256",
        );
        write(
            root,
            "boot/dietpi/.version",
            "G_DIETPI_VERSION_CORE=9\nG_DIETPI_VERSION_SUB=20\nG_DIETPI_VERSION_RC=2",
        );
        write(root, "run/dietpi/.apt_updates", "4");
        write(root, "opt/nabz/VERSION", "0.2.0\n");
        let health = read_health(root);
        assert_eq!(health.nabz_version.as_deref(), Some("0.2.0"));
        assert_eq!(health.wifi_quality, Some(90));
        assert_eq!(health.dietpi_version.as_deref(), Some("9.20.2"));
        assert_eq!(health.dietpi_update, None);
        let text = format_health(&health, "Nabz", Some("asleep"));
        for expected in [
            "État : endormi",
            "Allumé depuis : 1 j 2 h",
            "Mémoire : 195 / 427 Mo",
            "Température : 51 °C",
            "DietPi 9.20.2",
            "Paquets à mettre à jour : 4",
            "nabz : 0.2.0",
        ] {
            assert!(text.contains(expected), "{expected} absent de :\n{text}");
        }
    }

    #[test]
    fn missing_files() {
        let root = tempfile::tempdir().unwrap_or_else(|_| std::process::abort());
        let health = read_health(root.path());
        // The disk of the temporary folder is always read.
        assert_eq!(
            health,
            Health {
                disk: health.disk,
                ..Health::default()
            }
        );
        let text = format_health(&health, "Nabz", None);
        for absent in ["État", "Allumé", "Mémoire", "DietPi", "Wi-Fi", "nabz :"] {
            assert!(!text.contains(absent), "{absent} présent dans :\n{text}");
        }
    }
}
