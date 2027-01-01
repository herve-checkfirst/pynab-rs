//! Voices prepared in advance: what nabz (the service "voices prepared",
//! `src/messages/prepare.rs`) and nabweb-rs (the cards that show whether a
//! voice is ready) must name alike. No input or output here, as nabchor and
//! nabpresence: each program reads and writes its own way (except whether
//! a file is there, and its size for [`local_ready`]; never the network).
//!
//! A prepared voice is a (text, tone): the message server synthesizes it
//! once (an announcement for this rabbit only, tens of seconds), nabz keeps
//! its mp3 in [`VOICES_DIR`] under a name derived from both ([`key`]); or
//! the rabbit computes it, a WAV under the same name ([`Origin`]). A voice is
//! ready when its file is there ([`prepared`]): no table, no state column.
//! A new text (or tone) gets a new file; the old one goes at the next
//! cleaning (the server's at once, the rabbit's kept a while: minutes of
//! work each). Every
//! prepared voice is in this one folder: the wishes of the birthdays, the
//! scheduled messages, the resumptions of the audio books, the phrases of
//! Welcome home.
//!
//! Without a message server, the rabbit computes its voices itself with
//! Piper (module `piper`: [`Tone::scales`], [`piper_voice`],
//! [`local_estimate`], [`local_ready`]).

mod piper;

pub use piper::{
    Download, ESPEAK, LocalState, PIPER_DIR, PiperVoice, SERVER_QUIET, Scales, local_estimate,
    local_ready, piper_voice, server_quiet,
};

use std::path::{Path, PathBuf};

use jiff::{SignedDuration, Timestamp};
use sha2::{Digest, Sha256};

/// Every prepared voice, under the data directory of the services
/// (`/opt/nabz/donnees`). The folder of the wishes since pynab: already
/// written by nabz (`ReadWritePaths` of nabz.service), made by the
/// installer, never saved by nabzctl (made again from the texts).
pub const VOICES_DIR: &str = "nabbirthdayd/sounds/nabbirthdayd/voices";
/// The folder as nabd names its sounds (it looks into every service's).
const RESOURCE_DIR: &str = "nabbirthdayd/voices";

/// Longest text of the message server (`texte`, pynab:
/// nabmessagesd/client.py): a message, a wish once the name is put in, a
/// scheduled message.
pub const MAX_TEXT: usize = 300;
/// Scheduled messages not said yet, at most, whoever asked them (table
/// nabmessagesd_scheduled): each one is a voice to prepare.
pub const MAX_SCHEDULED: usize = 20;
/// … and for one person of Telegram or Nostr (her `asked_by`), so that
/// nobody takes every place: the card ([`ASKED_BY_WEB`]) has only the
/// limit of all.
pub const MAX_SCHEDULED_EACH: usize = 10;
/// How far ahead a message may be scheduled, at most: a year (366 days,
/// for a leap year). Later, it is more likely a mistake than a wish.
pub const SCHEDULED_AHEAD: SignedDuration = SignedDuration::from_hours(366 * 24);
/// While the message server rings the rabbit (its doorbell, Messages
/// service), the regular poll is only a fallback: at most once in this many
/// minutes, or at the interval of the card if longer. Shown on the card.
pub const DOORBELL_POLL_MINUTES: i32 = 15;

/// Replaced by the name in a wish or a phrase of the welcome.
pub const PLACEHOLDER: &str = "{prénom}";
/// The wish said when the card leaves it empty, on a French rabbit.
pub const DEFAULT_WISH: &str = "Joyeux anniversaire {prénom} !";
/// … on a rabbit in another language (English, as the pages of nabweb-rs).
pub const DEFAULT_WISH_EN: &str = "Happy birthday {prénom}!";

/// The three phrases of Welcome home for everyone that migration 0009 of
/// nabweb-rs seeds, in French.
pub const DEFAULT_PHRASES: [&str; 3] = [
    "Bonjour {prénom} !",
    "Te revoilà, {prénom} !",
    "Contente de te revoir, {prénom}.",
];
/// The same, for a rabbit in another language.
pub const DEFAULT_PHRASES_EN: [&str; 3] = [
    "Hello {prénom}!",
    "Welcome back, {prénom}!",
    "Glad to see you again, {prénom}.",
];

/// Is the rabbit French (its locale, `fr_FR`…)? Every other language gets
/// the English texts, as the pages of nabweb-rs.
pub fn is_french(locale: &str) -> bool {
    locale
        .get(..2)
        .is_some_and(|language| language.eq_ignore_ascii_case("fr"))
}

/// The default wish in the language of the rabbit.
pub fn default_wish(locale: &str) -> &'static str {
    if is_french(locale) {
        DEFAULT_WISH
    } else {
        DEFAULT_WISH_EN
    }
}

/// The phrases for everyone to put in place of `current` on a rabbit in
/// `locale`: the English ones when `current` are exactly the French ones
/// seeded (same texts, same order) and the rabbit is not French; None
/// otherwise (a phrase changed, added or removed by the user is kept).
pub fn localized_phrases(current: &[&str], locale: &str) -> Option<[&'static str; 3]> {
    (!is_french(locale) && current == DEFAULT_PHRASES).then_some(DEFAULT_PHRASES_EN)
}

/// The name of the International Rabbit Day (1.20), as nabz sings it: the
/// name of its performance (`next_names` of `nabbirthdayd_config`, written
/// by nabz and by « Try now » of the card), in French or in English.
pub fn rabbit_day_name(french: bool) -> &'static str {
    if french {
        "Journée internationale du lapin"
    } else {
        "International Rabbit Day"
    }
}

/// The number of phrases of the International Rabbit Day: one a year, in
/// turn (the year modulo this number).
const RABBIT_DAY_YEARS: i16 = 4;

/// The phrases of the International Rabbit Day, one a year
/// ([`rabbit_day_phrase`]), in French: no name in them, nor a gender of the
/// rabbit.
pub const RABBIT_DAY_PHRASES: [&str; RABBIT_DAY_YEARS as usize] = [
    "C'est la Journée internationale du lapin ! Je remue le nez pour te dire bonjour.",
    "Bonne Journée internationale du lapin ! Aujourd'hui, je fais des petits bonds de joie.",
    "Aujourd'hui, c'est la fête de tous les lapins. Merci de prendre soin de moi !",
    "Journée internationale du lapin : oreilles au vent, je te souhaite une belle journée !",
];
/// The same, for a rabbit in another language.
pub const RABBIT_DAY_PHRASES_EN: [&str; RABBIT_DAY_YEARS as usize] = [
    "It's International Rabbit Day! I'm twitching my nose to say hello.",
    "Happy International Rabbit Day! Today, I'm hopping for joy.",
    "Today is the day of all rabbits. Thank you for taking care of me!",
    "International Rabbit Day: ears in the wind, I wish you a lovely day!",
];

/// The phrase of the International Rabbit Day of `year`.
pub fn rabbit_day_phrase(year: i16, french: bool) -> &'static str {
    let phrases = if french {
        RABBIT_DAY_PHRASES
    } else {
        RABBIT_DAY_PHRASES_EN
    };
    phrases[usize::from(year.rem_euclid(RABBIT_DAY_YEARS).unsigned_abs())]
}

/// For SQL, the setting of the International Rabbit Day (table
/// `nabbirthdayd_rabbit_day`, migration 0027 of nabweb-rs), as nabz and
/// its card read it: `enabled`, then `phrase` ([`RabbitDay`]).
pub const SQL_RABBIT_DAY: &str = "SELECT enabled, phrase FROM nabbirthdayd_rabbit_day WHERE id = 1";

/// The setting of the International Rabbit Day: celebrated (by default),
/// and the phrase of the card said in place of the phrase of the year
/// ("": that phrase; [`rabbit_day_text`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RabbitDay {
    pub enabled: bool,
    pub phrase: String,
}

impl Default for RabbitDay {
    fn default() -> RabbitDay {
        RabbitDay {
            enabled: true,
            phrase: String::new(),
        }
    }
}

/// The text said on the International Rabbit Day of `year`: the message of
/// the card (trimmed) in place of the phrase of the year, said as written
/// (no name put in: [`PLACEHOLDER`] stays).
pub fn rabbit_day_text(message: &str, year: i16, french: bool) -> String {
    match message.trim() {
        "" => rabbit_day_phrase(year, french).to_owned(),
        message => message.to_owned(),
    }
}

/// How the message server says a text (field `ton`). A server that cannot
/// vary its voice says every text in the normal tone.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Tone {
    #[default]
    Normal,
    /// More cheerful (`enjoue`, the French word without its accent).
    Enjoue,
    /// Calmer.
    Calme,
}

impl Tone {
    pub const ALL: [Tone; 3] = [Tone::Normal, Tone::Enjoue, Tone::Calme];

    /// Its name: on the wire (`ton`), in the database (column `tone`), in
    /// the forms and in the data of the Telegram buttons.
    pub fn as_str(self) -> &'static str {
        match self {
            Tone::Normal => "normal",
            Tone::Enjoue => "enjoue",
            Tone::Calme => "calme",
        }
    }

    /// The tone of this name; None for any other.
    pub fn from_name(name: &str) -> Option<Tone> {
        Self::ALL.into_iter().find(|tone| tone.as_str() == name)
    }

    /// Its label in the cards of nabweb-rs (an English msgid).
    pub fn label(self) -> &'static str {
        match self {
            Tone::Normal => "Normal",
            Tone::Enjoue => "Cheerful",
            Tone::Calme => "Calm",
        }
    }

    pub fn is_normal(self) -> bool {
        self == Tone::Normal
    }
}

/// The name of the voice of `text` said in `tone`: 16 hexadecimal digits,
/// the first 8 bytes of the SHA-256 of the text, with the tone and a NUL
/// byte before it when it is not the normal one. A wish keeps the name
/// pynab gave it (the normal tone). No collision between tones: every text
/// comes from the database, where a text never holds a NUL byte (a new
/// line would not do: a message may have several lines).
pub fn key(text: &str, tone: Tone) -> String {
    let mut hasher = Sha256::new();
    if !tone.is_normal() {
        hasher.update(tone.as_str().as_bytes());
        hasher.update(b"\0");
    }
    hasher.update(text.as_bytes());
    hasher
        .finalize()
        .iter()
        .take(8)
        .fold(String::with_capacity(16), |mut key, byte| {
            key.push_str(&format!("{byte:02x}"));
            key
        })
}

/// Who made the file of a voice: the message server (an mp3) or the rabbit
/// itself, with Piper (a WAV: [`local_ready`]). The same voice from either
/// is the same [`key`]; the server's is taken first when both are there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    Server,
    Rabbit,
}

impl Origin {
    /// The server's first.
    pub const ALL: [Origin; 2] = [Origin::Server, Origin::Rabbit];

    /// The extension of its files (nabd reads the format in the file).
    pub fn extension(self) -> &'static str {
        match self {
            Origin::Server => "mp3",
            Origin::Rabbit => "wav",
        }
    }

    /// The origin of a file of the folder, by its name; None for any other
    /// file (an unfinished one included).
    pub fn of_file(name: &str) -> Option<Origin> {
        Self::ALL.into_iter().find(|origin| {
            name.strip_suffix(origin.extension())
                .is_some_and(|stem| stem.ends_with('.'))
        })
    }
}

/// The name of the file of the voice `key` ([`key`]) made by `origin`: the
/// cleaning of the folder knows a voice by it.
pub fn file_name(key: &str, origin: Origin) -> String {
    format!("{key}.{}", origin.extension())
}

/// The file of the server of a voice in `folder` (the [`VOICES_DIR`] of
/// the data directory): where its mp3 is downloaded. Whether a voice is
/// there: [`prepared`].
pub fn path(folder: &Path, text: &str, tone: Tone) -> PathBuf {
    folder.join(file_name(&key(text, tone), Origin::Server))
}

/// The voice of `text` said in `tone` is prepared in `folder`: its file is
/// there, from the server or from the rabbit. The one rule of every card
/// and service.
pub fn prepared(folder: &Path, text: &str, tone: Tone) -> bool {
    let key = key(text, tone);
    Origin::ALL
        .into_iter()
        .any(|origin| folder.join(file_name(&key, origin)).exists())
}

/// The name nabd plays a voice by: the file of each [`Origin`], the
/// server's first (nabd plays the first of the alternatives that is there).
pub fn resource(text: &str, tone: Tone) -> String {
    let key = key(text, tone);
    Origin::ALL
        .map(|origin| format!("{RESOURCE_DIR}/{}", file_name(&key, origin)))
        .join(";")
}

/// Every voice of `texts` is [`prepared`] in `folder`.
pub fn all_ready(folder: &Path, texts: &[&str], tone: Tone) -> bool {
    texts.iter().all(|text| prepared(folder, text, tone))
}

/// The [`resource`] of the voice of `text`, if it is [`prepared`] in
/// `folder`.
pub fn ready(folder: &Path, text: &str, tone: Tone) -> Option<String> {
    prepared(folder, text, tone).then(|| resource(text, tone))
}

/// `path` with `.part` added: a file while it is written (a download, a
/// WAV being computed), renamed once complete.
pub fn part_of(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".part");
    PathBuf::from(name)
}

/// `template` with the name in place of every [`PLACEHOLDER`].
pub fn fill(template: &str, name: &str) -> String {
    template.replace(PLACEHOLDER, name)
}

/// The text said before the birthday song: the wish of the card (trimmed),
/// or `default` ([`default_wish`]) if it is empty, with the name.
pub fn wish_text(name: &str, wish: &str, default: &str) -> String {
    let wish = wish.trim();
    fill(if wish.is_empty() { default } else { wish }, name)
}

/// From when the person who scheduled a message at `at` is warned that its
/// voice is not ready: the day before, but never in the first hour after
/// asking (the server needs a moment). Both come from the database: at the
/// edges of the time range (a row written by hand), the result stops there
/// instead of panicking.
pub fn warning_from(at: Timestamp, created_at: Timestamp) -> Timestamp {
    let day_before = at
        .checked_sub(SignedDuration::from_hours(24))
        .unwrap_or(Timestamp::MIN);
    let hour_after = created_at
        .checked_add(SignedDuration::from_hours(1))
        .unwrap_or(Timestamp::MAX);
    day_before.max(hour_after)
}

/// Who asked a scheduled message (column `asked_by`, checked by the
/// migration 0009): the card Messages of nabweb-rs…
pub const ASKED_BY_WEB: &str = "web";
/// … a Telegram account (its chat id follows)…
pub const ASKED_BY_TELEGRAM: &str = "telegram:";
/// … a person of the warren row (her public key in hexadecimal follows).
pub const ASKED_BY_NOSTR: &str = "nostr:";

/// The first statement of the transaction that schedules a message: no
/// other may count or add until it ends (two adds at the same instant
/// would both see a place left), as nabweb-rs adds a phone or a phrase.
pub const SCHEDULE_LOCK: &str = "LOCK TABLE nabmessagesd_scheduled IN SHARE ROW EXCLUSIVE MODE";
/// Then the one that adds it, if there is room: $1 text, $2 tone, $3 at,
/// $4 asked_by, $5 [`MAX_SCHEDULED`], $6 [`own_limit`] (bigint), $7
/// `as_ready` (a message said as soon as its voice is ready, `at` the time
/// it was written: the card of nabweb-rs only, migration 0031). Its one
/// row: the messages waiting before (bigint), the id added (NULL if
/// none); [`scheduled`] reads it.
pub const SCHEDULE: &str = "WITH waiting AS (\
     SELECT count(*) AS total, count(*) FILTER (WHERE asked_by = $4) AS own \
     FROM nabmessagesd_scheduled WHERE NOT said), \
     added AS (\
     INSERT INTO nabmessagesd_scheduled (text, tone, at, asked_by, as_ready) \
     SELECT $1, $2, $3, $4, $7 FROM waiting WHERE total < $5 AND own < $6 \
     RETURNING id) \
     SELECT waiting.total, (SELECT id FROM added) FROM waiting";

/// How long a message « as soon as ready » waits for its voice: not ready
/// by then, it is dropped (the voice cannot be made: no Internet for the
/// download, no espeak-ng).
pub const READY_WITHIN: SignedDuration = SignedDuration::from_hours(24);

/// The messages `asked_by` may have waiting: [`MAX_SCHEDULED_EACH`], or
/// [`MAX_SCHEDULED`] for the card.
pub fn own_limit(asked_by: &str) -> usize {
    if asked_by == ASKED_BY_WEB {
        MAX_SCHEDULED
    } else {
        MAX_SCHEDULED_EACH
    }
}

/// What [`SCHEDULE`] did, from its row: the id added, or why not (with
/// `total` messages waiting before).
pub fn scheduled(total: i64, added: Option<i32>) -> Result<i32, Refusal> {
    match added {
        Some(id) => Ok(id),
        None if usize::try_from(total).is_ok_and(|total| total >= MAX_SCHEDULED) => {
            Err(Refusal::Full)
        }
        None => Err(Refusal::FullForYou),
    }
}

/// Why a message is not scheduled: the same reasons in the card of
/// nabweb-rs and in the commands of nabz, the two that write the table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// The rabbit is not enrolled on a message server: no voice to say it.
    NoVoiceServer,
    /// Empty, longer than [`MAX_TEXT`] characters, or holding a NUL.
    BadText,
    /// Its time has passed.
    Past,
    /// Further ahead than [`SCHEDULED_AHEAD`].
    TooFar,
    /// [`MAX_SCHEDULED`] messages wait already ([`SCHEDULE`]).
    Full,
    /// [`MAX_SCHEDULED_EACH`] messages of this person wait already.
    FullForYou,
}

/// The text to say (trimmed), if it may be: from 1 to [`MAX_TEXT`]
/// characters, no NUL (PostgreSQL stores none, and [`key`] relies on it).
pub fn sayable(text: &str) -> Result<&str, Refusal> {
    let text = text.trim();
    if !(1..=MAX_TEXT).contains(&text.chars().count()) || text.contains('\0') {
        return Err(Refusal::BadText);
    }
    Ok(text)
}

/// The text to schedule ([`sayable`]), if `text` may be said at `at`, `now`.
pub fn schedulable(text: &str, at: Timestamp, now: Timestamp) -> Result<&str, Refusal> {
    let text = sayable(text)?;
    if at <= now {
        return Err(Refusal::Past);
    }
    if at > now + SCHEDULED_AHEAD {
        return Err(Refusal::TooFar);
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One phrase a year, the same in both languages; short (the server
    /// takes [`MAX_TEXT`]), without a name to put in; the message of the
    /// card in its place, as written.
    #[test]
    fn rabbit_day_phrases() {
        for phrase in RABBIT_DAY_PHRASES.iter().chain(&RABBIT_DAY_PHRASES_EN) {
            assert!(phrase.chars().count() < 100, "{phrase}");
            assert!(!phrase.contains(PLACEHOLDER), "{phrase}");
        }
        assert_eq!(rabbit_day_phrase(2027, true), RABBIT_DAY_PHRASES[3]);
        assert_eq!(rabbit_day_phrase(2028, false), RABBIT_DAY_PHRASES_EN[0]);
        assert_eq!(rabbit_day_phrase(-1, true), RABBIT_DAY_PHRASES[3]);
        assert_eq!(rabbit_day_text(" \n", 2029, true), RABBIT_DAY_PHRASES[1]);
        assert_eq!(
            rabbit_day_text(" Bravo {prénom} ! ", 2029, true),
            "Bravo {prénom} !"
        );
        assert_ne!(rabbit_day_name(true), rabbit_day_name(false));
    }

    #[test]
    fn same_name_as_the_python_version() {
        // hashlib.sha256("Joyeux anniversaire Élise !".encode()).hexdigest()[:16]
        assert_eq!(
            key("Joyeux anniversaire Élise !", Tone::Normal),
            "aa082c56eabbd094"
        );
    }

    #[test]
    fn the_tone_changes_the_name() {
        let names: Vec<String> = Tone::ALL.iter().map(|tone| key("Coucou", *tone)).collect();
        assert_ne!(names[0], names[1]);
        assert_ne!(names[1], names[2]);
        assert_ne!(names[0], names[2]);
        // A text of several lines that starts with the name of a tone is
        // not that tone.
        assert_ne!(
            key("Coucou", Tone::Enjoue),
            key("enjoue\nCoucou", Tone::Normal)
        );
        for name in names {
            assert_eq!(name.len(), 16);
            assert!(name.bytes().all(|byte| byte.is_ascii_hexdigit()));
        }
    }

    #[test]
    fn file_and_resource() {
        let folder = Path::new(VOICES_DIR);
        assert_eq!(
            path(folder, "Joyeux anniversaire Élise !", Tone::Normal),
            folder.join("aa082c56eabbd094.mp3")
        );
        assert_eq!(
            resource("Joyeux anniversaire Élise !", Tone::Normal),
            "nabbirthdayd/voices/aa082c56eabbd094.mp3;nabbirthdayd/voices/aa082c56eabbd094.wav"
        );
        assert_eq!(
            file_name("aa082c56eabbd094", Origin::Server),
            "aa082c56eabbd094.mp3"
        );
        assert_eq!(
            file_name("aa082c56eabbd094", Origin::Rabbit),
            "aa082c56eabbd094.wav"
        );
        // nabd finds `<service>/<rest>` in `<service>/sounds/<service>/<rest>`.
        assert_eq!(
            format!("nabbirthdayd/sounds/{RESOURCE_DIR}"),
            VOICES_DIR,
            "the resource and the folder name the same place"
        );
    }

    /// A voice made by the rabbit (WAV) is prepared as the server's (mp3).
    #[test]
    fn the_file_that_is_there() -> std::io::Result<()> {
        let folder = tempfile::tempdir()?;
        let (text, tone) = ("Bonne nuit", Tone::Calme);
        let [mp3, wav] =
            Origin::ALL.map(|origin| folder.path().join(file_name(&key(text, tone), origin)));
        assert_eq!(path(folder.path(), text, tone), mp3);
        assert!(!prepared(folder.path(), text, tone));
        assert!(!all_ready(folder.path(), &[text], tone));
        std::fs::write(&wav, b"RIFF")?;
        assert!(prepared(folder.path(), text, tone));
        assert_eq!(ready(folder.path(), text, tone), Some(resource(text, tone)));
        std::fs::remove_file(&wav)?;
        std::fs::write(&mp3, b"ID3")?;
        assert!(all_ready(folder.path(), &[text], tone));
        assert_eq!(
            part_of(&wav),
            folder.path().join(format!("{}.wav.part", key(text, tone)))
        );
        assert_eq!(
            Origin::of_file("0123456789abcdef.wav"),
            Some(Origin::Rabbit)
        );
        assert_eq!(
            Origin::of_file("0123456789abcdef.mp3"),
            Some(Origin::Server)
        );
        for other in [
            "0123456789abcdef.wav.part",
            "0123456789abcdef.part",
            "wav",
            "LISEZMOI.txt",
        ] {
            assert_eq!(Origin::of_file(other), None, "{other}");
        }
        Ok(())
    }

    #[test]
    fn default_and_custom_wishes() {
        assert_eq!(
            wish_text("Léa", "", DEFAULT_WISH),
            "Joyeux anniversaire Léa !"
        );
        assert_eq!(
            wish_text("Léa", "  ", DEFAULT_WISH),
            "Joyeux anniversaire Léa !"
        );
        assert_eq!(
            wish_text("Léa", "", default_wish("en_US")),
            "Happy birthday Léa!"
        );
        assert_eq!(
            wish_text("Léa", " Bravo {prénom} ", DEFAULT_WISH_EN),
            "Bravo Léa"
        );
        assert_eq!(
            wish_text("Tom", "Bravo {prénom}, {prénom} !", DEFAULT_WISH),
            "Bravo Tom, Tom !"
        );
        assert_eq!(wish_text("Tom", "Hourra !", DEFAULT_WISH), "Hourra !");
        assert_eq!(fill("Te revoilà, {prénom} !", "Léa"), "Te revoilà, Léa !");
    }

    /// French for fr_*, English for every other locale (an empty or short
    /// one too); the phrases replaced only when exactly the seeded ones.
    #[test]
    fn texts_in_the_language_of_the_rabbit() {
        for french in ["fr_FR", "fr_CA", "FR_fr"] {
            assert_eq!(default_wish(french), DEFAULT_WISH, "{french}");
            assert_eq!(
                localized_phrases(&DEFAULT_PHRASES, french),
                None,
                "{french}"
            );
        }
        for other in ["en_US", "de_DE", "ja_JP", "", "f"] {
            assert_eq!(default_wish(other), DEFAULT_WISH_EN, "{other}");
            assert_eq!(
                localized_phrases(&DEFAULT_PHRASES, other),
                Some(DEFAULT_PHRASES_EN),
                "{other}"
            );
        }
        let [first, second, third] = DEFAULT_PHRASES;
        for changed in [
            &[first, second][..],
            &[first, second, third, "Salut {prénom}"][..],
            &[second, first, third][..],
            &[first, second, "Contente de te revoir {prénom}."][..],
            &[][..],
        ] {
            assert_eq!(localized_phrases(changed, "en_US"), None, "{changed:?}");
        }
        for phrase in DEFAULT_PHRASES_EN.iter().chain([&DEFAULT_WISH_EN]) {
            assert!(phrase.contains(PLACEHOLDER), "{phrase}");
        }
    }

    #[test]
    fn tone_names() {
        for tone in Tone::ALL {
            assert_eq!(Tone::from_name(tone.as_str()), Some(tone));
        }
        assert_eq!(Tone::from_name("Enjoue"), None);
        assert_eq!(Tone::from_name("enjoué"), None);
        assert_eq!(Tone::from_name(""), None);
        assert_eq!(Tone::default(), Tone::Normal);
    }

    #[test]
    fn warned_the_day_before_but_not_at_once() -> Result<(), jiff::Error> {
        let at: Timestamp = "2026-12-14T08:00:00Z".parse()?;
        // Scheduled a week before: warned 24 hours before.
        let early: Timestamp = "2026-12-07T08:00:00Z".parse()?;
        assert_eq!(warning_from(at, early), "2026-12-13T08:00:00Z".parse()?);
        // Scheduled two hours before: warned one hour after asking.
        let late: Timestamp = "2026-12-14T06:00:00Z".parse()?;
        assert_eq!(warning_from(at, late), "2026-12-14T07:00:00Z".parse()?);
        // At the edges of the range: no panic.
        assert_eq!(
            warning_from(Timestamp::MIN, early),
            early + SignedDuration::from_hours(1)
        );
        assert_eq!(warning_from(at, Timestamp::MAX), Timestamp::MAX);
        Ok(())
    }

    #[test]
    fn full_for_all_or_for_one() {
        assert_eq!(scheduled(3, Some(7)), Ok(7));
        assert_eq!(scheduled(MAX_SCHEDULED as i64, None), Err(Refusal::Full));
        assert_eq!(scheduled(12, None), Err(Refusal::FullForYou));
        assert_eq!(own_limit(ASKED_BY_WEB), MAX_SCHEDULED);
        assert_eq!(own_limit("telegram:42"), MAX_SCHEDULED_EACH);
        const { assert!(MAX_SCHEDULED_EACH < MAX_SCHEDULED) };
    }

    #[test]
    fn schedule_in_the_past_refused() -> Result<(), jiff::Error> {
        let now: Timestamp = "2026-12-12T10:00:00Z".parse()?;
        let soon = now + SignedDuration::from_mins(1);
        assert_eq!(schedulable(" Coucou ", soon, now), Ok("Coucou"));
        assert_eq!(schedulable("Coucou", now, now), Err(Refusal::Past));
        assert_eq!(
            schedulable("Coucou", now - SignedDuration::from_secs(1), now),
            Err(Refusal::Past)
        );
        assert_eq!(
            schedulable("Coucou", now + SCHEDULED_AHEAD, now),
            Ok("Coucou")
        );
        assert_eq!(
            schedulable(
                "Coucou",
                now + SCHEDULED_AHEAD + SignedDuration::from_secs(1),
                now
            ),
            Err(Refusal::TooFar)
        );
        assert_eq!(schedulable("  ", soon, now), Err(Refusal::BadText));
        assert_eq!(schedulable("a\0b", soon, now), Err(Refusal::BadText));
        // MAX_TEXT characters, not bytes.
        let longest = "é".repeat(MAX_TEXT);
        assert_eq!(schedulable(&longest, soon, now), Ok(longest.as_str()));
        let longer = "é".repeat(MAX_TEXT + 1);
        assert_eq!(schedulable(&longer, soon, now), Err(Refusal::BadText));
        Ok(())
    }
}
