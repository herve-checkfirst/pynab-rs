//! The time zone of the rabbit, the same for nabz and nabweb-rs.

use std::path::Path;

use jiff::tz::TimeZone;

/// The time zone written by the Clock card (as pynab's nabclockd).
pub const TIMEZONE_FILE: &str = "/etc/timezone";

/// The time zone of the rabbit: the one named in `timezone_file` (the
/// Clock card writes it, as pynab did), else the one of the system
/// (`/etc/localtime`: Debian 13 has no /etc/timezone), else UTC.
pub fn rabbit_zone(timezone_file: &Path) -> TimeZone {
    std::fs::read_to_string(timezone_file)
        .ok()
        .and_then(|name| TimeZone::get(name.trim()).ok())
        .or_else(|| TimeZone::try_system().ok())
        .unwrap_or(TimeZone::UTC)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zone_of_the_file_else_the_system() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let file = directory.path().join("timezone");
        std::fs::write(&file, "Europe/Paris\n")?;
        assert_eq!(rabbit_zone(&file).iana_name(), Some("Europe/Paris"));
        let system = TimeZone::try_system().unwrap_or(TimeZone::UTC);
        std::fs::write(&file, "Nowhere/Atlantis\n")?;
        assert_eq!(rabbit_zone(&file), system);
        std::fs::remove_file(&file)?;
        assert_eq!(rabbit_zone(&file), system);
        Ok(())
    }
}
