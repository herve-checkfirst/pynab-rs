//! `nabd-rs boot start|stop`: what pynab's nabboot did (nabboot/nabboot.py),
//! run by nabboot.service at boot and by the shutdown hook
//! (/lib/systemd/system-shutdown/nabboot) at the very end of a halt.
//!
//! - start: the system LED of the Pi (ACT) off, the five LEDs magenta,
//!   then, if no NFC/RFID driver has found its reader, the driver of the
//!   reader on the I2C bus enabled in /boot/config.txt, and a reboot (LEDs
//!   blue);
//! - stop: the five LEDs off.
//!
//! The decisions are pure functions (`act_led`, `switch_overlay`,
//! `reader_of`), tested without hardware.

use std::fs::File;
use std::path::Path;

use anyhow::{Context, Result};

use crate::hw::leds::{BLACK, Rgb};

/// Colour of the five LEDs at boot: magenta, as pynab.
pub const BOOT: Rgb = (255, 0, 255);
/// Colour of the five LEDs at shutdown: off.
pub const SHUTDOWN: Rgb = BLACK;
/// Colour of the five LEDs before the reboot that switches the reader's
/// driver: blue.
pub const SWITCHING: Rgb = (0, 0, 255);

const CONFIG_TXT: &str = "/boot/config.txt";
/// Copy of config.txt kept before it is modified.
const CONFIG_BACKUP: &str = "/boot/config.txt.nabz-bak";
/// The new config.txt, written then renamed (same FAT filesystem).
const CONFIG_TEMPORARY: &str = "/boot/config.txt.nabz-tmp";
/// Absolute path: nabboot.service runs before PATH matters.
const REBOOT: &str = "/sbin/reboot";
/// Devices of the two NFC/RFID drivers: one of them loaded and found its reader.
const READER_DEVICES: [&str; 2] = ["/dev/nfc0", "/dev/rfid0"];
/// I2C bus of the reader and its address (both readers).
const I2C_BUS: &str = "/dev/i2c-1";
const I2C_ADDRESS: u16 = 0x50;
/// Register of the ST25R3916 holding its identity.
const ST25R391X_IDENTITY_REGISTER: u8 = 0x7F;
/// Identity of the ST25R3916 (chip type and revision).
const ST25R391X_IDENTITY: u8 = 0b0010_1010;
/// Register of the CR14 read to detect it (its parameter register).
const CR14_PROBE_REGISTER: u8 = 0;
/// Value of that register on a CR14 after reset.
const CR14_PROBE_VALUE: u8 = 0;

/// The system LED: its name in /sys/class/leds, and the brightness that
/// turns it off.
#[derive(Debug, PartialEq, Eq)]
pub struct ActLed {
    pub name: &'static str,
    pub brightness: &'static str,
}

/// From the kernel release (`uname -r`, e.g. "5.15.84+"): `ACT` from
/// kernel 6, `led0` before; brightness 0 from kernel 5 (255 before: the LED
/// was inverted). None if the release does not start with a number.
pub fn act_led(release: &str) -> Option<ActLed> {
    let digits: String = release.chars().take_while(char::is_ascii_digit).collect();
    let major: u32 = digits.parse().ok()?;
    Some(ActLed {
        name: if major >= 6 { "ACT" } else { "led0" },
        brightness: if major >= 5 { "0" } else { "255" },
    })
}

/// The two readers, and their device tree overlays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reader {
    /// NFC card of 2022.
    St25r391x,
    /// RFID card of 2019.
    Cr14,
}

impl Reader {
    pub fn overlay(self) -> &'static str {
        match self {
            Reader::St25r391x => "st25r391x",
            Reader::Cr14 => "cr14",
        }
    }

    fn other(self) -> Reader {
        match self {
            Reader::St25r391x => Reader::Cr14,
            Reader::Cr14 => Reader::St25r391x,
        }
    }
}

/// The reader on the bus, from two register reads at 0x50 (None: read
/// failed): the identity register of the ST25R3916, the probe register of
/// the CR14. The ST25R391x is tried first, as pynab.
pub fn reader_of(st25r391x_identity: Option<u8>, cr14_probe: Option<u8>) -> Option<Reader> {
    if st25r391x_identity == Some(ST25R391X_IDENTITY) {
        Some(Reader::St25r391x)
    } else if cr14_probe == Some(CR14_PROBE_VALUE) {
        Some(Reader::Cr14)
    } else {
        None
    }
}

/// Whether `line` (line ending included) is `dtoverlay=<overlay>`, with or
/// without parameters: the name must be followed by `,`, the end of the
/// line or the end of the file (`dtoverlay=cr14xyz` is another overlay).
fn enables(line: &str, overlay: &str) -> bool {
    line.strip_prefix("dtoverlay=")
        .and_then(|rest| rest.strip_prefix(overlay))
        .is_some_and(|rest| rest.is_empty() || rest.starts_with([',', '\r', '\n']))
}

/// config.txt with the overlay of `reader` enabled and the other one
/// commented out; None if nothing changes. Same edits as pynab: a
/// commented `#dtoverlay=<reader>` line is uncommented, a missing one
/// appended after a blank line. Unlike pynab:
/// - the parameters of the lines (`dtoverlay=cr14,speed=1`) are kept;
/// - the other overlay is also commented out when the line is appended
///   (pynab left both enabled, and needed a second reboot);
/// - if the file ends in a conditional section (`[pi4]`…), the appended
///   line goes under an `[all]` added before it, so that it applies;
/// - the line endings (CRLF) of the file are kept.
///
/// Indented lines are left as they are (the firmware does not read them
/// as `dtoverlay`).
pub fn switch_overlay(config: &str, reader: Reader) -> Option<String> {
    let enabled = reader.overlay();
    let disabled = reader.other().overlay();
    let mut found = false;
    let mut modified = false;
    let mut lines: Vec<String> = Vec::new();
    let mut last_section: Option<&str> = None;
    for line in config.split_inclusive('\n') {
        let uncommented = line.strip_prefix('#');
        if enables(line, enabled) {
            found = true;
            lines.push(line.to_owned());
        } else if let Some(uncommented) = uncommented.filter(|rest| enables(rest, enabled)) {
            found = true;
            modified = true;
            lines.push(uncommented.to_owned());
        } else if enables(line, disabled) {
            modified = true;
            lines.push(format!("#{line}"));
        } else {
            lines.push(line.to_owned());
        }
        if line.starts_with('[') {
            last_section = Some(line.trim_end());
        }
    }
    if !found {
        let eol = if config.contains("\r\n") {
            "\r\n"
        } else {
            "\n"
        };
        let section = match last_section {
            Some(section) if !section.eq_ignore_ascii_case("[all]") => format!("[all]{eol}"),
            _ => String::new(),
        };
        lines.push(format!("{eol}{section}dtoverlay={enabled}{eol}"));
        modified = true;
    }
    modified.then(|| lines.concat())
}

/// `nabd-rs boot start`: the system LED off, the LEDs magenta, the driver
/// of the reader. The LEDs are not fatal: the reader matters more.
pub fn start() -> Result<()> {
    if let Err(error) = system_led_off() {
        tracing::warn!("system LED: {error:#}");
    }
    set_leds_or_warn(BOOT);
    configure_reader()
}

/// `nabd-rs boot stop`: the LEDs off. The system LED is left alone: it
/// blinks anyway after the halt.
pub fn stop() -> Result<()> {
    set_leds(SHUTDOWN)
}

/// The five LEDs in one colour; the strip is released at once (the LEDs
/// keep their colour), before nabd-rs opens it.
fn set_leds(colour: Rgb) -> Result<()> {
    let mut leds = ws281x_sys::Leds::open().context("opening the LEDs (root? /dev/mem)")?;
    for index in 0..ws281x_sys::COUNT {
        leds.set(index, colour).context("setting a LED")?;
    }
    leds.show().context("showing the LEDs")?;
    Ok(())
}

fn set_leds_or_warn(colour: Rgb) {
    if let Err(error) = set_leds(colour) {
        tracing::warn!("LEDs: {error:#}");
    }
}

fn system_led_off() -> Result<()> {
    let release = rustix::system::uname();
    let release = release.release().to_string_lossy();
    let led = act_led(&release).with_context(|| format!("kernel release {release:?}"))?;
    let base = Path::new("/sys/class/leds").join(led.name);
    for (file, value) in [("trigger", "none"), ("brightness", led.brightness)] {
        let path = base.join(file);
        std::fs::write(&path, value).with_context(|| format!("writing {}", path.display()))?;
    }
    Ok(())
}

/// Register of the device at 0x50 on the I2C bus (SMBus read byte data);
/// None if the bus or the device does not answer.
fn read_register(register: u8) -> Option<u8> {
    use i2cdev::core::I2CDevice;
    let mut device = i2cdev::linux::LinuxI2CDevice::new(I2C_BUS, I2C_ADDRESS).ok()?;
    device.smbus_read_byte_data(register).ok()
}

/// The NFC and RFID drivers conflict: only one overlay may be enabled. If
/// neither found its reader, the one on the bus is enabled, and the rabbit
/// reboots.
fn configure_reader() -> Result<()> {
    if READER_DEVICES
        .iter()
        .any(|device| Path::new(device).exists())
    {
        return Ok(());
    }
    let identity = read_register(ST25R391X_IDENTITY_REGISTER);
    let Some(reader) = reader_of(identity, read_register(CR14_PROBE_REGISTER)) else {
        tracing::info!("no NFC or RFID reader on the I2C bus");
        return Ok(());
    };
    let config =
        std::fs::read_to_string(CONFIG_TXT).with_context(|| format!("reading {CONFIG_TXT}"))?;
    let Some(new) = switch_overlay(&config, reader) else {
        return Ok(());
    };
    replace_file(
        Path::new(CONFIG_TXT),
        Path::new(CONFIG_BACKUP),
        Path::new(CONFIG_TEMPORARY),
        &new,
    )?;
    tracing::info!(
        overlay = reader.overlay(),
        "reader driver switched, rebooting"
    );
    set_leds_or_warn(SWITCHING);
    let status = std::process::Command::new(REBOOT)
        .status()
        .with_context(|| format!("running {REBOOT}"))?;
    anyhow::ensure!(status.success(), "{REBOOT}: {status}");
    Ok(())
}

/// Replaces `path` by `content` without ever leaving it half written (a
/// power cut on the FAT /boot would leave the rabbit unbootable): a copy
/// of the old file in `backup`, the new one written and synced in
/// `temporary` (same directory), renamed over `path`, the directory synced.
fn replace_file(path: &Path, backup: &Path, temporary: &Path, content: &str) -> Result<()> {
    use std::io::Write;
    std::fs::copy(path, backup).with_context(|| format!("copying to {}", backup.display()))?;
    File::open(backup)
        .and_then(|file| file.sync_all())
        .with_context(|| format!("syncing {}", backup.display()))?;
    let mut file =
        File::create(temporary).with_context(|| format!("creating {}", temporary.display()))?;
    file.write_all(content.as_bytes())
        .and_then(|()| file.sync_all())
        .with_context(|| format!("writing {}", temporary.display()))?;
    drop(file);
    std::fs::rename(temporary, path).with_context(|| format!("renaming to {}", path.display()))?;
    let directory = path.parent().unwrap_or(Path::new("."));
    // The rename is done; a filesystem that cannot sync a directory only
    // delays it (the reboot syncs anyway).
    if let Err(error) = File::open(directory).and_then(|directory| directory.sync_all()) {
        tracing::warn!("syncing {}: {error}", directory.display());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn led_systeme_selon_le_noyau() {
        let led = |name, brightness| Some(ActLed { name, brightness });
        assert_eq!(act_led("6.1.21+"), led("ACT", "0"));
        assert_eq!(act_led("5.15.84+"), led("led0", "0"));
        assert_eq!(act_led("4.19.66+"), led("led0", "255"));
        assert_eq!(act_led("10.0"), led("ACT", "0"));
        assert_eq!(act_led("rpi"), None);
        assert_eq!(act_led(""), None);
    }

    #[test]
    fn lecteur_sur_le_bus() {
        assert_eq!(reader_of(Some(0x2A), Some(0)), Some(Reader::St25r391x));
        assert_eq!(reader_of(Some(0x2A), None), Some(Reader::St25r391x));
        assert_eq!(reader_of(Some(0x2B), Some(0)), Some(Reader::Cr14));
        assert_eq!(reader_of(None, Some(0)), Some(Reader::Cr14));
        assert_eq!(reader_of(Some(0), Some(1)), None);
        assert_eq!(reader_of(None, Some(1)), None);
        assert_eq!(reader_of(None, None), None);
    }

    #[test]
    fn overlay_deja_actif() {
        let config = "dtparam=i2c_arm=on\ndtoverlay=st25r391x\n#dtoverlay=cr14\n";
        assert_eq!(switch_overlay(config, Reader::St25r391x), None);
    }

    #[test]
    fn overlay_decommente_et_autre_commente() {
        let config = "a=1\ndtoverlay=cr14\n#dtoverlay=st25r391x\nb=2";
        assert_eq!(
            switch_overlay(config, Reader::St25r391x).as_deref(),
            Some("a=1\n#dtoverlay=cr14\ndtoverlay=st25r391x\nb=2")
        );
    }

    #[test]
    fn overlay_absent_ajoute_a_la_fin() {
        // Appended after a blank line, the other overlay commented out.
        let config = "a=1\ndtoverlay=st25r391x\n";
        assert_eq!(
            switch_overlay(config, Reader::Cr14).as_deref(),
            Some("a=1\n#dtoverlay=st25r391x\n\ndtoverlay=cr14\n")
        );
        assert_eq!(
            switch_overlay("", Reader::St25r391x).as_deref(),
            Some("\ndtoverlay=st25r391x\n")
        );
    }

    #[test]
    fn autre_overlay_seul_commente() {
        let config = "dtoverlay=cr14\ndtoverlay=st25r391x,speed=1\n";
        assert_eq!(
            switch_overlay(config, Reader::Cr14).as_deref(),
            Some("dtoverlay=cr14\n#dtoverlay=st25r391x,speed=1\n")
        );
    }

    #[test]
    fn overlay_crlf_preserve() {
        let config = "a=1\r\ndtoverlay=cr14\r\n#dtoverlay=st25r391x\r\n";
        assert_eq!(
            switch_overlay(config, Reader::St25r391x).as_deref(),
            Some("a=1\r\n#dtoverlay=cr14\r\ndtoverlay=st25r391x\r\n")
        );
        assert_eq!(
            switch_overlay("a=1\r\n", Reader::Cr14).as_deref(),
            Some("a=1\r\n\r\ndtoverlay=cr14\r\n")
        );
    }

    #[test]
    fn overlay_nom_exact() {
        // cr14xyz is another overlay: neither enabled nor commented out.
        let config = "dtoverlay=cr14xyz\n#dtoverlay=st25r391xb\n";
        assert_eq!(
            switch_overlay(config, Reader::St25r391x).as_deref(),
            Some("dtoverlay=cr14xyz\n#dtoverlay=st25r391xb\n\ndtoverlay=st25r391x\n")
        );
        assert_eq!(
            switch_overlay("dtoverlay=cr14", Reader::Cr14),
            None,
            "name at the end of the file"
        );
    }

    #[test]
    fn overlay_parametres_gardes() {
        let config = "#dtoverlay=st25r391x,speed=1\ndtoverlay=cr14,a=2\n";
        assert_eq!(
            switch_overlay(config, Reader::St25r391x).as_deref(),
            Some("dtoverlay=st25r391x,speed=1\n#dtoverlay=cr14,a=2\n")
        );
    }

    #[test]
    fn overlay_les_deux_actifs() {
        let config = "dtoverlay=st25r391x\ndtoverlay=cr14\n";
        assert_eq!(
            switch_overlay(config, Reader::St25r391x).as_deref(),
            Some("dtoverlay=st25r391x\n#dtoverlay=cr14\n")
        );
    }

    #[test]
    fn overlay_espaces_en_tete_laisses() {
        // The firmware does not read indented lines: left as they are.
        let config = "  dtoverlay=cr14\n #dtoverlay=st25r391x\n";
        assert_eq!(
            switch_overlay(config, Reader::St25r391x).as_deref(),
            Some("  dtoverlay=cr14\n #dtoverlay=st25r391x\n\ndtoverlay=st25r391x\n")
        );
    }

    #[test]
    fn overlay_apres_une_section_conditionnelle() {
        let config = "a=1\n[pi4]\narm_boost=1\n";
        assert_eq!(
            switch_overlay(config, Reader::Cr14).as_deref(),
            Some("a=1\n[pi4]\narm_boost=1\n\n[all]\ndtoverlay=cr14\n")
        );
        // Already under [all]: nothing added.
        let config = "[pi4]\nb=1\n[all]\na=1\n";
        assert_eq!(
            switch_overlay(config, Reader::Cr14).as_deref(),
            Some("[pi4]\nb=1\n[all]\na=1\n\ndtoverlay=cr14\n")
        );
    }

    #[test]
    fn remplacement_du_fichier() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("config.txt");
        let backup = directory.path().join("config.txt.nabz-bak");
        let temporary = directory.path().join("config.txt.nabz-tmp");
        std::fs::write(&path, "old\n")?;
        replace_file(&path, &backup, &temporary, "new\n")?;
        assert_eq!(std::fs::read_to_string(&path)?, "new\n");
        assert_eq!(std::fs::read_to_string(&backup)?, "old\n");
        assert!(!temporary.exists());
        Ok(())
    }

    #[test]
    fn nabboot_avant_nabd_rs() {
        // Both open the ws281x LEDs (DMA): nabboot must be done first.
        let unit = include_str!("../nabboot.service");
        assert!(
            unit.lines().any(|line| line.starts_with("Before=")
                && line.split(['=', ' ']).any(|unit| unit == "nabd-rs.service")),
            "nabboot.service: Before=nabd-rs.service"
        );
        assert!(unit.contains("Type=oneshot"));
    }
}
