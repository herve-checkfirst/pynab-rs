//! Health of the rabbit for /etat (Telegram, Nostr): figures read from /proc, /sys and the
//! DietPi files, a few asked of systemd and nabz-upgrade, and their French summary.

use std::fs;
use std::io::Read;
use std::net::{IpAddr, UdpSocket};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use nabclient::supply::Supply;

/// Figures of the rabbit; a figure that cannot be read is `None`.
#[derive(Debug, Default, PartialEq)]
pub struct Health {
    pub uptime_s: Option<u64>,
    pub load: Option<[String; 3]>,
    pub memory_total_kb: Option<u64>,
    pub memory_available_kb: Option<u64>,
    /// The SD card (the file system of the root).
    pub disk: Option<Disk>,
    pub temperature_c: Option<f64>,
    /// Link quality of wlan0, as a percentage (the driver reports it out of 70).
    pub wifi_quality: Option<u32>,
    /// The Pi signals a supply voltage too low (`rpi_volt` sensor of the kernel).
    pub under_voltage: Option<bool>,
    /// What nabd-rs knows of the supply (filled by the caller, [`supply_of`]): the drops
    /// it counted; the sensor alone only covers the last 2 s.
    pub supply: NabdSupply,
    /// The room, from the sensor of the board (filled by the caller): `None` without a
    /// sensor or a measure.
    pub room: Option<RoomFigures>,
    pub hostname: Option<String>,
    /// The local address the rabbit reaches the network with.
    pub address: Option<IpAddr>,
    /// The address of the rabbit on the Internet, that of the home box
    /// (filled by the caller, `nabhttp::stun`): `None` when not found, said
    /// so.
    pub internet_address: Option<IpAddr>,
    /// Whether the clock was set by the network since the start (filled by the caller).
    pub clock_synchronized: Option<bool>,
    /// The units of systemd that failed (empty: all fine).
    pub failed_services: Option<Vec<String>>,
    /// The system, as `/etc/os-release` names it ("Debian GNU/Linux 13 (trixie)").
    pub system: Option<String>,
    /// The model of the Raspberry Pi ("Raspberry Pi Zero 2 W Rev 1.0").
    pub board: Option<String>,
    pub dietpi_version: Option<String>,
    /// Written by DietPi when a new version is available.
    pub dietpi_update: Option<String>,
    pub apt_updates: Option<u32>,
    /// Version of nabz installed (`/opt/nabz/VERSION`, written by its
    /// installation).
    pub nabz_version: Option<String>,
    /// How long ago it was installed (the date of `/opt/nabz/VERSION`), in
    /// seconds: the last upgrade (1.15, for the remote help).
    pub nabz_installed_ago_s: Option<u64>,
    /// A newer version of nabz published (`nabz-upgrade verifier`).
    pub newer_release: Option<String>,
}

/// The room as /etat says it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RoomFigures {
    pub reading: nabclient::climate::Reading,
    /// In °F: the unit of the weather.
    pub fahrenheit: bool,
}

/// What nabd-rs said of the supply.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub enum NabdSupply {
    /// It does not watch it (pynab's nabd, no sensor), or was not asked.
    #[default]
    NotWatched,
    /// It did not answer: the drops it counted are not known.
    NoAnswer,
    /// What it knows.
    Watched(Supply),
}

/// What nabd-rs knows of the supply, from its answer to `gestalt`
/// ([`nabclient::gestalt`]).
pub fn supply_of(gestalt: &anyhow::Result<serde_json::Value>) -> NabdSupply {
    match gestalt {
        Ok(answer) => {
            Supply::of_gestalt(answer).map_or(NabdSupply::NotWatched, NabdSupply::Watched)
        }
        Err(error) => {
            tracing::debug!("supply asked of nabd-rs: {error:#}");
            NabdSupply::NoAnswer
        }
    }
}

/// The space of a file system, in bytes, counted as DietPi counts it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Disk {
    pub total: u64,
    /// Blocks in use: total minus free (the blocks reserved for root count as free).
    pub used: u64,
}

impl Disk {
    /// The share used, in percent of the total, rounded to the nearest (as DietPi shows
    /// it). `None` for an empty file system.
    pub fn percent_used(&self) -> Option<u64> {
        let total = u128::from(self.total);
        if total == 0 {
            return None;
        }
        // At most 100 when used <= total: the conversion only fails on absurd figures.
        u64::try_from((u128::from(self.used) * 100 + total / 2) / total).ok()
    }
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

/// The value of `PRETTY_NAME` in an os-release file, without its quotes.
fn os_name(text: &str) -> Option<String> {
    text.lines()
        .find_map(|line| line.strip_prefix("PRETTY_NAME="))
        .map(|value| value.trim().trim_matches('"').trim_matches('\'').to_owned())
        .filter(|value| !value.is_empty())
}

/// Whether the `rpi_volt` sensor of the kernel (raspberrypi-hwmon) signals a supply
/// voltage too low; `None` off a Raspberry Pi, or for a reading that is neither 0 nor 1
/// (as nabd-rs reads it).
fn under_voltage(root: &Path) -> Option<bool> {
    fs::read_dir(root.join("sys/class/hwmon"))
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .find(|sensor| {
            fs::read_to_string(sensor.join("name")).is_ok_and(|name| name.trim() == "rpi_volt")
        })
        .and_then(|sensor| fs::read_to_string(sensor.join("in0_lcrit_alarm")).ok())
        .and_then(|alarm| match alarm.trim() {
            "0" => Some(false),
            "1" => Some(true),
            _ => None,
        })
}

/// The local address the rabbit reaches the network with. Connecting a UDP socket sends
/// nothing: it only asks the kernel for the route (192.0.2.1 is a documentation address).
pub fn local_address() -> Option<IpAddr> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("192.0.2.1:9").ok()?;
    Some(socket.local_addr().ok()?.ip()).filter(|ip| !ip.is_unspecified())
}

/// The standard output of a program that ended with success within `limit`; past it, the
/// program is killed. For short answers only: an output larger than the pipe (64 KiB)
/// would block the program until the limit.
fn output_within(program: &str, args: &[&str], limit: Duration) -> Option<String> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => {
                let mut text = String::new();
                child.stdout.take()?.read_to_string(&mut text).ok()?;
                return Some(text);
            }
            Ok(None) if start.elapsed() < limit => std::thread::sleep(Duration::from_millis(100)),
            Ok(Some(_)) => return None,
            _ => {
                // Already ended or impossible to kill: nothing more to do.
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

/// The names of the units in `systemctl list-units --plain --no-legend` lines.
fn unit_names(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|line| line.split_whitespace().find(|word| *word != "●"))
        .map(str::to_owned)
        .collect()
}

/// The units of systemd that failed (blocking, a few seconds at most).
pub fn failed_services() -> Option<Vec<String>> {
    let args = [
        "list-units",
        "--state=failed",
        "--plain",
        "--no-legend",
        "--no-pager",
    ];
    output_within("systemctl", &args, Duration::from_secs(5)).map(|text| unit_names(&text))
}

/// The answer of `nabz-upgrade verifier`: `Some(Some(version))` when a newer version is
/// published, `Some(None)` when nabz is up to date, `None` when it is unreadable.
fn release_check(text: &str) -> Option<Option<String>> {
    let value = |key: &str| {
        text.lines()
            .find_map(|line| line.strip_prefix(key)?.strip_prefix('='))
            .map(str::trim)
    };
    match (value("disponible")?, value("etat")?) {
        ("", _) => None,
        (latest, "nouvelle") => Some(Some(latest.to_owned())),
        (_, "a-jour") => Some(None),
        _ => None,
    }
}

const UPGRADE_TOOL: &str = "/opt/nabz/bin/nabz-upgrade";
/// GitHub is asked at most once a day (ten minutes after a failure), as the System page does.
const RELEASE_KEEP: Duration = Duration::from_secs(86_400);
const RELEASE_KEEP_FAILED: Duration = Duration::from_secs(600);
/// The last answer of nabz-upgrade, and when it came.
type ReleaseAnswer = (Instant, Option<Option<String>>);
static RELEASE: Mutex<Option<ReleaseAnswer>> = Mutex::new(None);

/// A newer version of nabz published, if any (blocking: up to 20 s when GitHub is asked).
pub fn newer_release() -> Option<String> {
    let mut last = RELEASE.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((at, answer)) = last.as_ref() {
        let keep = if answer.is_some() {
            RELEASE_KEEP
        } else {
            RELEASE_KEEP_FAILED
        };
        if at.elapsed() < keep {
            return answer.clone().flatten();
        }
    }
    let answer = output_within(UPGRADE_TOOL, &["verifier"], Duration::from_secs(20))
        .and_then(|text| release_check(&text));
    *last = Some((Instant::now(), answer.clone()));
    answer.flatten()
}

/// Where the version of nabz is, under the root of the system.
const NABZ_VERSION: &str = "opt/nabz/VERSION";

/// The version of nabz installed under `root` (`/opt/nabz/VERSION`, written
/// by its installation), if any (blocking).
pub fn installed_version(root: &Path) -> Option<String> {
    read(root, NABZ_VERSION).filter(|text| !text.is_empty())
}

/// The model of the board under `root`, as the device tree names it
/// ("Raspberry Pi Zero 2 W Rev 1.0"), if any (blocking).
pub fn board(root: &Path) -> Option<String> {
    // The device tree ends the model with a NUL byte.
    read(root, "proc/device-tree/model")
        .map(|model| model.trim_end_matches('\0').trim().to_owned())
        .filter(|model| !model.is_empty())
}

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
        disk: rustix::fs::statvfs(root).ok().map(|stats| Disk {
            total: stats.f_blocks.saturating_mul(stats.f_frsize),
            used: stats
                .f_blocks
                .saturating_sub(stats.f_bfree)
                .saturating_mul(stats.f_frsize),
        }),
        temperature_c: read(root, "sys/class/thermal/thermal_zone0/temp")
            .and_then(|text| text.parse::<f64>().ok())
            .map(|millidegrees| millidegrees / 1000.0),
        wifi_quality: read(root, "proc/net/wireless").and_then(|text| wifi_quality(&text)),
        under_voltage: under_voltage(root),
        hostname: read(root, "etc/hostname").filter(|name| !name.is_empty()),
        system: read(root, "etc/os-release").and_then(|text| os_name(&text)),
        board: board(root),
        dietpi_version: read(root, "boot/dietpi/.version").and_then(|text| dietpi_version(&text)),
        dietpi_update: read(root, "run/dietpi/.update_available").filter(|text| !text.is_empty()),
        apt_updates: read(root, "run/dietpi/.apt_updates").and_then(|text| text.parse().ok()),
        nabz_version: installed_version(root),
        // A date in the future (a clock not set yet): none.
        nabz_installed_ago_s: fs::metadata(root.join(NABZ_VERSION))
            .and_then(|metadata| metadata.modified())
            .ok()
            .and_then(|modified| modified.elapsed().ok())
            .map(|ago| ago.as_secs()),
        ..Health::default()
    }
}

/// The causes of a supply voltage too low, as the System page gives them.
const CAUSES: &str = "bloc secteur trop faible, câble trop long ou mauvais contact";

/// A short span (« il y a … », « en … »): minutes under an hour.
fn span_text(seconds: u64) -> String {
    match seconds {
        0..60 => "moins d'une minute".to_owned(),
        60..3600 => format!("{} min", seconds / 60),
        _ => duration(seconds),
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
    match (health.address, &health.hostname) {
        (Some(address), Some(host)) => lines.push(format!("Adresse : {address} ({host}.local)")),
        (Some(address), None) => lines.push(format!("Adresse : {address}")),
        (None, Some(host)) => lines.push(format!("Adresse : {host}.local")),
        (None, None) => {}
    }
    match health.internet_address {
        Some(address) => lines.push(format!(
            "Adresse sur Internet (celle de la box) : {address}"
        )),
        None => lines.push(
            "Adresse sur Internet : introuvable pour l'instant (renvoie /etat plus tard)"
                .to_owned(),
        ),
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
    if let Some(disk) = &health.disk {
        // In GiB, as DietPi shows it, and as the memory is shown in MiB.
        #[allow(clippy::cast_precision_loss)] // display only
        let gib = |bytes: u64| bytes as f64 / f64::from(1_u32 << 30);
        let percent = disk
            .percent_used()
            .map(|percent| format!(" ({percent} %)"))
            .unwrap_or_default();
        lines.push(format!(
            "Carte SD : {:.1} / {:.1} Go utilisés{percent}",
            gib(disk.used),
            gib(disk.total)
        ));
    }
    if let Some(temperature) = health.temperature_c {
        lines.push(format!("Température : {temperature:.0} °C"));
    }
    if let Some(room) = health.room {
        let unit = if room.fahrenheit { "°F" } else { "°C" };
        let temperature =
            nabclient::climate::in_unit(room.reading.room.temperature, room.fahrenheit);
        let settling = if room.reading.settled {
            ""
        } else {
            " (le lapin vient de démarrer : pas encore juste)"
        };
        lines.push(format!(
            "Pièce : {temperature:.0} {unit}, humidité {:.0} %{settling}",
            room.reading.room.humidity
        ));
    }
    // Too low if either reading says so (read a moment apart); ours alone with pynab's
    // nabd.
    let low_now = match (health.supply, health.under_voltage) {
        (NabdSupply::Watched(supply), ours) => Some(supply.low_now || ours == Some(true)),
        (_, ours) => ours,
    };
    match (low_now, health.supply) {
        (Some(true), _) => lines.push(format!("Alimentation : tension trop basse ({CAUSES})")),
        (
            Some(false),
            NabdSupply::Watched(Supply {
                drops: drops @ 1..,
                last_drop_ago_s: Some(ago),
                watched_for_s,
                ..
            }),
        ) => {
            let (span, ago) = (span_text(watched_for_s), span_text(ago));
            let drops = if drops == 1 {
                format!("1 baisse de tension en {span}, il y a {ago}")
            } else {
                format!("{drops} baisses de tension en {span} (la dernière il y a {ago})")
            };
            lines.push(format!(
                "Alimentation : OK maintenant, mais {drops}. Cause probable : {CAUSES}"
            ));
        }
        (Some(false), NabdSupply::NoAnswer) => {
            lines.push("Alimentation : OK pour l'instant (baisses passées inconnues)".to_owned());
        }
        (Some(false), _) => lines.push("Alimentation : OK".to_owned()),
        (None, _) => {}
    }
    if let Some(quality) = health.wifi_quality {
        lines.push(format!("Wi-Fi : {quality} %"));
    }
    match health.clock_synchronized {
        Some(true) => lines.push("Heure : synchronisée".to_owned()),
        Some(false) => lines.push(
            "Heure : pas synchronisée (messages programmés, anniversaires et coucher en attente)"
                .to_owned(),
        ),
        None => {}
    }
    match health.failed_services.as_deref() {
        Some([]) => lines.push("Services : tous actifs".to_owned()),
        Some(failed) => {
            let names: Vec<&str> = failed
                .iter()
                .map(|unit| unit.strip_suffix(".service").unwrap_or(unit))
                .collect();
            lines.push(format!("Services en panne : {}", names.join(", ")));
        }
        None => {}
    }
    if let Some(system) = &health.system {
        lines.push(format!("Système : {system}"));
    }
    if let Some(board) = &health.board {
        lines.push(format!("Carte : {board}"));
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
        let newer = health
            .newer_release
            .as_ref()
            .map(|newer| format!(" ({newer} disponible)"))
            .unwrap_or_default();
        let installed = health
            .nabz_installed_ago_s
            .map(|ago| format!(", installée il y a {}", span_text(ago)))
            .unwrap_or_default();
        lines.push(format!("nabz : {version}{installed}{newer}"));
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
        write(
            root,
            "etc/os-release",
            "NAME=\"Debian GNU/Linux\"\nPRETTY_NAME=\"Debian GNU/Linux 13 (trixie)\"\nID=debian",
        );
        write(
            root,
            "proc/device-tree/model",
            "Raspberry Pi Zero 2 W Rev 1.0\0",
        );
        let health = read_health(root);
        assert_eq!(
            health.system.as_deref(),
            Some("Debian GNU/Linux 13 (trixie)")
        );
        assert_eq!(
            health.board.as_deref(),
            Some("Raspberry Pi Zero 2 W Rev 1.0")
        );
        assert_eq!(health.nabz_version.as_deref(), Some("0.2.0"));
        assert!(health.nabz_installed_ago_s.is_some_and(|ago| ago < 60));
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
            "Système : Debian GNU/Linux 13 (trixie)\nCarte : Raspberry Pi Zero 2 W Rev 1.0\nDietPi",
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
        for absent in [
            "État", "Allumé", "Mémoire", "DietPi", "Wi-Fi", "nabz :", "Système", "Carte :",
        ] {
            assert!(!text.contains(absent), "{absent} présent dans :\n{text}");
        }
    }

    /// The room, in the unit of the weather; said not yet right while the
    /// board warms up; nothing without a sensor.
    #[test]
    fn the_room() {
        use nabclient::climate::{Board, Correction, Reading};
        let reading =
            |settled| Reading::new(Board::new(28.1, 38.45), Correction::default(), settled, 3);
        let line = |room| {
            format_health(
                &Health {
                    room,
                    ..Health::default()
                },
                "Nabz",
                None,
            )
        };
        let celsius = line(Some(RoomFigures {
            reading: reading(true),
            fahrenheit: false,
        }));
        assert!(
            celsius.contains("Pièce : 20 °C, humidité 61 %"),
            "{celsius}"
        );
        assert!(!celsius.contains("pas encore juste"), "{celsius}");
        let fahrenheit = line(Some(RoomFigures {
            reading: reading(false),
            fahrenheit: true,
        }));
        assert!(
            fahrenheit.contains("Pièce : 69 °F, humidité 61 % (le lapin vient de démarrer"),
            "{fahrenheit}"
        );
        assert!(!line(None).contains("Pièce"));
    }

    const GIB: u64 = 1 << 30;

    /// The figures of the report (2026-12-14): DietPi said "3.9 GiB of 14.5 GiB, 27.0%",
    /// where /etat said "11.4 Go libres sur 15.6".
    #[test]
    fn disk_as_dietpi_shows_it() {
        let disk = Disk {
            total: 14_500 * GIB / 1000,
            used: 3_900 * GIB / 1000,
        };
        assert_eq!(disk.percent_used(), Some(27));
        let health = Health {
            disk: Some(disk),
            ..Health::default()
        };
        let text = format_health(&health, "Nabz", None);
        assert!(
            text.contains("Carte SD : 3.9 / 14.5 Go utilisés (27 %)"),
            "{text}"
        );
    }

    #[test]
    fn percent_used_edges() {
        let disk = |used, total| Disk { total, used };
        // Rounded to the nearest.
        assert_eq!(disk(4, 1000).percent_used(), Some(0));
        assert_eq!(disk(5, 1000).percent_used(), Some(1));
        assert_eq!(disk(0, 1000).percent_used(), Some(0));
        assert_eq!(disk(1000, 1000).percent_used(), Some(100));
        assert_eq!(disk(0, 0).percent_used(), None);
        // Large cards do not overflow.
        assert_eq!(disk(u64::MAX / 2, u64::MAX).percent_used(), Some(50));
    }

    #[test]
    fn os_name_forms() {
        assert_eq!(
            os_name("PRETTY_NAME='Raspbian GNU/Linux 11 (bullseye)'").as_deref(),
            Some("Raspbian GNU/Linux 11 (bullseye)")
        );
        assert_eq!(os_name("PRETTY_NAME=DietPi").as_deref(), Some("DietPi"));
        assert_eq!(os_name("PRETTY_NAME=\"\""), None);
        assert_eq!(os_name("NAME=Debian"), None);
    }

    #[test]
    fn power_sensor() {
        let root = tempfile::tempdir().unwrap_or_else(|_| std::process::abort());
        let root = root.path();
        assert_eq!(under_voltage(root), None);
        write(root, "sys/class/hwmon/hwmon0/name", "cpu_thermal\n");
        write(root, "sys/class/hwmon/hwmon1/name", "rpi_volt\n");
        write(root, "sys/class/hwmon/hwmon1/in0_lcrit_alarm", "0\n");
        assert_eq!(under_voltage(root), Some(false));
        write(root, "sys/class/hwmon/hwmon1/in0_lcrit_alarm", "1\n");
        assert_eq!(under_voltage(root), Some(true));
        // Neither 0 nor 1: not known, as for nabd-rs (never « OK »).
        write(root, "sys/class/hwmon/hwmon1/in0_lcrit_alarm", "?\n");
        assert_eq!(under_voltage(root), None);
    }

    #[test]
    fn failed_units() {
        assert!(unit_names("").is_empty());
        assert_eq!(
            unit_names(
                "nabz-bt.service loaded failed failed Bluetooth\n\
                 ● logrotate.service loaded failed failed Rotate log files\n"
            ),
            ["nabz-bt.service", "logrotate.service"]
        );
    }

    #[test]
    fn release_answers() {
        let check = |text| release_check(text);
        assert_eq!(
            check("installee=1.8.0\ndisponible=1.8.1\netat=nouvelle\n"),
            Some(Some("1.8.1".to_owned()))
        );
        assert_eq!(
            check("installee=1.8.0\ndisponible=1.8.0\netat=a-jour"),
            Some(None)
        );
        assert_eq!(check("installee=1.8.0\n"), None);
        assert_eq!(check("disponible=\netat=nouvelle"), None);
        assert_eq!(check("disponible=1.9.0\netat=autre"), None);
    }

    #[test]
    fn drops_of_the_supply() {
        let line = |under_voltage, supply| {
            let health = Health {
                under_voltage,
                supply,
                ..Health::default()
            };
            format_health(&health, "Nabz", None)
                .lines()
                .find(|line| line.starts_with("Alimentation"))
                .map(str::to_owned)
        };
        let watched = |low_now, drops, last_drop_ago_s| {
            NabdSupply::Watched(Supply {
                low_now,
                drops,
                last_drop_ago_s,
                watched_for_s: 5 * 3600,
            })
        };
        assert_eq!(
            line(Some(false), watched(false, 0, None)).as_deref(),
            Some("Alimentation : OK")
        );
        assert_eq!(
            line(Some(false), watched(false, 3, Some(2 * 3600 + 5 * 60))).as_deref(),
            Some(
                "Alimentation : OK maintenant, mais 3 baisses de tension en 5 h 00 (la dernière il y a 2 h 05). Cause probable : bloc secteur trop faible, câble trop long ou mauvais contact"
            )
        );
        assert_eq!(
            line(Some(false), watched(false, 1, Some(12))).as_deref(),
            Some(
                "Alimentation : OK maintenant, mais 1 baisse de tension en 5 h 00, il y a moins d'une minute. Cause probable : bloc secteur trop faible, câble trop long ou mauvais contact"
            )
        );
        let minutes = line(Some(false), watched(false, 2, Some(125))).unwrap_or_default();
        assert!(minutes.contains("(la dernière il y a 2 min)."), "{minutes}");
        // Too low if either reading says so, and nabd-rs's tells without ours.
        let too_low = Some(
            "Alimentation : tension trop basse (bloc secteur trop faible, câble trop long ou mauvais contact)",
        );
        assert_eq!(
            line(Some(false), watched(true, 1, Some(0))).as_deref(),
            too_low
        );
        assert_eq!(
            line(Some(true), watched(false, 0, None)).as_deref(),
            too_low
        );
        assert_eq!(
            line(None, watched(false, 0, None)).as_deref(),
            Some("Alimentation : OK")
        );
        // nabd-rs silent: its drops are not known, which is said.
        assert_eq!(
            line(Some(false), NabdSupply::NoAnswer).as_deref(),
            Some("Alimentation : OK pour l'instant (baisses passées inconnues)")
        );
        // Pynab's nabd: our reading alone.
        assert_eq!(
            line(Some(false), NabdSupply::NotWatched).as_deref(),
            Some("Alimentation : OK")
        );
        assert_eq!(line(None, NabdSupply::NoAnswer), None);
    }

    /// What nabd-rs answers decides the line: its supply, no supply (pynab's nabd), no
    /// answer at all.
    #[tokio::test]
    async fn the_supply_asked_of_nabd() -> anyhow::Result<()> {
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
        /// A fake nabd answering one gestalt with `hardware`.
        async fn nabd(hardware: serde_json::Value) -> anyhow::Result<String> {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
            let address = listener.local_addr()?.to_string();
            tokio::spawn(async move {
                let Ok((stream, _)) = listener.accept().await else {
                    return;
                };
                let (reader, mut writer) = stream.into_split();
                let mut lines = BufReader::new(reader).lines();
                let Ok(Some(line)) = lines.next_line().await else {
                    return;
                };
                let request: serde_json::Value = serde_json::from_str(&line).unwrap_or_default();
                let answer = serde_json::json!({
                    "type": "response",
                    "request_id": request["request_id"],
                    "state": "idle",
                    "hardware": hardware,
                });
                let _ = writer.write_all(format!("{answer}\r\n").as_bytes()).await;
            });
            Ok(address)
        }
        let supply = Supply {
            low_now: false,
            drops: 2,
            last_drop_ago_s: Some(60),
            watched_for_s: 600,
        };
        let address = nabd(serde_json::json!({"supply": supply.to_json()})).await?;
        assert_eq!(
            supply_of(&nabclient::gestalt(&address).await),
            NabdSupply::Watched(supply)
        );
        let address = nabd(serde_json::json!({"model": "2019"})).await?;
        assert_eq!(
            supply_of(&nabclient::gestalt(&address).await),
            NabdSupply::NotWatched
        );
        // A port nobody listens on (bound, then freed).
        let free = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await?
            .local_addr()?
            .to_string();
        assert_eq!(
            supply_of(&nabclient::gestalt(&free).await),
            NabdSupply::NoAnswer
        );
        Ok(())
    }

    #[test]
    fn new_lines() {
        let health = Health {
            hostname: Some("nabaztag-785".to_owned()),
            address: Some(IpAddr::from([192, 0, 2, 20])),
            internet_address: Some(IpAddr::from([192, 0, 2, 77])),
            under_voltage: Some(true),
            clock_synchronized: Some(false),
            failed_services: Some(vec!["nabz-bt.service".to_owned(), "x.timer".to_owned()]),
            nabz_version: Some("1.8.0".to_owned()),
            nabz_installed_ago_s: Some(3 * 86_400 + 7200),
            newer_release: Some("1.8.1".to_owned()),
            ..Health::default()
        };
        let text = format_health(&health, "Nabz", None);
        // The address on the Internet right under the local one.
        assert!(
            text.contains(
                "Adresse : 192.0.2.20 (nabaztag-785.local)\nAdresse sur Internet (celle de la box) : 192.0.2.77\n"
            ),
            "{text}"
        );
        for expected in [
            "Alimentation : tension trop basse",
            "Heure : pas synchronisée",
            "Services en panne : nabz-bt, x.timer",
            "nabz : 1.8.0, installée il y a 3 j 2 h (1.8.1 disponible)",
        ] {
            assert!(text.contains(expected), "{expected} absent de :\n{text}");
        }
        let fine = Health {
            hostname: Some("nabaztag-785".to_owned()),
            under_voltage: Some(false),
            clock_synchronized: Some(true),
            failed_services: Some(Vec::new()),
            ..Health::default()
        };
        let text = format_health(&fine, "Nabz", None);
        for expected in [
            "Adresse : nabaztag-785.local",
            "Adresse sur Internet : introuvable pour l'instant (renvoie /etat plus tard)",
            "Alimentation : OK",
            "Heure : synchronisée",
            "Services : tous actifs",
        ] {
            assert!(text.contains(expected), "{expected} absent de :\n{text}");
        }
    }
}
