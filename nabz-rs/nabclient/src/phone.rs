//! The music of a phone (the Bluetooth speaker of nabz, 1.15): the resource
//! `bluetooth:RATE:CHANNELS:PCM` of a sequence (PROTOCOL.md), written by
//! nabz ([`resource`]) and played by nabd-rs ([`Phone::parse`]), where the
//! PCM is the object of BlueALSA that gives the music, already decoded.

/// The prefix of the music of a phone in a sequence.
pub const PREFIX: &str = "bluetooth:";
/// The rates of the A2DP codec SBC, the only ones a phone sends.
pub const RATES: [u32; 4] = [16_000, 32_000, 44_100, 48_000];
/// Where BlueALSA puts its PCMs on the bus, and the longest path taken.
const PCM_PREFIX: &str = "/org/bluealsa/";
const PCM_MAX: usize = 128;

/// The resource of the music of the PCM `pcm` of BlueALSA, at its format.
pub fn resource(rate: u32, channels: u8, pcm: &str) -> String {
    format!("{PREFIX}{rate}:{channels}:{pcm}")
}

/// The music of a phone: what BlueALSA plays (a PCM of `bluealsa-cli`), at
/// its format. Parsed strictly: its path goes on a command line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Phone {
    pub rate: u32,
    pub channels: u8,
    pub pcm: String,
}

impl Phone {
    /// `bluetooth:44100:2:/org/bluealsa/hci0/dev_00_00_5E_00_53_01/a2dpsnk/source`:
    /// a rate of SBC, 1 or 2 channels, a path of BlueALSA made of letters,
    /// digits, `_` and `/` (no empty part).
    pub fn parse(resource: &str) -> Option<Phone> {
        // Digits only: `parse` would also take a sign.
        fn number<T: std::str::FromStr>(text: &str) -> Option<T> {
            text.bytes()
                .all(|byte| byte.is_ascii_digit())
                .then(|| text.parse().ok())
                .flatten()
        }
        let mut parts = resource.strip_prefix(PREFIX)?.splitn(3, ':');
        let rate = number(parts.next()?)?;
        let channels = number(parts.next()?)?;
        let pcm = parts.next()?;
        let path_ok = pcm.len() <= PCM_MAX
            && pcm.strip_prefix(PCM_PREFIX).is_some_and(|rest| {
                rest.split('/').all(|part| {
                    !part.is_empty()
                        && part
                            .bytes()
                            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
                })
            });
        (RATES.contains(&rate) && (1..=2).contains(&channels) && path_ok).then(|| Phone {
            rate,
            channels,
            pcm: pcm.to_owned(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn musique_d_un_telephone() {
        let pcm = "/org/bluealsa/hci0/dev_00_00_5E_00_53_01/a2dpsnk/source";
        assert_eq!(
            Phone::parse(&resource(44_100, 2, pcm)),
            Some(Phone {
                rate: 44_100,
                channels: 2,
                pcm: pcm.to_owned()
            })
        );
        assert!(Phone::parse(&format!("bluetooth:48000:1:{pcm}")).is_some());
        for refused in [
            format!("bluetooth:44100:2:{pcm} --help"),
            format!("bluetooth:44100:2:{pcm};x"),
            format!("bluetooth:44100:2:{pcm}/"),
            format!("bluetooth:44100:2:{pcm}/../x"),
            "bluetooth:44100:2:/org/bluealsa//x".to_owned(),
            "bluetooth:44100:2:/org/bluealsa/".to_owned(),
            "bluetooth:44100:2:/org/bluez/hci0".to_owned(),
            "bluetooth:44100:2:-/org/bluealsa/x".to_owned(),
            format!("bluetooth:22050:2:{pcm}"),
            format!("bluetooth:44100:3:{pcm}"),
            format!("bluetooth:44100:0:{pcm}"),
            format!("bluetooth:44100:258:{pcm}"),
            format!("bluetooth:+44100:2:{pcm}"),
            "bluetooth:44100:2".to_owned(),
            format!("bluetooth::2:{pcm}"),
            format!("Bluetooth:44100:2:{pcm}"),
            format!("bluetooth:44100:2:/org/bluealsa/{}", "a".repeat(120)),
            pcm.to_owned(),
        ] {
            assert_eq!(Phone::parse(&refused), None, "{refused}");
        }
    }
}
