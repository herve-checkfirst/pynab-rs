//! The Telegram side of the commands (`crate::commands`): the menu, the
//! buttons and their data, the pairing codes (no I/O).
//!
//! The callback data of the buttons, internal, is English; the texts are
//! French, as those of the commands.

use jiff::Timestamp;

use super::api::Buttons;
use crate::commands::remote::Unit;
use crate::commands::{Action, Channel, Choice, Choices, Command, Power, Recipient};
use nabvoices::Tone;

/// Menu of Telegram (setMyCommands): every command it offers but /start,
/// and but those of the remote help ([`Command::is_remote_help`]) while
/// its switch is off (`remote_help_on` false).
pub fn menu(remote_help_on: bool) -> Vec<(&'static str, &'static str)> {
    Command::ALL
        .iter()
        .filter(|entry| {
            entry.command != Command::Start
                && entry.command.offered(Channel::Telegram, true)
                && (remote_help_on || !entry.command.is_remote_help())
        })
        .map(|entry| (entry.name, entry.menu))
        .collect()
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
            ("⏰ Programmer", Command::Schedule),
            ("📋 Programmés", Command::ListScheduled),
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
        row(&[("🌦 Météo", Command::Weather), ("🌧️ Pluie", Command::Rain)]),
        row(&[("🎭 Cadavre exquis", Command::Corpse)]),
        row(&[
            ("🎧 Podcast", Command::Podcast),
            ("📻 Radio", Command::Radio),
        ]),
        row(&[("🎵 Quel est ce morceau ?", Command::Song)]),
        row(&[
            ("🔄 Redémarrer", Command::Reboot),
            ("⏻ Éteindre", Command::Shutdown),
        ]),
    ]
}

// ---------- Buttons ----------

/// Data of a pressed button: an action of the commands.
pub type Callback = Action;

/// The id of a radio of the list: digits only (no sign), as many as an
/// `i32` holds.
fn radio_id(value: &str) -> Option<i32> {
    if value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    value.parse().ok()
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
            "radio" => radio_id(value).map(Callback::Radio),
            "unsched" => value.parse().ok().map(Callback::Unschedule),
            "restart" => Unit::from_name(value).map(Callback::Restart),
            "rain" => match value {
                "on" => Some(Callback::RainAlerts(true)),
                "off" => Some(Callback::RainAlerts(false)),
                _ => None,
            },
            "confirm" => match value.split_once(':') {
                Some((command, unit)) if command == Command::Restart.name() => {
                    Unit::from_name(unit).map(Power::Restart)
                }
                Some(_) => None,
                None => Command::from_name(value).and_then(Power::of),
            }
            .map(|power| Callback::Confirm(Some(power))),
            _ => None,
        }
    }

    /// The data of its button (read back by [`Callback::parse`]).
    pub fn data(&self) -> String {
        match self {
            Callback::Command(command) => format!("cmd:{}", command.name()),
            Callback::Recipient(Recipient::All) => "to:all".to_owned(),
            Callback::Recipient(Recipient::Cancel) => "to:cancel".to_owned(),
            Callback::Recipient(Recipient::Rabbit(id)) => format!("to:{id}"),
            Callback::Tone(None) => "tone:cancel".to_owned(),
            Callback::Tone(Some(tone)) => format!("tone:{}", tone.as_str()),
            Callback::Confirm(None) => "confirm:cancel".to_owned(),
            // `/relancer` and its service: « confirm:relancer:nabd-rs ».
            Callback::Confirm(Some(Power::Restart(unit))) => {
                format!("confirm:{}:{}", Command::Restart.name(), unit.name())
            }
            Callback::Confirm(Some(power)) => format!("confirm:{}", power.command().name()),
            Callback::Dance(name) => format!("chor:{name}"),
            Callback::Podcast(id) => format!("pod:{id}"),
            Callback::Radio(id) => format!("radio:{id}"),
            Callback::Unschedule(id) => format!("unsched:{id}"),
            Callback::Restart(unit) => format!("restart:{}", unit.name()),
            Callback::RainAlerts(true) => "rain:on".to_owned(),
            Callback::RainAlerts(false) => "rain:off".to_owned(),
            // Commands of Nostr only (`Command::offered`): never a button.
            Callback::Think(_)
            | Callback::DanceFor(_)
            | Callback::GiveDance(..)
            | Callback::ShareKind(_)
            | Callback::Share(_)
            | Callback::ShareTo(..) => String::new(),
        }
    }
}

/// The buttons of an answer.
pub fn buttons(choices: &Choices) -> Buttons {
    match choices {
        Choices::None => Vec::new(),
        Choices::Menu => menu_buttons(),
        Choices::List(rows) => rows
            .iter()
            .map(|row| {
                row.iter()
                    .map(|choice: &Choice| (choice.label.clone(), choice.action.data()))
                    .collect()
            })
            .collect(),
        Choices::Confirm(power) => vec![vec![
            (
                format!("Oui, {}", power.verb()),
                Callback::Confirm(Some(*power)).data(),
            ),
            ("Non".to_owned(), Callback::Confirm(None).data()),
        ]],
        // A button a row, under the numbered lines of the text.
        Choices::Unschedule(_) => choices
            .actions()
            .iter()
            .enumerate()
            .map(|(index, action)| vec![(format!("Annuler {}", index + 1), action.data())])
            .collect(),
    }
}

// ---------- Pairing ----------

/// Same alphabet as the codes of the message server: no 0/O, 1/I/L.
pub const PAIRING_ALPHABET: &str = "ABCDEFGHJKMNPQRSTUVWXYZ23456789";
/// Wrong codes tolerated per conversation, for the pending code.
pub const PAIRING_MAX_FAILURES: u32 = 5;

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

/// The entered code is the pending pairing code, not expired.
pub fn code_matches(
    entered: &str,
    expected: &str,
    expires: Option<Timestamp>,
    now: Timestamp,
) -> bool {
    code_pending(expected, expires, now)
        && crate::services::same_secret(&normalize_code(entered), expected)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::{recipient_choices, tone_choices};
    use jiff::SignedDuration;

    #[test]
    fn menu_has_every_command_but_start() {
        let menu = menu(true);
        // 1.7: /radio; 1.8: /programmer, /programmes; 1.10.0: /morceau;
        // 1.20.0: the remote help, /recaler; 1.24.0: /pluie; 1.25.0:
        // /cadavre. The ears (/oreilles) are the warren's, not offered here.
        assert_eq!(menu.len(), 22);
        assert!(
            menu.iter()
                .all(|(name, _)| *name != "start" && *name != "oreilles")
        );
        for name in ["mettreajour", "relancer", "journal", "recaler"] {
            assert!(menu.iter().any(|(listed, _)| *listed == name), "{name}");
        }
        // Telegram refuses a command without its description (1 to 256
        // characters).
        for (name, description) in &menu {
            assert!((1..=256).contains(&description.chars().count()), "{name}");
        }
        // The remote help off (1.21.0): its three commands alone go.
        let without: Vec<_> = menu
            .iter()
            .filter(|(name, _)| !["mettreajour", "relancer", "journal"].contains(name))
            .copied()
            .collect();
        assert_eq!(super::menu(false), without);
        assert_eq!(without.len(), 19);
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
            Some(Callback::Confirm(Some(Power::Shutdown)))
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
        // 1.20.0: the service of `/relancer`, from its list only.
        assert_eq!(
            Callback::parse("restart:nabd-rs"),
            Some(Callback::Restart(Unit::NabdRs))
        );
        assert_eq!(
            Callback::parse("confirm:relancer:nabz-bt"),
            Some(Callback::Confirm(Some(Power::Restart(Unit::NabzBt))))
        );
        for refused in [
            "restart:postgresql",
            "restart:",
            "confirm:relancer",
            "confirm:relancer:",
            "confirm:relancer:sshd",
            "confirm:redemarrer:nabz",
            "confirm:mettreajour:nabz",
            "rain:",
            "rain:yes",
        ] {
            assert_eq!(Callback::parse(refused), None, "{refused}");
        }
        assert_eq!(Callback::parse("to:x"), None);
        assert_eq!(Callback::parse("nimporte"), None);
        // 1.10.1: the radios, by their id in the list.
        assert_eq!(Callback::parse("radio:12"), Some(Callback::Radio(12)));
        for refused in [
            "radio:",
            "radio:d0:02",
            "radio:+3",
            "radio:-3",
            "radio:../x",
            "radio:99999999999",
            "radio:2147483648",
        ] {
            assert_eq!(Callback::parse(refused), None, "{refused}");
        }
    }

    /// The data of every button is read back as the same action.
    #[test]
    fn callback_data_read_back() {
        for action in [
            Callback::Command(Command::Radio),
            Callback::Recipient(Recipient::Rabbit(7)),
            Callback::Recipient(Recipient::All),
            Callback::Recipient(Recipient::Cancel),
            Callback::Tone(None),
            Callback::Tone(Some(Tone::Calme)),
            Callback::Confirm(None),
            Callback::Confirm(Some(Power::Reboot)),
            Callback::Confirm(Some(Power::Upgrade)),
            Callback::RainAlerts(true),
            Callback::RainAlerts(false),
            Callback::Dance("fete".to_owned()),
            Callback::Podcast(3),
            Callback::Radio(2),
            Callback::Unschedule(12),
        ]
        .into_iter()
        .chain(Unit::ALL.map(Callback::Restart))
        .chain(Unit::ALL.map(|unit| Callback::Confirm(Some(Power::Restart(unit)))))
        {
            assert_eq!(Callback::parse(&action.data()), Some(action.clone()));
            // Telegram keeps 64 bytes of a button.
            assert!(action.data().len() <= 64, "{action:?}");
        }
    }

    #[test]
    fn confirm_buttons_read_back() {
        let rows = buttons(&Choices::Confirm(Power::Shutdown));
        assert_eq!(
            rows,
            vec![vec![
                ("Oui, éteindre".to_owned(), "confirm:eteindre".to_owned()),
                ("Non".to_owned(), "confirm:cancel".to_owned()),
            ]]
        );
    }

    #[test]
    fn recipient_buttons_end_with_all_and_cancel() {
        let rows = buttons(&Choices::List(recipient_choices(&[(2, "Nabz".to_owned())])));
        assert_eq!(rows[0], vec![("Nabz".to_owned(), "to:2".to_owned())]);
        assert_eq!(rows[1][0].1, "to:all");
        assert_eq!(rows[1][1].1, "to:cancel");
    }

    #[test]
    fn tone_buttons_offer_every_tone_then_cancel() {
        let rows = buttons(&Choices::List(tone_choices()));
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

    /// `/programmes`: a button « Annuler n » under each numbered line.
    #[test]
    fn cancel_buttons_one_a_row() {
        let rows = buttons(&Choices::Unschedule(vec![7, 3]));
        assert_eq!(
            rows,
            vec![
                vec![("Annuler 1".to_owned(), "unsched:7".to_owned())],
                vec![("Annuler 2".to_owned(), "unsched:3".to_owned())],
            ]
        );
        assert_eq!(Callback::parse("unsched:x"), None);
        assert_eq!(Callback::parse("unsched:"), None);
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
