//! The warren (« Garenne »: nabz, `src/warren`; its row in nabweb-rs): its
//! bounds, the address of a Nostr relay, what a rabbit offers another one
//! to put on a tag ([`Offer`], 1.16), and the words of the marriage (1.17:
//! the roles, the family names, the anniversaries), read alike by both (one
//! function, one result).

use std::fmt;
use std::net::Ipv4Addr;

use serde::{Deserialize, Serialize};

/// The most rabbits in a family.
pub const MAX_MEMBERS: usize = 8;
/// The most relays (table `nabwarrend_relay`).
pub const MAX_RELAYS: usize = 8;
/// The longest relay address (column `url`).
pub const MAX_URL: usize = 200;

/// A relay address, checked: `wss://`, or `ws://` for a relay of the house
/// only (unencrypted: a name without a dot, `localhost`, a name in
/// `.local`, `.lan`, `.home.arpa` or `.internal`, a private or loopback
/// IPv4 address); a host name or an IPv4 address, maybe a port and a path;
/// nothing else (no user, no query, no IPv6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelayUrl {
    pub secure: bool,
    /// In lower case.
    pub host: String,
    pub port: u16,
    pub path: String,
}

impl RelayUrl {
    pub fn parse(text: &str) -> Option<RelayUrl> {
        if text.len() > MAX_URL {
            return None;
        }
        let (secure, rest) = match text.get(..6) {
            Some(scheme) if scheme.eq_ignore_ascii_case("wss://") => (true, &text[6..]),
            _ if text
                .get(..5)
                .is_some_and(|s| s.eq_ignore_ascii_case("ws://")) =>
            {
                (false, &text[5..])
            }
            _ => return None,
        };
        let (authority, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
        let (host, port) = match authority.rsplit_once(':') {
            Some((host, port)) => (host, port.parse::<u16>().ok().filter(|p| *p > 0)?),
            None => (authority, if secure { 443 } else { 80 }),
        };
        let host = host.to_ascii_lowercase();
        let host_ok = !host.is_empty()
            && host.len() <= 253
            && host.split('.').all(|label| {
                !label.is_empty()
                    && label.len() <= 63
                    && !label.starts_with('-')
                    && !label.ends_with('-')
                    && label
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            });
        let path = if path.is_empty() { "/" } else { path };
        let path_ok = path
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/-._~".contains(&b));
        (host_ok && path_ok && (secure || of_the_house(&host))).then(|| RelayUrl {
            secure,
            host,
            port,
            path: path.to_owned(),
        })
    }
}

impl RelayUrl {
    /// Is it a relay of the house (`ws://`, or a host of the local network
    /// even in `wss://`)? Never named beyond the house.
    pub fn of_the_house(&self) -> bool {
        !self.secure || of_the_house(&self.host)
    }
}

/// Is `host` (checked, lower case) on the local network?
fn of_the_house(host: &str) -> bool {
    if let Ok(address) = host.parse::<Ipv4Addr>() {
        return address.is_private() || address.is_loopback() || address.is_link_local();
    }
    !host.contains('.')
        || [".local", ".lan", ".home.arpa", ".internal"]
            .iter()
            .any(|end| host.ends_with(end))
}

/// The address as it is kept: the scheme and the host in lower case, the
/// port only if not the usual one, the path only if not `/`.
impl fmt::Display for RelayUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let scheme = if self.secure { "wss" } else { "ws" };
        write!(f, "{scheme}://{}", self.host)?;
        if self.port != if self.secure { 443 } else { 80 } {
            write!(f, ":{}", self.port)?;
        }
        if self.path != "/" {
            f.write_str(&self.path)?;
        }
        Ok(())
    }
}

/// The most crushes of a rabbit (table `nabwarrend_crush`), each one a
/// rabbit of another family.
pub const MAX_CRUSHES: usize = 3;
/// The most kits that left the burrow followed by their parents (their
/// records read, for the grandchildren).
pub const MAX_FOLLOWED: usize = 6;
/// The most kits a rabbit attests in its record (field `kits`): the family
/// of [`MAX_MEMBERS`] holds a couple and six kits, or a single parent and
/// seven.
pub const MAX_KITS: usize = MAX_MEMBERS - 1;
/// The most children kept in the lineage of a rabbit (field `children`
/// of a record, rows `child` of `nabwarrend_kin`): the latest.
pub const MAX_CHILDREN: usize = 12;
/// The most grandchildren kept for each kit that left (rows
/// `grandchild`).
pub const MAX_GRANDCHILDREN: usize = 6;
/// The most rows of the lineage (table `nabwarrend_kin`).
pub const MAX_KIN: usize = 32;
/// The most records kept (table `nabwarrend_record`): the family, this
/// rabbit included, and the kits followed.
pub const MAX_RECORDS: usize = 16;
/// The longest clear content of a record (column
/// `nabwarrend_record.payload`).
pub const MAX_RECORD: usize = 4000;
/// A rabbit signs its record again this often: the proof that it is
/// alive.
pub const RECORD_EVERY_DAYS: u64 = 7;
/// A member whose record was not signed again for this long « gives no
/// news » : « Ne plus l'attendre » (« Stop waiting ») is offered.
pub const SILENT_DAYS: u64 = 90;
/// A crush without a meeting for this long passes, quietly…
pub const CRUSH_PASSES_DAYS: u64 = 30;
/// … and « A crush has passed » shows this long, then the row goes.
pub const CRUSH_PASSED_SHOWN_DAYS: u64 = 7;
/// One meeting of a crush is played this often at most.
pub const MEADOW_EVERY_HOURS: u64 = 20;
/// A day, in seconds (the days above).
pub const DAY_SECS: u64 = 24 * 3600;

/// The query of « married in the warren », as a literal for [`concat!`].
macro_rules! warren_wedding {
    () => {
        "SELECT m.name, c.wed_at FROM nabwarrend_config c \
         JOIN nabwarrend_member m ON m.present AND m.role = 'spouse' \
         WHERE c.id = 1 AND c.wed_at IS NOT NULL LIMIT 1"
    };
}
/// The query of the wedding on Mastodon whose anniversary is celebrated.
macro_rules! mastodon_wedding {
    () => {
        "SELECT split_part(m.spouse_handle, '@', 1), c.mastodon_wed_at \
         FROM nabmastodond_config m JOIN nabwarrend_config c ON c.id = 1 \
         WHERE m.id = 1 AND m.spouse_pairing_state = 'married' \
         AND c.mastodon_wed_at IS NOT NULL"
    };
}

/// For SQL, the one rule of « married in the warren »: the name of the
/// spouse of this rabbit and the wedding (`wed_at`, ms), one row or none.
/// nabz writes `wed_at` for a couple only (both records agreeing) and the
/// role of the spouse; nabz and nabweb-rs read them with this query only.
pub const SQL_WARREN_WEDDING: &str = warren_wedding!();
/// For SQL, the one rule of « married on Mastodon » (a condition): married,
/// or being married (a proposal sent or received). The place of the spouse
/// is taken: no marriage nor kit in the warren then.
pub const SQL_ON_MASTODON: &str = "EXISTS (SELECT 1 FROM nabmastodond_config WHERE id = 1 \
     AND spouse_pairing_state IN ('married', 'proposed', 'waiting_approval'))";
/// For SQL, the wedding whose anniversary is celebrated, one row or none:
/// the name of this rabbit (its name in the warren, or else for the
/// message server), the name of its spouse, the date (ms), and whether it
/// is on Mastodon. One spouse only: the warren first. On Mastodon, the
/// spouse is named by its handle before the `@`, and only a wedding made
/// since 1.17 has a date (`nabwarrend_config.mastodon_wed_at`; pynab kept
/// none).
pub const SQL_WEDDING: &str = concat!(
    "SELECT COALESCE(NULLIF((SELECT name FROM nabwarrend_config WHERE id = 1), ''), \
     (SELECT rabbit_name FROM nabmessagesd_config WHERE id = 1), ''), \
     w.spouse, w.at, w.rank = 2 FROM (SELECT 1 AS rank, * FROM (",
    warren_wedding!(),
    ") AS g (spouse, at) UNION ALL SELECT 2, * FROM (",
    mastodon_wedding!(),
    ") AS t (spouse, at)) AS w ORDER BY w.rank LIMIT 1"
);

/// What the code given by the row makes (column `pairing_intent`), chosen
/// by its button.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Intent {
    /// « Demander en mariage »: a new couple (or, in a simple family, a
    /// new member, as in 1.16).
    #[default]
    Marry,
    /// « Accueillir un lapereau »: a birth into the family.
    Kit,
    /// « Donner un code de béguin ».
    Crush,
}

impl Intent {
    /// Every intent.
    pub const ALL: [Intent; 3] = [Intent::Marry, Intent::Kit, Intent::Crush];

    /// Its name in the database and in the forms.
    pub fn as_str(self) -> &'static str {
        match self {
            Intent::Marry => "marry",
            Intent::Kit => "kit",
            Intent::Crush => "crush",
        }
    }

    /// The intent of this name; None for any other.
    pub fn from_name(name: &str) -> Option<Intent> {
        Self::ALL.into_iter().find(|intent| intent.as_str() == name)
    }
}

/// The role of a member seen from this rabbit (column
/// `nabwarrend_member.role`), written by nabz from the records.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum FamilyRole {
    /// Of the family, nothing more: a simple family (« une famille
    /// d'avant » on the page: before 1.17, or with a rabbit of 1.16), or a
    /// claim that no record confirms.
    #[default]
    Member,
    /// This rabbit.
    Me,
    /// Its spouse.
    Spouse,
    /// One of its parents.
    Parent,
    /// One of its kits.
    Kit,
}

impl FamilyRole {
    /// Every role.
    pub const ALL: [FamilyRole; 5] = [
        FamilyRole::Member,
        FamilyRole::Me,
        FamilyRole::Spouse,
        FamilyRole::Parent,
        FamilyRole::Kit,
    ];

    /// Its name in the database (empty for [`FamilyRole::Member`]).
    pub fn as_str(self) -> &'static str {
        match self {
            FamilyRole::Member => "",
            FamilyRole::Me => "me",
            FamilyRole::Spouse => "spouse",
            FamilyRole::Parent => "parent",
            FamilyRole::Kit => "kit",
        }
    }

    /// The role of this name; None for any other.
    pub fn from_name(name: &str) -> Option<FamilyRole> {
        Self::ALL.into_iter().find(|role| role.as_str() == name)
    }
}

/// How a rabbit of the lineage is related to this one (column
/// `nabwarrend_kin.relation`). A child is a kit of this rabbit, in the
/// burrow or not; a grandchild, a kit of a kit that left.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Relation {
    Grandparent,
    Parent,
    Child,
    Grandchild,
}

impl Relation {
    /// Every relation.
    pub const ALL: [Relation; 4] = [
        Relation::Grandparent,
        Relation::Parent,
        Relation::Child,
        Relation::Grandchild,
    ];

    /// Its name in the database.
    pub fn as_str(self) -> &'static str {
        match self {
            Relation::Grandparent => "grandparent",
            Relation::Parent => "parent",
            Relation::Child => "child",
            Relation::Grandchild => "grandchild",
        }
    }

    /// The relation of this name; None for any other.
    pub fn from_name(name: &str) -> Option<Relation> {
        Self::ALL
            .into_iter()
            .find(|relation| relation.as_str() == name)
    }
}

/// The family names drawn at a wedding, in French (in the language of the
/// rabbit that gave the code); a free text afterwards, with the rules of a
/// name of a rabbit (`settings::valid_name`).
pub const FAMILY_NAMES: [&str; 24] = [
    "des Carottes",
    "du Trèfle",
    "de la Lune",
    "des Pissenlits",
    "de la Luzerne",
    "des Noisettes",
    "du Vieux Chêne",
    "des Coquelicots",
    "de la Rosée",
    "du Pré Fleuri",
    "des Myrtilles",
    "du Clair de Lune",
    "des Radis",
    "des Mûres",
    "du Vieux Moulin",
    "des Fougères",
    "du Thym",
    "des Fraises des Bois",
    "de l'Aubépine",
    "du Ruisseau",
    "des Lilas",
    "des Saules",
    "de la Colline",
    "des Champs",
];
/// The same, for a rabbit in another language (English, as the pages of
/// nabweb-rs).
pub const FAMILY_NAMES_EN: [&str; 24] = [
    "of the Carrots",
    "of the Clover",
    "of the Moon",
    "of the Dandelions",
    "of the Alfalfa",
    "of the Hazelnuts",
    "of the Old Oak",
    "of the Poppies",
    "of the Dew",
    "of the Meadow",
    "of the Blueberries",
    "of the Moonlight",
    "of the Radishes",
    "of the Blackberries",
    "of the Old Mill",
    "of the Ferns",
    "of the Thyme",
    "of the Wild Strawberries",
    "of the Hawthorn",
    "of the Brook",
    "of the Lilacs",
    "of the Willows",
    "of the Hill",
    "of the Fields",
];

/// The family names to draw from, French (`nabvoices::is_french` of the
/// locale) or not.
pub fn family_names(french: bool) -> &'static [&'static str; 24] {
    if french {
        &FAMILY_NAMES
    } else {
        &FAMILY_NAMES_EN
    }
}

/// The anniversaries that have a name: years of marriage, French, English.
pub const WEDDINGS: [(u32, &str, &str); 17] = [
    (1, "trèfle", "clover"),
    (2, "luzerne", "alfalfa"),
    (3, "carotte", "carrot"),
    (4, "pissenlit", "dandelion"),
    (5, "radis", "radish"),
    (6, "laitue", "lettuce"),
    (7, "fraise des bois", "wild strawberry"),
    (8, "noisette", "hazelnut"),
    (9, "chou", "cabbage"),
    (10, "lune", "moon"),
    (12, "coquelicot", "poppy"),
    (15, "rosée", "dew"),
    (20, "vieux chêne", "old oak"),
    (25, "carotte d'argent", "silver carrot"),
    (30, "pré fleuri", "flowering meadow"),
    (40, "clair de lune", "moonlight"),
    (50, "carotte d'or", "golden carrot"),
];

/// The name of the anniversary of `years` of marriage, if it has one
/// ([`WEDDINGS`]: « luzerne » / « alfalfa »).
pub fn wedding_name(years: u32, french: bool) -> Option<&'static str> {
    let (_, fr, en) = WEDDINGS.iter().find(|(year, _, _)| *year == years)?;
    Some(if french { fr } else { en })
}

/// The anniversary of `years` of marriage: « noces de luzerne » /
/// « alfalfa anniversary », or, for a year without a name, « 11 ans de
/// mariage » / « 11 years of marriage »; None the year of the wedding.
pub fn wedding(years: u32, french: bool) -> Option<String> {
    if years == 0 {
        return None;
    }
    Some(match (wedding_name(years, french), french) {
        (Some(name), true) => format!("noces de {name}"),
        (Some(name), false) => format!("{name} anniversary"),
        (None, true) => format!("{years} ans de mariage"),
        (None, false) => format!("{years} years of marriage"),
    })
}

/// A rabbit in a sentence: its name, or « un lapin » / « a rabbit ».
pub fn named(name: &str, french: bool) -> &str {
    match (name.trim().is_empty(), french) {
        (false, _) => name,
        (true, true) => "un lapin",
        (true, false) => "a rabbit",
    }
}

/// The couple in a sentence: « Pompon et Caramel » / « Pompon and
/// Caramel » ([`named`]).
pub fn couple(me: &str, spouse: &str, french: bool) -> String {
    let and = if french { "et" } else { "and" };
    format!("{} {and} {}", named(me, french), named(spouse, french))
}

/// The wish said at the anniversary of `years` of marriage of `me` and
/// `spouse`: « Noces de luzerne ! Pompon et Caramel sont mariés depuis
/// 2 ans. » (a year without a name: « Joyeux anniversaire de mariage ! »,
/// « Happy wedding anniversary! »); None the year of the wedding.
pub fn anniversary_wish(years: u32, me: &str, spouse: &str, french: bool) -> Option<String> {
    if years == 0 {
        return None;
    }
    let couple = couple(me, spouse, french);
    Some(match (wedding_name(years, french), french, years) {
        (Some(name), true, 1) => format!("Noces de {name} ! {couple} sont mariés depuis un an."),
        (Some(name), true, _) => {
            format!("Noces de {name} ! {couple} sont mariés depuis {years} ans.")
        }
        (None, true, _) => {
            format!("Joyeux anniversaire de mariage ! {couple} sont mariés depuis {years} ans.")
        }
        (name, false, years) => {
            let title = name.map_or("Happy wedding anniversary".to_owned(), |name| {
                let mut letters = name.chars();
                let first = letters.next().map(|c| c.to_ascii_uppercase());
                format!(
                    "{}{} anniversary",
                    first.unwrap_or_default(),
                    letters.as_str()
                )
            });
            let span = if years == 1 {
                "one year".to_owned()
            } else {
                format!("{years} years")
            };
            format!("{title}! {couple} have been married for {span}.")
        }
    })
}

/// The most offers waiting on a rabbit (table `nabwarrend_offer`), all
/// members together: beyond, the oldest goes.
pub const MAX_OFFERS: usize = MAX_MEMBERS;
/// The longest title of an audio book offered (shown only: the rabbit that
/// accepts takes the book from its own catalogue).
pub const MAX_BOOK_TITLE: usize = 200;
/// The longest language of an audio book offered, as LibriVox names it.
pub const MAX_BOOK_LANGUAGE: usize = 40;
/// The largest number of a book at LibriVox (`nabtags::librivox_book`).
const MAX_BOOK: i32 = 999_999_999;

/// What a rabbit offers the others of its family (1.16), for a person
/// there to put it on one of their tags. A reference of the sender's own
/// lists never travels (the number of a radio, of a feed, the name of the
/// file of a choreography): only what has a meaning elsewhere. Never a
/// webhook, an IFTTT event, the shut-down of the rabbit nor a local file.
/// A data of another rabbit: checked ([`Offer::valid`]) before it is kept,
/// and again before it is used.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Offer {
    /// A radio: its name and the address of its stream.
    Radio { name: String, url: String },
    /// A podcast: its name and the address of its feed.
    Podcast { name: String, url: String },
    /// An audio book of LibriVox: its number there; its title and its
    /// language, shown until it is taken from the catalogue of the rabbit.
    Book {
        id: i32,
        title: String,
        language: String,
    },
    /// A choreography: its title and its model (lights, ears, tempo: no
    /// sound, no path).
    Choreography {
        title: String,
        choreography: nabchor::Choreography,
    },
}

impl Offer {
    /// The names of its kinds, as the `type` of the wire.
    pub const KINDS: [&str; 4] = ["radio", "podcast", "book", "choreography"];

    /// Its kind, as the `type` of the wire.
    pub fn kind(&self) -> &'static str {
        match self {
            Offer::Radio { .. } => "radio",
            Offer::Podcast { .. } => "podcast",
            Offer::Book { .. } => "book",
            Offer::Choreography { .. } => "choreography",
        }
    }

    /// Its name or its title, as shown.
    pub fn title(&self) -> &str {
        match self {
            Offer::Radio { name, .. } | Offer::Podcast { name, .. } => name,
            Offer::Book { title, .. } | Offer::Choreography { title, .. } => title,
        }
    }

    /// The address it leads to (a radio, a podcast), to check against the
    /// local network by the rabbit that receives it.
    pub fn url(&self) -> Option<&str> {
        match self {
            Offer::Radio { url, .. } | Offer::Podcast { url, .. } => Some(url),
            Offer::Book { .. } | Offer::Choreography { .. } => None,
        }
    }

    /// Within its bounds: names and titles of one line, visible
    /// (`nabtags::valid_label`), addresses on the web (`nabtags::valid_url`)
    /// without a user nor a password, a number of LibriVox, a choreography
    /// as the page composes them.
    pub fn valid(&self) -> bool {
        match self {
            Offer::Radio { name, url } => {
                nabtags::valid_label(name, nabtags::MAX_RADIO_NAME) && shareable_url(url)
            }
            Offer::Podcast { name, url } => {
                nabtags::valid_label(name, nabtags::MAX_PODCAST_NAME) && shareable_url(url)
            }
            Offer::Book {
                id,
                title,
                language,
            } => {
                (1..=MAX_BOOK).contains(id)
                    && nabtags::valid_label(title, MAX_BOOK_TITLE)
                    && nabtags::valid_label(language, MAX_BOOK_LANGUAGE)
            }
            Offer::Choreography {
                title,
                choreography,
            } => nabchor::valid_title(title) && choreography.check().is_ok(),
        }
    }
}

/// An address that may travel: on the web (`nabtags::valid_url`), without
/// a user nor a password.
fn shareable_url(url: &str) -> bool {
    nabtags::valid_url(url) && !has_credentials(url)
}

/// Whether an address on the web holds a user or a password
/// (`https://user:secret@host/`): its authority, before the first `/`, `?`
/// or `#` after the scheme, has an `@`.
pub fn has_credentials(url: &str) -> bool {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    rest.split(['/', '?', '#'])
        .next()
        .is_some_and(|authority| authority.contains('@'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_of_the_marriage() {
        for intent in Intent::ALL {
            assert_eq!(Intent::from_name(intent.as_str()), Some(intent));
        }
        for role in FamilyRole::ALL {
            assert_eq!(FamilyRole::from_name(role.as_str()), Some(role));
        }
        for relation in Relation::ALL {
            assert_eq!(Relation::from_name(relation.as_str()), Some(relation));
        }
        assert_eq!(Intent::from_name("Marry"), None);
        assert_eq!(FamilyRole::from_name(""), Some(FamilyRole::Member));
        assert_eq!(Relation::from_name(""), None);
    }

    #[test]
    fn family_names_are_names() {
        for french in [true, false] {
            let names = family_names(french);
            for name in names {
                assert!(crate::settings::valid_name(name), "{name}");
            }
            let mut sorted = names.to_vec();
            sorted.sort_unstable();
            sorted.dedup();
            assert_eq!(sorted.len(), names.len(), "no name twice");
        }
    }

    #[test]
    fn wishes_of_the_anniversaries() {
        let wish = |years, me, spouse, french| anniversary_wish(years, me, spouse, french);
        assert_eq!(wish(0, "Pompon", "Caramel", true), None);
        assert_eq!(
            wish(1, "Pompon", "Caramel", true).as_deref(),
            Some("Noces de trèfle ! Pompon et Caramel sont mariés depuis un an.")
        );
        assert_eq!(
            wish(2, "Pompon", "Caramel", true).as_deref(),
            Some("Noces de luzerne ! Pompon et Caramel sont mariés depuis 2 ans.")
        );
        assert_eq!(
            wish(11, "Pompon", "", true).as_deref(),
            Some("Joyeux anniversaire de mariage ! Pompon et un lapin sont mariés depuis 11 ans.")
        );
        assert_eq!(
            wish(1, "Pompon", "Caramel", false).as_deref(),
            Some("Clover anniversary! Pompon and Caramel have been married for one year.")
        );
        assert_eq!(
            wish(11, " ", "Caramel", false).as_deref(),
            Some("Happy wedding anniversary! a rabbit and Caramel have been married for 11 years.")
        );
        assert_eq!(wedding_name(25, true), Some("carotte d'argent"));
        assert_eq!(wedding_name(11, false), None);
    }

    #[test]
    fn anniversaries() {
        assert_eq!(wedding(0, true), None);
        assert_eq!(wedding(2, true).as_deref(), Some("noces de luzerne"));
        assert_eq!(wedding(2, false).as_deref(), Some("alfalfa anniversary"));
        assert_eq!(wedding(11, true).as_deref(), Some("11 ans de mariage"));
        assert_eq!(wedding(11, false).as_deref(), Some("11 years of marriage"));
        assert_eq!(wedding(50, true).as_deref(), Some("noces de carotte d'or"));
        assert!(WEDDINGS.windows(2).all(|pair| pair[0].0 < pair[1].0));
    }

    fn little_dance() -> nabchor::Choreography {
        nabchor::Choreography {
            tempo_ms: 100,
            steps: vec![nabchor::chor::Step {
                ticks: 3,
                leds: Default::default(),
                ears: Default::default(),
            }],
        }
    }

    #[test]
    fn offers_on_the_wire() -> Result<(), serde_json::Error> {
        let radio = Offer::Radio {
            name: "FIP".to_owned(),
            url: "https://radio.example.org/fip.mp3".to_owned(),
        };
        assert_eq!(
            serde_json::to_string(&radio)?,
            r#"{"type":"radio","name":"FIP","url":"https://radio.example.org/fip.mp3"}"#
        );
        let book: Offer = serde_json::from_str(
            r#"{"type":"book","id":47,"title":"Les Misérables","language":"French"}"#,
        )?;
        assert_eq!(book.kind(), "book");
        assert_eq!(book.title(), "Les Misérables");
        assert!(book.valid() && book.url().is_none());
        // A kind unknown (a later version), a field missing: refused.
        for refused in [
            r#"{"type":"webhook","url":"https://example.org/"}"#,
            r#"{"type":"radio","url":"https://radio.example.org/"}"#,
            r#"{"type":"book","id":"47","title":"x","language":"French"}"#,
            r#"{"type":"choreography","title":"x","choreography":{"steps":[]}}"#,
        ] {
            assert!(serde_json::from_str::<Offer>(refused).is_err(), "{refused}");
        }
        for kind in Offer::KINDS {
            assert!(
                [radio.kind(), "podcast", book.kind(), "choreography"].contains(&kind),
                "{kind}"
            );
        }
        Ok(())
    }

    #[test]
    fn offers_checked() {
        let radio = |name: &str, url: &str| Offer::Radio {
            name: name.to_owned(),
            url: url.to_owned(),
        };
        let podcast = |url: &str| Offer::Podcast {
            name: "Pompon".to_owned(),
            url: url.to_owned(),
        };
        let podcast_named = |name: &str| Offer::Podcast {
            name: name.to_owned(),
            url: "https://podcast.example.org/rss".to_owned(),
        };
        let book = |id: i32, title: &str| Offer::Book {
            id,
            title: title.to_owned(),
            language: "French".to_owned(),
        };
        let dance = |title: &str| Offer::Choreography {
            title: title.to_owned(),
            choreography: little_dance(),
        };
        // Each kind has the bound of its own list.
        let longest = "é".repeat(nabtags::MAX_RADIO_NAME);
        let longest_podcast = "é".repeat(nabtags::MAX_PODCAST_NAME);
        for valid in [
            radio("FIP", "https://radio.example.org/fip.mp3"),
            radio(&longest, "http://radio.example.org/a?b=1"),
            podcast_named(&longest_podcast),
            podcast("https://podcast.example.org/rss?token=abc"),
            book(1, "Les Misérables"),
            book(999_999_999, &"é".repeat(MAX_BOOK_TITLE)),
            dance("Fête des lapins"),
        ] {
            assert!(valid.valid(), "{valid:?}");
        }
        for refused in [
            radio("", "https://radio.example.org/"),
            radio(&format!("{longest}é"), "https://radio.example.org/"),
            podcast_named(&format!("{longest_podcast}é")),
            podcast_named("Pom\u{202E}pon"),
            radio("F\u{202E}IP", "https://radio.example.org/"),
            radio("F\u{200B}IP", "https://radio.example.org/"),
            radio("FIP\n", "https://radio.example.org/"),
            radio("FIP", "ftp://radio.example.org/"),
            radio("FIP", "javascript:alert(1)"),
            radio("FIP", "https://radio.example.org/a b"),
            radio("FIP", &format!("https://{}", "a".repeat(nabtags::MAX_URL))),
            radio("FIP", "https://user:secret@radio.example.org/"),
            podcast("https://moi@podcast.example.org/rss"),
            book(0, "Les Misérables"),
            book(-4, "Les Misérables"),
            book(1_000_000_000, "Les Misérables"),
            book(47, ""),
            book(47, &"é".repeat(MAX_BOOK_TITLE + 1)),
            dance(""),
            dance("a\u{2066}b"),
        ] {
            assert!(!refused.valid(), "{refused:?}");
        }
    }

    #[test]
    fn credentials_in_addresses() {
        assert!(has_credentials("https://user:secret@example.org/"));
        assert!(has_credentials("https://user@example.org"));
        assert!(!has_credentials("https://example.org/a@b"));
        assert!(!has_credentials("https://example.org/?mail=a@b"));
        assert!(!has_credentials("https://example.org#a@b"));
    }

    #[test]
    fn relay_addresses() {
        let url = RelayUrl::parse("wss://Relay.Example.org");
        assert_eq!(
            url,
            Some(RelayUrl {
                secure: true,
                host: "relay.example.org".to_owned(),
                port: 443,
                path: "/".to_owned()
            })
        );
        assert_eq!(
            url.map(|url| url.to_string()).as_deref(),
            Some("wss://relay.example.org")
        );
        for (typed, kept) in [
            ("ws://relais:7777/nostr", "ws://relais:7777/nostr"),
            ("WS://relais.local/Nostr", "ws://relais.local/Nostr"),
            ("ws://10.41.0.20:80/", "ws://10.41.0.20"),
            ("ws://127.0.0.1:7000", "ws://127.0.0.1:7000"),
            ("wss://relay.example.org:443/", "wss://relay.example.org"),
            (
                "wss://relay.example.org:8443/a",
                "wss://relay.example.org:8443/a",
            ),
        ] {
            let url = RelayUrl::parse(typed).map(|url| url.to_string());
            assert_eq!(url.as_deref(), Some(kept), "{typed}");
            // What is kept reads the same.
            assert_eq!(
                RelayUrl::parse(kept).map(|url| url.to_string()).as_deref(),
                Some(kept)
            );
        }
        let local = RelayUrl::parse("ws://relais:7777/nostr").unwrap_or_else(|| unreachable!());
        assert_eq!((local.secure, local.port), (false, 7777));
        for refused in [
            "",
            "https://relay.example.org",
            "wss://",
            "wss://user@relay.example.org",
            "wss://relay.example.org:0",
            "wss://relay.example.org:99999",
            "wss://relay.example.org/?x=1",
            "wss://relay..example.org",
            "wss://-relay.example.org",
            "wss://relay.example.org/a b",
            "wss://[::1]",
            "wss://relay.example.org\n",
            // Unencrypted to the Internet.
            "ws://relay.example.org",
            "ws://8.8.8.8",
        ] {
            assert_eq!(RelayUrl::parse(refused), None, "{refused:?}");
        }
        assert_eq!(
            RelayUrl::parse(&format!("wss://{}.org", "a".repeat(MAX_URL))),
            None
        );
    }
}
