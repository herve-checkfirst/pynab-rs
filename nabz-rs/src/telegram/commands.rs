//! Commands of the Telegram bot: parsing, menu, pairing codes, buttons
//! (no I/O).
//!
//! The bot speaks French: it is meant for the family of the rabbit's owner,
//! so its texts are written here in French. Command names are French too
//! (users type them); callback data of the buttons, internal, is English.

use jiff::{SignedDuration, Timestamp};

use super::api::Buttons;
use crate::voice::Tone;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Start,
    Help,
    Health,
    Message,
    Sleep,
    WakeUp,
    Taichi,
    Mood,
    Weather,
    Dance,
    Podcast,
    Reboot,
    Shutdown,
}

impl Command {
    /// Every command, with its French name and the description of the menu.
    pub const ALL: [(Command, &'static str, &'static str); 13] = [
        (Command::Health, "etat", "État de santé du lapin"),
        (
            Command::Message,
            "message",
            "Faire dire un message à un lapin",
        ),
        (Command::Sleep, "dormir", "Endormir le lapin"),
        (Command::WakeUp, "reveiller", "Réveiller le lapin"),
        (Command::Taichi, "taichi", "Tai chi"),
        (Command::Mood, "humeur", "Une humeur au hasard"),
        (
            Command::Weather,
            "meteo",
            "La météo d'aujourd'hui et de demain",
        ),
        (
            Command::Dance,
            "danse",
            "Une de mes chorégraphies (page Chorégraphies)",
        ),
        (
            Command::Podcast,
            "podcast",
            "Le dernier épisode d'un de mes podcasts",
        ),
        (Command::Reboot, "redemarrer", "Redémarrer le lapin"),
        (Command::Shutdown, "eteindre", "Éteindre le lapin"),
        (Command::Help, "aide", "Ce que je sais faire"),
        (Command::Start, "start", ""),
    ];

    pub fn from_name(name: &str) -> Option<Command> {
        Self::ALL
            .iter()
            .find(|(_, known, _)| *known == name)
            .map(|(command, _, _)| *command)
    }

    pub fn name(self) -> &'static str {
        Self::ALL
            .iter()
            .find(|(command, _, _)| *command == self)
            .map_or("", |(_, name, _)| name)
    }

    /// Menu of Telegram (setMyCommands): every command but /start.
    pub fn menu() -> Vec<(&'static str, &'static str)> {
        Self::ALL
            .iter()
            .filter(|(command, _, _)| *command != Command::Start)
            .map(|(_, name, description)| (*name, *description))
            .collect()
    }

    /// Reboot or shut-down: words of the bot and mode of nabd.
    pub fn power(self) -> Option<Power> {
        match self {
            Command::Shutdown => Some(Power {
                verb: "éteindre",
                nabd_mode: "shutdown",
                warning: "\nUne fois éteint, il faudra le débrancher et le rebrancher pour le rallumer.",
                answer: "Le lapin s'éteint. Bonne nuit ! 💤",
            }),
            Command::Reboot => Some(Power {
                verb: "redémarrer",
                nabd_mode: "reboot",
                warning: "",
                answer: "Le lapin redémarre, il revient dans 2 à 3 minutes.",
            }),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Power {
    pub verb: &'static str,
    pub nabd_mode: &'static str,
    pub warning: &'static str,
    pub answer: &'static str,
}

pub const HELP: &str = "Je suis {name}. Choisis ci-dessous, ou tape une commande :\n\
    /etat : santé du lapin (mémoire, Wi-Fi, mises à jour…)\n\
    /message texte : le faire dire, avec sa voix, à un lapin\n\
    /dormir, /reveiller\n\
    /taichi, /humeur\n\
    /meteo : la météo d'aujourd'hui et de demain, dite par le lapin\n\
    /danse : une des chorégraphies composées dans la page Chorégraphies\n\
    /podcast : le dernier épisode d'un des podcasts de la ligne Podcasts\n\
    /redemarrer, /eteindre";

pub fn help(name: &str) -> String {
    HELP.replace("{name}", name)
}

/// Inline buttons of the menu.
pub fn menu_buttons() -> Buttons {
    let row = |items: &[(&str, Command)]| {
        items
            .iter()
            .map(|(label, command)| ((*label).to_owned(), format!("cmd:{}", command.name())))
            .collect()
    };
    vec![
        row(&[
            ("🩺 État", Command::Health),
            ("💬 Message", Command::Message),
        ]),
        row(&[
            ("😴 Dormir", Command::Sleep),
            ("☀️ Réveiller", Command::WakeUp),
        ]),
        row(&[
            ("🥋 Tai chi", Command::Taichi),
            ("🎲 Humeur", Command::Mood),
            ("💃 Danse", Command::Dance),
        ]),
        row(&[
            ("🌦 Météo", Command::Weather),
            ("🎧 Podcast", Command::Podcast),
        ]),
        row(&[
            ("🔄 Redémarrer", Command::Reboot),
            ("⏻ Éteindre", Command::Shutdown),
        ]),
    ]
}

/// `/command@bot argument` (the argument may start on the next line).
/// Plain text and unknown commands give `(None, text)`.
pub fn parse(text: &str) -> (Option<Command>, String) {
    let text = text.trim();
    let Some(rest) = text.strip_prefix('/') else {
        return (None, text.to_owned());
    };
    let (head, argument) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
    let name = head.split('@').next().unwrap_or_default().to_lowercase();
    match Command::from_name(&name) {
        Some(command) => (Some(command), argument.trim().to_owned()),
        None => (None, text.to_owned()),
    }
}

// ---------- Buttons ----------

/// Who should say a message (callback data `to:…`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Recipient {
    All,
    Rabbit(i64),
    Cancel,
}

/// Data of a pressed button.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Callback {
    Command(Command),
    Recipient(Recipient),
    /// `None`: the answer is "no".
    Confirm(Option<Command>),
    /// How the message is said (`tone:…`); `None`: cancelled.
    Tone(Option<Tone>),
    /// A saved choreography to play (`chor:<name>`).
    Dance(String),
    /// The episode of a podcast to play (`pod:<feed id>`).
    Podcast(i32),
}

impl Callback {
    pub fn parse(data: &str) -> Option<Callback> {
        let (kind, value) = data.split_once(':')?;
        match kind {
            "cmd" => Command::from_name(value).map(Callback::Command),
            "to" => match value {
                "all" => Some(Callback::Recipient(Recipient::All)),
                "cancel" => Some(Callback::Recipient(Recipient::Cancel)),
                id => id
                    .parse()
                    .ok()
                    .map(|id| Callback::Recipient(Recipient::Rabbit(id))),
            },
            "tone" if value == "cancel" => Some(Callback::Tone(None)),
            "tone" => Tone::from_name(value).map(|tone| Callback::Tone(Some(tone))),
            "confirm" if value == "cancel" => Some(Callback::Confirm(None)),
            "chor" if nabchor::valid_name(value) => Some(Callback::Dance(value.to_owned())),
            "pod" => value.parse().ok().map(Callback::Podcast),
            "confirm" => Command::from_name(value)
                .filter(|command| command.power().is_some())
                .map(|command| Callback::Confirm(Some(command))),
            _ => None,
        }
    }
}

/// Buttons of the saved choreographies: (name, title), one per row.
pub fn dance_buttons(saved: &[(String, String)]) -> Buttons {
    saved
        .iter()
        .map(|(name, title)| vec![(title.chars().take(40).collect(), format!("chor:{name}"))])
        .collect()
}

/// Buttons of the podcasts with an episode: (feed id, name), one per row.
pub fn podcast_buttons(feeds: &[(i32, String)]) -> Buttons {
    feeds
        .iter()
        .map(|(id, name)| vec![(name.chars().take(40).collect(), format!("pod:{id}"))])
        .collect()
}

/// Buttons to choose who says the message: (id, name) of the rabbits.
pub fn recipient_buttons(rabbits: &[(i64, String)]) -> Buttons {
    let mut rows: Buttons = rabbits
        .iter()
        .map(|(id, name)| vec![(name.chars().take(40).collect(), format!("to:{id}"))])
        .collect();
    rows.push(vec![
        ("Tous les lapins".to_owned(), "to:all".to_owned()),
        ("Annuler".to_owned(), "to:cancel".to_owned()),
    ]);
    rows
}

/// Buttons to choose the tone of the message, then send it.
pub fn tone_buttons() -> Buttons {
    vec![
        Tone::ALL
            .iter()
            .map(|tone| {
                (
                    tone_button(*tone).to_owned(),
                    format!("tone:{}", tone.as_str()),
                )
            })
            .collect(),
        vec![("Annuler".to_owned(), "tone:cancel".to_owned())],
    ]
}

fn tone_button(tone: Tone) -> &'static str {
    match tone {
        Tone::Normal => "🙂 Normal",
        Tone::Enjoue => "😄 Enjoué",
        Tone::Calme => "😌 Calme",
    }
}

/// The tone in the confirmation, " (ton enjoué)"; nothing for the normal one.
pub fn tone_mention(tone: Tone) -> &'static str {
    match tone {
        Tone::Normal => "",
        Tone::Enjoue => " (ton enjoué)",
        Tone::Calme => " (ton calme)",
    }
}

pub fn confirm_buttons(command: Command, power: Power) -> Buttons {
    vec![vec![
        (
            format!("Oui, {}", power.verb),
            format!("confirm:{}", command.name()),
        ),
        ("Non".to_owned(), "confirm:cancel".to_owned()),
    ]]
}

// ---------- Pairing ----------

/// Same alphabet as the codes of the message server: no 0/O, 1/I/L.
pub const PAIRING_ALPHABET: &str = "ABCDEFGHJKMNPQRSTUVWXYZ23456789";
/// Wrong codes tolerated per conversation, for the pending code.
pub const PAIRING_MAX_FAILURES: u32 = 5;
/// A message waits this long for its recipient, a confirmation for its "yes".
pub fn pending_validity() -> SignedDuration {
    SignedDuration::from_mins(10)
}
pub fn confirm_validity() -> SignedDuration {
    SignedDuration::from_mins(2)
}

/// Code as typed or sent by a t.me link (with or without dash): `K7PM-Q3XD`.
pub fn normalize_code(code: &str) -> String {
    let chars: String = code
        .to_uppercase()
        .chars()
        .filter(|c| PAIRING_ALPHABET.contains(*c))
        .collect();
    if chars.len() == 8 {
        format!("{}-{}", &chars[..4], &chars[4..])
    } else {
        String::new()
    }
}

pub fn code_pending(expected: &str, expires: Option<Timestamp>, now: Timestamp) -> bool {
    !expected.is_empty() && expires.is_some_and(|expires| now < expires)
}

/// Comparison in constant time: the code is a secret.
fn same_secret(a: &str, b: &str) -> bool {
    a.len() == b.len()
        && a.bytes()
            .zip(b.bytes())
            .fold(0u8, |difference, (x, y)| difference | (x ^ y))
            == 0
}

/// The entered code is the pending pairing code, not expired.
pub fn code_matches(
    entered: &str,
    expected: &str,
    expires: Option<Timestamp>,
    now: Timestamp,
) -> bool {
    code_pending(expected, expires, now) && same_secret(&normalize_code(entered), expected)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_with_argument() {
        assert_eq!(
            parse("/message Bonne nuit !"),
            (Some(Command::Message), "Bonne nuit !".to_owned())
        );
    }

    #[test]
    fn command_addressed_to_the_bot() {
        assert_eq!(
            parse("/etat@NabzBot"),
            (Some(Command::Health), String::new())
        );
    }

    #[test]
    fn argument_on_the_next_line() {
        assert_eq!(
            parse("/message\nBonjour mamie"),
            (Some(Command::Message), "Bonjour mamie".to_owned())
        );
    }

    #[test]
    fn plain_text_and_unknown_command() {
        assert_eq!(parse("coucou"), (None, "coucou".to_owned()));
        assert_eq!(parse("/rm -rf"), (None, "/rm -rf".to_owned()));
    }

    #[test]
    fn menu_has_every_command_but_start() {
        let menu = Command::menu();
        assert_eq!(menu.len(), 12);
        assert!(menu.iter().all(|(name, _)| *name != "start"));
    }

    #[test]
    fn callbacks() {
        assert_eq!(
            Callback::parse("cmd:etat"),
            Some(Callback::Command(Command::Health))
        );
        assert_eq!(
            Callback::parse("to:2"),
            Some(Callback::Recipient(Recipient::Rabbit(2)))
        );
        assert_eq!(
            Callback::parse("to:all"),
            Some(Callback::Recipient(Recipient::All))
        );
        assert_eq!(
            Callback::parse("confirm:eteindre"),
            Some(Callback::Confirm(Some(Command::Shutdown)))
        );
        assert_eq!(
            Callback::parse("confirm:cancel"),
            Some(Callback::Confirm(None))
        );
        assert_eq!(
            Callback::parse("tone:enjoue"),
            Some(Callback::Tone(Some(Tone::Enjoue)))
        );
        assert_eq!(
            Callback::parse("tone:normal"),
            Some(Callback::Tone(Some(Tone::Normal)))
        );
        assert_eq!(Callback::parse("tone:cancel"), Some(Callback::Tone(None)));
        // Only power commands are confirmed; garbage is ignored.
        assert_eq!(Callback::parse("tone:joyeux"), None);
        assert_eq!(Callback::parse("confirm:taichi"), None);
        assert_eq!(Callback::parse("to:x"), None);
        assert_eq!(Callback::parse("nimporte"), None);
    }

    #[test]
    fn recipient_buttons_end_with_all_and_cancel() {
        let rows = recipient_buttons(&[(2, "Nabz".to_owned())]);
        assert_eq!(rows[0], vec![("Nabz".to_owned(), "to:2".to_owned())]);
        assert_eq!(rows[1][0].1, "to:all");
        assert_eq!(rows[1][1].1, "to:cancel");
    }

    #[test]
    fn tone_buttons_offer_every_tone_then_cancel() {
        let rows = tone_buttons();
        let data: Vec<&str> = rows[0].iter().map(|(_, data)| data.as_str()).collect();
        assert_eq!(data, ["tone:normal", "tone:enjoue", "tone:calme"]);
        assert_eq!(rows[0][1].0, "😄 Enjoué");
        assert_eq!(
            rows[1],
            vec![("Annuler".to_owned(), "tone:cancel".to_owned())]
        );
        for (_, data) in rows.iter().flatten() {
            assert!(Callback::parse(data).is_some(), "{data}");
        }
    }

    #[test]
    fn same_alphabet_as_the_voice_server() {
        for ambiguous in ['0', '1', 'I', 'L', 'O'] {
            assert!(!PAIRING_ALPHABET.contains(ambiguous));
        }
    }

    #[test]
    fn code_from_link_or_typed() {
        let now = Timestamp::now();
        let expires = Some(now + SignedDuration::from_mins(1));
        for entered in ["K7PM-Q3XD", "k7pmq3xd", " K7PM Q3XD "] {
            assert!(
                code_matches(entered, "K7PM-Q3XD", expires, now),
                "{entered}"
            );
        }
    }

    #[test]
    fn wrong_expired_or_no_code() {
        let now = Timestamp::now();
        let later = Some(now + SignedDuration::from_mins(1));
        assert!(!code_matches("AAAA-BBBB", "K7PM-Q3XD", later, now));
        assert!(!code_matches("K7PM-Q3XD", "K7PM-Q3XD", Some(now), now));
        assert!(!code_matches("", "", later, now));
    }
}
