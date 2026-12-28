//! The radios (the Radio card in 1.10.1, the directory of radios in 1.16):
//! the rules shared by nabz (src/radio_directory, which copies the
//! directory IPRD) and nabweb-rs (the Radio card and the page Find a
//! radio), so that a radio of the directory is cleaned, sorted into themes
//! and accepted the same way on both sides.

use crate::text::search_words;

/// Longest name of a radio: the one bound of nabtags (a radio sent by the
/// family is bounded the same way).
pub use nabtags::MAX_RADIO_NAME as MAX_NAME;

/// A radio's name: 1 to MAX_NAME characters, without control characters
/// nor invisible ones (`nabtags::invisible`: the bidirectional marks, the
/// zero widths…), which would change how the name shows.
pub fn valid_name(name: &str) -> bool {
    nabtags::valid_label(name, MAX_NAME)
}

/// The name of a radio of the directory, made valid ([`valid_name`]):
/// `nabtags::clean_label`, cut to MAX_NAME characters. None: nothing left.
pub fn clean_name(raw: &str) -> Option<String> {
    nabtags::clean_label(raw, MAX_NAME)
}

/// The codes of the countries of the directory (ISO 3166-1 alpha-2, and
/// Kosovo, which IPRD names `xk`), in the order of the alphabet. nabz asks
/// each of them, that of the rabbit's interface first ([`home_country`]);
/// a country IPRD does not have answers 404.
pub const COUNTRIES: [&str; 250] = [
    "ad", "ae", "af", "ag", "ai", "al", "am", "ao", "aq", "ar", "as", "at", "au", "aw", "ax", "az",
    "ba", "bb", "bd", "be", "bf", "bg", "bh", "bi", "bj", "bl", "bm", "bn", "bo", "bq", "br", "bs",
    "bt", "bv", "bw", "by", "bz", "ca", "cc", "cd", "cf", "cg", "ch", "ci", "ck", "cl", "cm", "cn",
    "co", "cr", "cu", "cv", "cw", "cx", "cy", "cz", "de", "dj", "dk", "dm", "do", "dz", "ec", "ee",
    "eg", "eh", "er", "es", "et", "fi", "fj", "fk", "fm", "fo", "fr", "ga", "gb", "gd", "ge", "gf",
    "gg", "gh", "gi", "gl", "gm", "gn", "gp", "gq", "gr", "gs", "gt", "gu", "gw", "gy", "hk", "hm",
    "hn", "hr", "ht", "hu", "id", "ie", "il", "im", "in", "io", "iq", "ir", "is", "it", "je", "jm",
    "jo", "jp", "ke", "kg", "kh", "ki", "km", "kn", "kp", "kr", "kw", "ky", "kz", "la", "lb", "lc",
    "li", "lk", "lr", "ls", "lt", "lu", "lv", "ly", "ma", "mc", "md", "me", "mf", "mg", "mh", "mk",
    "ml", "mm", "mn", "mo", "mp", "mq", "mr", "ms", "mt", "mu", "mv", "mw", "mx", "my", "mz", "na",
    "nc", "ne", "nf", "ng", "ni", "nl", "no", "np", "nr", "nu", "nz", "om", "pa", "pe", "pf", "pg",
    "ph", "pk", "pl", "pm", "pn", "pr", "ps", "pt", "pw", "py", "qa", "re", "ro", "rs", "ru", "rw",
    "sa", "sb", "sc", "sd", "se", "sg", "sh", "si", "sj", "sk", "sl", "sm", "sn", "so", "sr", "ss",
    "st", "sv", "sx", "sy", "sz", "tc", "td", "tf", "tg", "th", "tj", "tk", "tl", "tm", "tn", "to",
    "tr", "tt", "tv", "tw", "tz", "ua", "ug", "um", "us", "uy", "uz", "va", "vc", "ve", "vg", "vi",
    "vn", "vu", "wf", "ws", "xk", "ye", "yt", "za", "zm", "zw",
];

/// The country of a locale (`fr_FR`: `fr`), if it is one of
/// [`COUNTRIES`]: that of the rabbit's interface, whose radios come first.
pub fn home_country(locale: &str) -> Option<&'static str> {
    let (_, country) = locale.split_once('_')?;
    COUNTRIES
        .iter()
        .copied()
        .find(|code| code.eq_ignore_ascii_case(country))
}

/// Whether the address is that of a playlist (`.m3u`, `.m3u8` of HLS,
/// `.pls`…), which the rabbit does not play: by the end of its path.
pub fn is_playlist(url: &str) -> bool {
    let path = url
        .split(['?', '#'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    [".m3u", ".m3u8", ".pls", ".asx", ".xspf", ".wax"]
        .iter()
        .any(|extension| path.ends_with(extension))
}

/// A theme of the page Find a radio: its code (in the address of a
/// search), its name (msgid of nabweb-rs) and the words of the genres of
/// IPRD it gathers (folded: `nabweb_settings::text::search_words`, joined
/// by spaces).
pub struct Theme {
    pub code: &'static str,
    pub name: &'static str,
    words: &'static [&'static str],
}

impl Theme {
    /// Its bit in the column `themes` of nabradio_directory.
    pub fn bit(&self) -> i32 {
        THEMES
            .iter()
            .position(|theme| theme.code == self.code)
            .map_or(0, |index| 1 << index)
    }
}

/// The themes, in the order of the page. At most 31 (bits of an `i32`).
pub const THEMES: [Theme; 14] = [
    Theme {
        code: "news",
        name: "News and talk",
        words: &[
            "news",
            "talk",
            "information",
            "informations",
            "info",
            "actualites",
            "politics",
            "public",
            "current affairs",
        ],
    },
    Theme {
        code: "classical",
        name: "Classical music",
        words: &["classical", "classique", "baroque", "opera", "symphony"],
    },
    Theme {
        code: "jazz",
        name: "Jazz and blues",
        words: &["jazz", "blues", "swing", "bebop"],
    },
    Theme {
        code: "rock",
        name: "Rock",
        words: &["rock", "metal", "punk", "grunge", "alternative", "indie"],
    },
    Theme {
        code: "pop",
        name: "Pop and hits",
        words: &[
            "pop",
            "hits",
            "top 40",
            "top40",
            "charts",
            "contemporary",
            "variety",
            "variete",
        ],
    },
    Theme {
        code: "electronic",
        name: "Electronic and dance",
        words: &[
            "electronic",
            "electronica",
            "electro",
            "dance",
            "house",
            "techno",
            "trance",
            "edm",
            "lounge",
            "chillout",
            "ambient",
        ],
    },
    Theme {
        code: "urban",
        name: "Rap, hip-hop and soul",
        words: &[
            "rap", "hip hop", "hiphop", "r n b", "rnb", "soul", "funk", "urban",
        ],
    },
    Theme {
        code: "world",
        name: "World music",
        words: &[
            "world",
            "musique du monde",
            "musiques du monde",
            "latino",
            "latin",
            "reggae",
            "salsa",
            "african",
            "folk",
            "traditional",
        ],
    },
    Theme {
        code: "oldies",
        name: "Oldies, from the 60s to the 90s",
        words: &[
            "oldies",
            "60s",
            "70s",
            "80s",
            "90s",
            "retro",
            "classic hits",
        ],
    },
    Theme {
        code: "chanson",
        name: "French songs",
        words: &["chanson", "chansons", "chanson francaise", "french"],
    },
    Theme {
        code: "religion",
        name: "Religion",
        words: &[
            "christian",
            "religious",
            "religion",
            "gospel",
            "catholic",
            "islamic",
            "worship",
            "spiritual",
        ],
    },
    Theme {
        code: "sport",
        name: "Sport",
        words: &["sport", "sports", "football"],
    },
    Theme {
        code: "children",
        name: "Children",
        words: &["kids", "children", "enfants"],
    },
    Theme {
        code: "local",
        name: "Local radios",
        words: &["community", "local", "associative", "regional", "college"],
    },
];

/// The theme of this code; None for an unknown one.
pub fn theme(code: &str) -> Option<&'static Theme> {
    THEMES.iter().find(|theme| theme.code == code)
}

/// The themes of a radio of these genres (as IPRD writes them), as bits
/// ([`Theme::bit`]): a theme whose words one of the genres holds, whole
/// (« classic rock » is Rock, « rockabilly » is not).
pub fn themes_of<'a>(genres: impl IntoIterator<Item = &'a str>) -> i32 {
    let mut bits = 0;
    for genre in genres {
        let words = format!(" {} ", search_words(genre).join(" "));
        for theme in &THEMES {
            if theme
                .words
                .iter()
                .any(|word| words.contains(&format!(" {word} ")))
            {
                bits |= theme.bit();
            }
        }
    }
    bits
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn countries() {
        let mut sorted = COUNTRIES.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted, COUNTRIES);
        assert!(
            COUNTRIES
                .iter()
                .all(|code| code.len() == 2 && code.bytes().all(|b| b.is_ascii_lowercase()))
        );
        assert_eq!(home_country("fr_FR"), Some("fr"));
        assert_eq!(home_country("en_US"), Some("us"));
        assert_eq!(home_country("pt_br"), Some("br"));
        // No country, or one that is not.
        for none in ["fr", "", "_", "eo_ZZ", "x_ABC", "fr_FR_"] {
            assert_eq!(home_country(none), None, "{none}");
        }
    }

    #[test]
    fn names() {
        assert!(valid_name("FIP"));
        assert!(!valid_name(""));
        assert!(!valid_name(&"a".repeat(MAX_NAME + 1)));
        assert!(!valid_name("FIP\u{202E}"));
        assert!(!valid_name("FIP\n2"));
        assert_eq!(clean_name("  FIP \t Jazz "), Some("FIP Jazz".to_owned()));
        assert_eq!(clean_name("FIP\u{200B}\u{202E}"), Some("FIP".to_owned()));
        assert_eq!(clean_name("FIP\r\nJazz"), Some("FIP Jazz".to_owned()));
        assert_eq!(clean_name("\u{FEFF} \u{200B}"), None);
        assert_eq!(clean_name(""), None);
        // Cut to MAX_NAME characters, not bytes, and never on a blank.
        let long = clean_name(&format!("{} {}", "é".repeat(MAX_NAME - 1), "b".repeat(10)));
        assert_eq!(long, Some("é".repeat(MAX_NAME - 1)));
        let cut = clean_name(&"é".repeat(84)).unwrap_or_default();
        assert_eq!(cut.chars().count(), MAX_NAME);
        assert!(valid_name(&cut));
    }

    #[test]
    fn playlists() {
        for url in [
            "https://stream.example.org/fip/fip.m3u8?id=radiofrance",
            "http://192.0.2.1:8000/listen.PLS",
            "https://example.org/a.m3u",
            "https://example.org/a.asx#x",
        ] {
            assert!(is_playlist(url), "{url}");
        }
        for url in [
            "https://icecast.example.org/fip-midfi.mp3",
            "http://192.0.2.1:8052/stream/;.mp3",
            "https://example.org/stream?format=m3u8x",
            "https://example.org/m3u/live",
        ] {
            assert!(!is_playlist(url), "{url}");
        }
    }

    #[test]
    fn themes() {
        let bit = |code: &str| theme(code).map_or(0, Theme::bit);
        assert_eq!(themes_of(["jazz", "blues"]), bit("jazz"));
        assert_eq!(themes_of(["Classic Rock"]), bit("rock"));
        assert_eq!(themes_of(["rockabilly"]), 0);
        assert_eq!(themes_of(["r'n'b"]), bit("urban"));
        assert_eq!(themes_of(["Hip Hop"]), bit("urban"));
        assert_eq!(themes_of(["musique du monde"]), bit("world"));
        assert_eq!(themes_of(["Top 40", "news"]), bit("pop") | bit("news"));
        assert_eq!(themes_of(["Variété"]), bit("pop"));
        assert_eq!(themes_of(["80s"]), bit("oldies"));
        assert_eq!(themes_of(Vec::<&str>::new()), 0);
        assert_eq!(themes_of([""]), 0);
        // Distinct codes, distinct bits, all of them in an i32.
        let mut bits = 0;
        for theme in &THEMES {
            assert_eq!(bits & theme.bit(), 0, "{}", theme.code);
            assert_ne!(theme.bit(), 0);
            bits |= theme.bit();
        }
        assert!(THEMES.len() <= 31);
        assert!(super::theme("nope").is_none());
    }
}
