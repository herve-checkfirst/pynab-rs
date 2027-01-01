//! The commands of the rabbit, whatever the channel they come by: the
//! Telegram bot (`crate::telegram`) and the private messages of the people
//! allowed in the warren row (`crate::people`, Nostr). One list of commands,
//! one parser, one way of doing each of them ([`Desk`]); each channel shows
//! the answer its own way (Telegram: buttons; Nostr: a numbered list).
//!
//! The commands speak French: they are meant for the family of the rabbit's
//! owner, so their texts are written here in French. Command names are
//! French too (people type them).
//!
//! - [`desk`]: the conversations and what each command does;
//! - [`world`]: the rabbit as the commands see it (a trait, and the real one);
//! - [`health`]: the figures of `/etat`;
//! - [`remote`]: the remote help (`/mettreajour`, `/relancer`, `/journal`);
//! - [`journal`]: the last errors of `/journal`, written and masked;
//! - [`when`]: the day and the hour of `/programmer`.

pub mod desk;
pub mod health;
pub mod journal;
pub mod remote;
pub mod when;
pub mod world;

pub use desk::Desk;
pub use world::World;

use std::time::Duration;

use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use nabpresence::warren::FamilyRole;
use nabvoices::{MAX_SCHEDULED, MAX_SCHEDULED_EACH, MAX_TEXT, Refusal, Tone};
use nabweb_settings::calendar;
use nabweb_settings::text::and_list;

use crate::scheduled::Scheduled;
use crate::warren::share::{Kind, Shared};
use crate::warren::{Household, Relative};
use crate::weather_query::{Lang, date_written};

/// The channel a command comes by: what it offers, and how it answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Channel {
    /// The bot: buttons, one level (every account paired may do all,
    /// the remote help too).
    Telegram,
    /// The private messages of the people of the warren row: answers by
    /// number or by « OUI », two levels (the box « Peut redémarrer et
    /// éteindre le lapin » of each person).
    Nostr,
}

impl Channel {
    /// The start of `asked_by` (table nabmessagesd_scheduled) for the
    /// people of this channel; the key of the person follows (the chat id,
    /// the public key in hexadecimal).
    pub fn asked_by_prefix(self) -> &'static str {
        match self {
            Channel::Telegram => nabvoices::ASKED_BY_TELEGRAM,
            Channel::Nostr => nabvoices::ASKED_BY_NOSTR,
        }
    }

    /// The key of the person in `asked_by`, if it is of this channel.
    pub fn person(self, asked_by: &str) -> Option<&str> {
        asked_by.strip_prefix(self.asked_by_prefix())
    }

    /// The Telegram chat in `asked_by`, if it is of Telegram.
    pub fn telegram_chat(asked_by: &str) -> Option<i64> {
        Channel::Telegram.person(asked_by)?.parse().ok()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Start,
    Help,
    Health,
    Message,
    Schedule,
    ListScheduled,
    Ears,
    Sleep,
    WakeUp,
    Taichi,
    Mood,
    /// The ears find their position again, as the gesture « Recaler les
    /// oreilles » (1.20).
    EarsHome,
    Weather,
    /// The rain within the hour, and its alert written (1.24).
    Rain,
    /// An exquisite corpse, written (1.25).
    Corpse,
    Dance,
    /// « Je pense à toi » to a rabbit of the family (1.15).
    Think,
    /// A choreography of this rabbit, danced by a rabbit of the family (1.15).
    GiveDance,
    /// A radio, a podcast, an audio book or a choreography of this rabbit,
    /// offered to a rabbit of the family for one of its tags (1.16).
    Share,
    /// The family of this rabbit: the couple, the kits, the parents (1.17).
    Family,
    Podcast,
    Radio,
    Song,
    Reboot,
    Shutdown,
    /// The remote help (1.15): the upgrade, a service restarted; its last
    /// errors (1.19).
    Upgrade,
    Restart,
    Journal,
}

/// A command as people see it: its French name, its description in the
/// Telegram menu, its lines of the help (empty: on the line of the command
/// before it).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry {
    pub command: Command,
    pub name: &'static str,
    pub menu: &'static str,
    pub help: &'static str,
}

const fn entry(
    command: Command,
    name: &'static str,
    menu: &'static str,
    help: &'static str,
) -> Entry {
    Entry {
        command,
        name,
        menu,
        help,
    }
}

impl Command {
    /// Every command, in the order of the Telegram menu and of the help.
    pub const ALL: [Entry; 28] = [
        entry(
            Command::Ears,
            "oreilles",
            "Les oreilles",
            "/oreilles 4 12 : mes oreilles (0 à 16)",
        ),
        entry(
            Command::Health,
            "etat",
            "État de santé du lapin",
            "/etat : ma santé (mémoire, Wi-Fi, mises à jour…)",
        ),
        entry(
            Command::Message,
            "message",
            "Faire dire un message à un lapin",
            "/message texte : un message dit par un lapin, avec sa voix",
        ),
        entry(
            Command::Schedule,
            "programmer",
            "Faire dire un message plus tard",
            "/programmer demain 9h texte : je le dirai à l'heure dite\n\
             /programmes : ceux que tu as programmés (pour en annuler un)",
        ),
        entry(
            Command::ListScheduled,
            "programmes",
            "Mes messages programmés",
            "",
        ),
        entry(
            Command::Sleep,
            "dormir",
            "Faire dormir le lapin",
            "/dormir, /reveiller",
        ),
        entry(Command::WakeUp, "reveiller", "Réveiller le lapin", ""),
        entry(Command::Taichi, "taichi", "Tai chi", "/taichi, /humeur"),
        entry(Command::Mood, "humeur", "Une humeur au hasard", ""),
        entry(
            Command::EarsHome,
            "recaler",
            "Remettre les oreilles droites",
            "/recaler : si mes oreilles sont de travers, je les remets droites (un tour de \
             chaque oreille)",
        ),
        entry(
            Command::Weather,
            "meteo",
            "La météo d'aujourd'hui et de demain",
            "/meteo : je dis la météo d'aujourd'hui et de demain\n\
             /meteo Moscou dimanche : je l'écris, pour une ville et un jour",
        ),
        entry(
            Command::Rain,
            "pluie",
            "La pluie dans l'heure",
            "/pluie : la pluie dans l'heure qui vient ; je peux aussi te prévenir quand il va \
             pleuvoir",
        ),
        entry(
            Command::Corpse,
            "cadavre",
            "Une phrase drôle au hasard",
            "/cadavre : une phrase drôle tirée au hasard, un cadavre exquis",
        ),
        entry(
            Command::Dance,
            "danse",
            "Une de mes chorégraphies (page Chorégraphies)",
            "/danse : une de mes chorégraphies (/danse 2, ou son titre)",
        ),
        entry(
            Command::Family,
            "famille",
            "",
            "/famille : ma famille dans la Garenne (le couple, les lapereaux)",
        ),
        entry(
            Command::Think,
            "pense",
            "",
            "/pense : un « je pense à toi » à un lapin de la famille (/pense Mamie)",
        ),
        entry(
            Command::GiveDance,
            "fairedanser",
            "",
            "/fairedanser : une de mes chorégraphies, dansée par un lapin de la famille",
        ),
        entry(
            Command::Share,
            "partager",
            "",
            "/partager : une radio, un podcast, un livre audio ou une chorégraphie, envoyé à un \
             lapin de la famille pour qu'il le mette sur un tag (/partager fip)",
        ),
        entry(
            Command::Podcast,
            "podcast",
            "Le dernier épisode d'un de mes podcasts",
            "/podcast : le dernier épisode d'un de mes podcasts (/podcast 2)",
        ),
        entry(
            Command::Radio,
            "radio",
            "Une radio de ma liste",
            "/radio : une radio de ma liste (/radio puis son nom, /radio fip)",
        ),
        entry(
            Command::Song,
            "morceau",
            "Quel est ce morceau ?",
            "/morceau : j'écoute 10 secondes et je te dis quel morceau passe",
        ),
        entry(
            Command::Reboot,
            "redemarrer",
            "Redémarrer le lapin",
            "/redemarrer, /eteindre",
        ),
        entry(Command::Shutdown, "eteindre", "Éteindre le lapin", ""),
        entry(
            Command::Upgrade,
            "mettreajour",
            "Mettre à jour le lapin (aide à distance)",
            "/mettreajour, /relancer, /journal : l'aide à distance, si elle est permise sur le \
             lapin (sa mise à jour, relancer un de ses services, ses dernières erreurs)",
        ),
        entry(
            Command::Restart,
            "relancer",
            "Relancer un service du lapin (aide à distance)",
            "",
        ),
        entry(
            Command::Journal,
            "journal",
            "Les dernières erreurs du lapin (aide à distance)",
            "",
        ),
        entry(Command::Help, "aide", "Ce que je sais faire", ""),
        entry(Command::Start, "start", "", ""),
    ];

    pub fn from_name(name: &str) -> Option<Command> {
        // `/ears`: the English name of the warren row, kept since 1.4.
        if name == "ears" {
            return Some(Command::Ears);
        }
        Self::ALL
            .iter()
            .find(|entry| entry.name == name)
            .map(|entry| entry.command)
    }

    pub fn name(self) -> &'static str {
        Self::ALL
            .iter()
            .find(|entry| entry.command == self)
            .map_or("", |entry| entry.name)
    }

    /// Reserved, on Nostr, to the people who may reboot and shut down the
    /// rabbit (Telegram has one level: every account may).
    pub fn reserved(self) -> bool {
        matches!(
            self,
            Command::Health
                | Command::Reboot
                | Command::Shutdown
                | Command::Upgrade
                | Command::Restart
                | Command::Journal
        )
    }

    /// Is it of the remote help (`/mettreajour`, `/relancer`, `/journal`),
    /// refused while its switch is off?
    pub fn is_remote_help(self) -> bool {
        matches!(self, Command::Upgrade | Command::Restart | Command::Journal)
    }

    /// Does it need the rabbit awake? What it plays (or listens to) would
    /// wait in nabd's queue until it expires, unplayed: refused asleep
    /// ([`world::ASLEEP`]). `/meteo` with a city or a day is written;
    /// `/recaler`, nabd would refuse it.
    pub fn needs_awake(self, argument: &str) -> bool {
        match self {
            Command::Taichi
            | Command::Mood
            | Command::EarsHome
            | Command::Dance
            | Command::Podcast
            | Command::Radio
            | Command::Song => true,
            Command::Weather => argument.trim().is_empty(),
            _ => false,
        }
    }

    /// Does `channel` offer this command to a person (`admin`: who may
    /// reboot and shut down the rabbit)?
    pub fn offered(self, channel: Channel, admin: bool) -> bool {
        match channel {
            // The ears and the gifts belong to the warren: Nostr only. The
            // remote help is of both, as `/redemarrer`.
            Channel::Telegram => !matches!(
                self,
                Command::Ears
                    | Command::Family
                    | Command::Think
                    | Command::GiveDance
                    | Command::Share
            ),
            // The answer of a song comes later, written to Telegram only;
            // the rain written (`/pluie`) is a choice of a Telegram account.
            Channel::Nostr => {
                !matches!(self, Command::Start | Command::Song | Command::Rain)
                    && (admin || !self.reserved())
            }
        }
    }
}

/// What a « OUI » confirms: a reboot or a shut-down (`/redemarrer`,
/// `/eteindre`), an upgrade or the restart of a service (`/mettreajour`,
/// `/relancer`: the remote help). In memory only: a « OUI » replayed after
/// nabz restarted is « Demande expirée ».
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Power {
    Reboot,
    Shutdown,
    Upgrade,
    Restart(remote::Unit),
}

/// What a confirmed [`Power`] does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerDone {
    /// nabd's `shutdown` packet, of this mode.
    Nabd(&'static str),
    /// The remote help.
    Remote(remote::Request),
}

impl Power {
    /// The power of a command, if it is one by itself (`/relancer` needs
    /// its service: [`Power::Restart`]).
    pub fn of(command: Command) -> Option<Power> {
        match command {
            Command::Reboot => Some(Power::Reboot),
            Command::Shutdown => Some(Power::Shutdown),
            Command::Upgrade => Some(Power::Upgrade),
            _ => None,
        }
    }

    pub fn command(self) -> Command {
        match self {
            Power::Reboot => Command::Reboot,
            Power::Shutdown => Command::Shutdown,
            Power::Upgrade => Command::Upgrade,
            Power::Restart(_) => Command::Restart,
        }
    }

    /// The verb of the button (« Oui, éteindre »).
    pub fn verb(self) -> &'static str {
        match self {
            Power::Reboot => "redémarrer",
            Power::Shutdown => "éteindre",
            Power::Upgrade => "mettre à jour",
            Power::Restart(_) => "relancer",
        }
    }

    /// The question (« Vraiment éteindre le lapin ? », and what it adds).
    pub fn question(self) -> String {
        match self {
            Power::Reboot => "Vraiment redémarrer le lapin ?".to_owned(),
            Power::Shutdown => "Vraiment éteindre le lapin ?\nUne fois éteint, il faudra le \
                               débrancher et le rebrancher pour le rallumer."
                .to_owned(),
            Power::Upgrade => "Vraiment mettre à jour le lapin ?\nLa mise à jour prend de 5 à 30 \
                               minutes ; si elle échoue, le lapin revient tout seul à sa version \
                               d'avant."
                .to_owned(),
            Power::Restart(unit) => format!("Vraiment relancer {} ?", unit.label()),
        }
    }

    /// What it does once confirmed.
    pub fn done(self) -> PowerDone {
        match self {
            Power::Reboot => PowerDone::Nabd("reboot"),
            Power::Shutdown => PowerDone::Nabd("shutdown"),
            Power::Upgrade => PowerDone::Remote(remote::Request::Upgrade),
            Power::Restart(unit) => PowerDone::Remote(remote::Request::Restart(unit)),
        }
    }

    /// The answer once confirmed.
    pub fn answer(self) -> String {
        match self {
            Power::Reboot => "Le lapin redémarre, il revient dans 2 à 3 minutes.".to_owned(),
            Power::Shutdown => "Le lapin s'éteint. Bonne nuit ! 💤".to_owned(),
            Power::Upgrade => "La mise à jour commence. Le lapin ne répond plus pendant qu'il \
                               installe ; envoie /etat dans une demi-heure pour voir sa version."
                .to_owned(),
            Power::Restart(remote::Unit::Nabz) => "Je relance nabz dans quelques secondes : je \
                                                   ne réponds plus pendant une minute."
                .to_owned(),
            Power::Restart(unit) => {
                format!("Je relance {} dans quelques secondes.", unit.label())
            }
        }
    }

    /// The answer to « NON ».
    pub fn declined(self) -> &'static str {
        match self {
            Power::Reboot | Power::Shutdown => "D'accord, je reste allumé.",
            Power::Upgrade => "D'accord, pas de mise à jour.",
            Power::Restart(_) => "D'accord, je ne relance rien.",
        }
    }
}

/// What a text is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Parsed {
    /// `/command@bot argument` (the argument may start on the next line).
    Command(Command, String),
    /// `/something` that is no command.
    Unknown,
    /// Anything else.
    Text,
}

pub fn parse(text: &str) -> Parsed {
    let Some(rest) = text.trim().strip_prefix('/') else {
        return Parsed::Text;
    };
    let (head, argument) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
    let name = head.split('@').next().unwrap_or_default().to_lowercase();
    if name.is_empty() {
        return Parsed::Text;
    }
    match Command::from_name(&name) {
        Some(command) => Parsed::Command(command, argument.trim().to_owned()),
        None => Parsed::Unknown,
    }
}

/// Ears: two positions, 0 to 16 (`/oreilles 4 12`).
pub const MAX_EAR: u8 = 16;

/// The positions of `/oreilles 4 12`; None for anything else.
pub fn ears(argument: &str) -> Option<(u8, u8)> {
    let mut words = argument.split_whitespace();
    let left: u8 = words.next()?.parse().ok()?;
    let right: u8 = words.next()?.parse().ok()?;
    (words.next().is_none() && left <= MAX_EAR && right <= MAX_EAR).then_some((left, right))
}

/// The longest text said aloud (characters); beyond, cut.
pub const MAX_SPOKEN: usize = 280;

/// A person's text as it is said aloud: without control characters, cut
/// at [`MAX_SPOKEN`]; None if nothing is left to say.
pub fn spoken(text: &str) -> Option<String> {
    let said: String = text
        .trim()
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(MAX_SPOKEN)
        .collect();
    (!said.trim().is_empty()).then_some(said)
}

/// The help: the commands a person may use on `channel`, in the words of
/// the rabbit `name` ([`Command::ALL`], the same lines on every channel).
pub fn help(channel: Channel, name: &str, admin: bool) -> String {
    let mut help = match channel {
        Channel::Telegram => format!("Je suis {name}. Choisis ci-dessous, ou tape une commande :"),
        Channel::Nostr => format!("Je suis {name}. Écris-moi une commande :"),
    };
    for entry in Command::ALL
        .iter()
        .filter(|entry| !entry.help.is_empty() && entry.command.offered(channel, admin))
    {
        help.push('\n');
        help.push_str(entry.help);
    }
    if channel == Channel::Nostr {
        help.push_str(
            "\nTout autre texte : un clin d'œil, puis je le lis à voix haute si la case \
             « Les lire à voix haute » de la ligne Garenne est cochée.",
        );
    }
    help
}

/// Who should say a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Recipient {
    All,
    Rabbit(i64),
    Cancel,
}

/// What a person may choose in an answer (a button on Telegram, a number
/// on Nostr), or ask with a command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Command(Command),
    Recipient(Recipient),
    /// `None`: the answer is "no".
    Confirm(Option<Power>),
    /// How the message is said; `None`: cancelled.
    Tone(Option<Tone>),
    /// A saved choreography to play (its name).
    Dance(String),
    /// The episode of a podcast to play (its feed id).
    Podcast(i32),
    /// A radio to play (its id in the list).
    Radio(i32),
    /// A scheduled message to cancel (its id).
    Unschedule(i32),
    /// « Je pense à toi » to this member of the family (its key, in
    /// hexadecimal; None: every other member). Nostr only, as the four
    /// that follow.
    Think(Option<String>),
    /// The saved choreography to send (its name): the member comes next.
    DanceFor(String),
    /// The saved choreography `.0` to send to the member `.1` (None: every
    /// other member).
    GiveDance(String, Option<String>),
    /// The kind of what to share (`/partager`): its items come next.
    ShareKind(Kind),
    /// The item to share: the member comes next.
    Share(Shared),
    /// The item `.0` to share with the member `.1` (None: every other
    /// member).
    ShareTo(Shared, Option<String>),
    /// The service to restart (the remote help).
    Restart(remote::Unit),
    /// The rain within the hour written to this account when near (true),
    /// or no longer (`/pluie`, Telegram only).
    RainAlerts(bool),
}

impl Action {
    /// The command it belongs to, when the channel or the role decides
    /// (an old list, a forged button: checked again). None: checked by the
    /// question it answers (a recipient, a tone, a « OUI »), or open to
    /// all with its command.
    pub fn command(&self) -> Option<Command> {
        match self {
            Action::Command(command) => Some(*command),
            Action::Think(_) => Some(Command::Think),
            Action::DanceFor(_) | Action::GiveDance(..) => Some(Command::GiveDance),
            Action::ShareKind(_) | Action::Share(_) | Action::ShareTo(..) => Some(Command::Share),
            Action::Restart(_) => Some(Command::Restart),
            Action::RainAlerts(_) => Some(Command::Rain),
            Action::Recipient(_)
            | Action::Confirm(_)
            | Action::Tone(_)
            | Action::Dance(_)
            | Action::Podcast(_)
            | Action::Radio(_)
            | Action::Unschedule(_) => None,
        }
    }
}

/// A choice of an answer: its label, and what it does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub label: String,
    pub action: Action,
}

/// What an answer offers beyond its text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Choices {
    None,
    /// The menu of the commands (Telegram: its buttons; Nostr: nothing,
    /// the help lists them).
    Menu,
    /// Rows of choices (Telegram: a row of buttons each; Nostr: numbered).
    List(Vec<Vec<Choice>>),
    /// A yes or no for this reboot or shut-down (Telegram: two buttons;
    /// Nostr: « Réponds OUI »).
    Confirm(Power),
    /// The scheduled messages numbered in the text (their ids), to cancel
    /// one (Telegram: a button « Annuler n » each; Nostr: its number).
    Unschedule(Vec<i32>),
}

impl Choices {
    /// What the numbers stand for, in order (Nostr).
    pub fn actions(&self) -> Vec<Action> {
        match self {
            Choices::None | Choices::Menu | Choices::Confirm(_) => Vec::new(),
            Choices::List(rows) => rows
                .iter()
                .flatten()
                .map(|choice| choice.action.clone())
                .collect(),
            Choices::Unschedule(ids) => ids.iter().copied().map(Action::Unschedule).collect(),
        }
    }
}

/// The answer to a person.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reply {
    pub text: String,
    pub choices: Choices,
}

impl Reply {
    pub fn text(text: impl Into<String>) -> Reply {
        Reply {
            text: text.into(),
            choices: Choices::None,
        }
    }

    pub fn with(text: impl Into<String>, choices: Choices) -> Reply {
        Reply {
            text: text.into(),
            choices,
        }
    }

    /// The text of the answer on Nostr: the choices numbered after it.
    pub fn nostr_text(&self) -> String {
        match &self.choices {
            Choices::None | Choices::Menu => self.text.clone(),
            Choices::Confirm(_) => format!(
                "{}\nRéponds OUI dans les {} minutes pour confirmer.",
                self.text,
                CONFIRM_VALIDITY.as_mins()
            ),
            Choices::List(rows) => {
                let mut text = self.text.clone();
                for (number, choice) in rows.iter().flatten().enumerate() {
                    text.push_str(&format!("\n{}. {}", number + 1, choice.label));
                }
                text.push_str("\nRéponds par le numéro de ton choix.");
                text
            }
            Choices::Unschedule(_) => {
                format!("{}\nRéponds par son numéro pour l'annuler.", self.text)
            }
        }
    }
}

/// One choice a row: for each item, its label (the first 40 characters)
/// and its action.
fn rows<T>(items: &[T], choice: impl Fn(&T) -> (&str, Action)) -> Vec<Vec<Choice>> {
    items
        .iter()
        .map(|item| {
            let (label, action) = choice(item);
            vec![Choice {
                label: label.chars().take(40).collect(),
                action,
            }]
        })
        .collect()
}

/// The saved choreographies: (name, title), one per row; `action` makes
/// the action of each from its name (`Action::Dance`: played here).
pub fn dance_choices(
    saved: &[(String, String)],
    action: impl Fn(String) -> Action,
) -> Vec<Vec<Choice>> {
    rows(saved, |(name, title)| {
        (title.as_str(), action(name.clone()))
    })
}

/// No choreography saved (`/danse`, `/fairedanser`).
pub const NO_CHOREOGRAPHY: &str = "Aucune chorégraphie enregistrée : compose-en dans la page \
     Chorégraphies de l'interface du lapin.";

/// A gift to a rabbit of the family (`/pense`, `/fairedanser`,
/// `/partager`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Gift {
    /// « Je pense à toi ».
    Thinking,
    /// The saved choreography of this name.
    Dance(String),
    /// An item of the lists of this rabbit, for a tag of the other.
    Share(Shared),
}

/// The kinds of what may be shared, one per row (`/partager`).
pub fn kind_choices(kinds: &[Kind]) -> Vec<Vec<Choice>> {
    rows(kinds, |kind| {
        let label = match kind {
            Kind::Radio => "Une radio",
            Kind::Podcast => "Un podcast",
            Kind::Book => "Un livre audio",
            Kind::Choreography => "Une chorégraphie",
        };
        (label, Action::ShareKind(*kind))
    })
}

/// The rabbit has no family yet (`/pense`, `/fairedanser`, `/partager`).
pub const NO_FAMILY: &str = "Ce lapin n'a pas encore de famille : marie-le à un autre lapin \
     dans la ligne Garenne de son interface.";

/// The switch « Permettre l'aide à distance » of the rabbit is off.
pub const REMOTE_HELP_OFF: &str = "L'aide à distance n'est pas activée sur ce lapin. Demande \
     à quelqu'un sur place d'ouvrir l'interface du lapin, d'allumer la ligne Garenne (pas besoin \
     de famille), puis, dans ses réglages, « Permettre l'aide à distance ». Ensuite, renvoie la \
     commande.";

/// The podcasts with an episode: (feed id, name), one per row.
pub fn podcast_choices(feeds: &[(i32, String)]) -> Vec<Vec<Choice>> {
    rows(feeds, |(id, name)| (name.as_str(), Action::Podcast(*id)))
}

/// The radios of the list, one per row.
pub fn radio_choices(radios: &[crate::actions::Radio]) -> Vec<Vec<Choice>> {
    rows(radios, |radio| {
        (radio.name.as_str(), Action::Radio(radio.id))
    })
}

/// A name, or [`UNNAMED`].
pub fn shown(name: &str) -> &str {
    if name.is_empty() { UNNAMED } else { name }
}

/// The role of a member in a list (« conjoint »…), none in a simple family.
fn role_word(role: FamilyRole) -> Option<&'static str> {
    match role {
        FamilyRole::Spouse => Some("conjoint"),
        FamilyRole::Parent => Some("parent"),
        FamilyRole::Kit => Some("lapereau"),
        FamilyRole::Member | FamilyRole::Me => None,
    }
}

/// The other rabbits of the family, one per row, named with their role
/// (« Caramel (conjoint) »), then the whole family; `action` makes the
/// action of each from its key (None: the whole family).
pub fn member_choices(
    family: &[Relative],
    action: impl Fn(Option<String>) -> Action,
) -> Vec<Vec<Choice>> {
    let mut rows: Vec<Vec<Choice>> = family
        .iter()
        .map(|member| {
            let name: String = shown(&member.name).chars().take(40).collect();
            let label = match role_word(member.role) {
                Some(role) => format!("{name} ({role})"),
                None => name,
            };
            vec![Choice {
                label,
                action: action(Some(member.key.to_hex())),
            }]
        })
        .collect();
    rows.push(vec![Choice {
        label: "Toute la famille".to_owned(),
        action: action(None),
    }]);
    rows
}

/// The answer to `/famille` on `today`: the couple and its next
/// anniversary, the kits, the parents of a kit, or the rabbits of a simple
/// family. Never a crush.
pub fn family_text(family: &Household, today: Date, zone: &TimeZone) -> String {
    if family.others.is_empty() {
        return "Ce lapin n'a pas encore de famille.".to_owned();
    }
    let me = shown(&family.name);
    let names = |role| -> Vec<&str> {
        family
            .others
            .iter()
            .filter(|member| member.role == role)
            .map(|member| shown(&member.name))
            .collect()
    };
    let (spouse, kits, parents) = (
        names(FamilyRole::Spouse),
        names(FamilyRole::Kit),
        names(FamilyRole::Parent),
    );
    let title = if family.family_name.is_empty() {
        "Famille".to_owned()
    } else {
        format!("Famille {}", family.family_name)
    };
    if !parents.is_empty() {
        let mut text = format!("{me}, lapereau de {}", and_list(&parents, "et"));
        if !family.family_name.is_empty() {
            text.push_str(&format!(" (famille {})", family.family_name));
        }
        text.push('.');
        return text;
    }
    let wedding = family
        .wed_at
        .and_then(|at| Timestamp::from_millisecond(i64::try_from(at).ok()?).ok())
        .map(|at| at.to_zoned(zone.clone()).date());
    let mut text = match (spouse.first(), wedding) {
        (Some(spouse), Some(wedding)) => {
            let mut couple = format!(
                "{title} : {me} et {spouse}, mariés depuis le {}",
                date_written(Lang::French, wedding, true)
            );
            if let Some((next, years)) = calendar::next_anniversary(wedding, today)
                && let Some(name) = nabpresence::warren::wedding(years, true)
            {
                couple.push_str(&format!(
                    " ({name} le {})",
                    date_written(Lang::French, next, false)
                ));
            }
            couple.push('.');
            couple
        }
        _ if !kits.is_empty() => format!("{title} : {me}."),
        // A simple family: every rabbit, this one first.
        _ => {
            let mut all = vec![me];
            all.extend(family.others.iter().map(|member| shown(&member.name)));
            return format!("{title} : {}.", all.join(", "));
        }
    };
    if !kits.is_empty() {
        text.push_str(&format!(" Lapereaux : {}.", kits.join(", ")));
    }
    let others = names(FamilyRole::Member);
    if !others.is_empty() {
        text.push_str(&format!(" Aussi de la famille : {}.", others.join(", ")));
    }
    text
}

/// A rabbit of the family without a name.
pub const UNNAMED: &str = "un lapin sans nom";
/// A member chosen who left the family meanwhile.
pub const NOT_IN_THE_FAMILY: &str = "Ce lapin n'est plus dans la famille.";

/// A gift to `name` less than a minute after the last one: her rabbit
/// would drop it (`crate::warren::GIFT_EVERY`).
pub fn waiting_for(name: &str) -> String {
    format!(
        "Tu viens d'envoyer quelque chose à {name} : attends une minute, sinon son lapin ne le \
         prendra pas."
    )
}

/// The services the remote help may restart, one per row.
pub fn unit_choices() -> Vec<Vec<Choice>> {
    rows(&remote::Unit::ALL, |unit| {
        (unit.label(), Action::Restart(*unit))
    })
}

/// Who says the message: (id, name) of the rabbits, then all or cancel.
pub fn recipient_choices(rabbits: &[(i64, String)]) -> Vec<Vec<Choice>> {
    let mut rows = rows(rabbits, |(id, name)| {
        (name.as_str(), Action::Recipient(Recipient::Rabbit(*id)))
    });
    rows.push(vec![
        Choice {
            label: "Tous les lapins".to_owned(),
            action: Action::Recipient(Recipient::All),
        },
        Choice {
            label: "Annuler".to_owned(),
            action: Action::Recipient(Recipient::Cancel),
        },
    ]);
    rows
}

/// The tones of the message, then cancel.
pub fn tone_choices() -> Vec<Vec<Choice>> {
    vec![
        Tone::ALL
            .iter()
            .map(|tone| Choice {
                label: tone_label(*tone).to_owned(),
                action: Action::Tone(Some(*tone)),
            })
            .collect(),
        vec![Choice {
            label: "Annuler".to_owned(),
            action: Action::Tone(None),
        }],
    ]
}

fn tone_label(tone: Tone) -> &'static str {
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

/// The rabbit is not enrolled on a message server: no voice.
pub const NOT_ENROLLED: &str = "Ce lapin n'est pas inscrit sur un serveur de messages (ligne Messages de la page Services du lapin).";

/// Why a message is not scheduled, in French ([`Refusal`], the same
/// reasons as the card Messages of nabweb-rs, in its own words there).
pub fn refused(refusal: Refusal) -> String {
    match refusal {
        Refusal::NoVoiceServer => NOT_ENROLLED.to_owned(),
        Refusal::BadText => format!("Écris un message de 1 à {MAX_TEXT} caractères."),
        Refusal::Past => "C'est déjà passé.".to_owned(),
        Refusal::TooFar => "Pas plus d'un an à l'avance.".to_owned(),
        Refusal::Full => format!(
            "{MAX_SCHEDULED} messages programmés attendent déjà d'être dits par ce lapin : \
             réessaie quand l'un d'eux sera passé."
        ),
        Refusal::FullForYou => format!(
            "Tu as déjà {MAX_SCHEDULED_EACH} messages programmés qui attendent d'être dits : \
             annules-en un avec /programmes, ou réessaie quand l'un d'eux sera passé."
        ),
    }
}

/// `/programmer` before the clock has the time of the network.
pub const CLOCK_NOT_SET: &str =
    "Le lapin n'a pas encore l'heure du réseau : réessaie dans une minute.";

/// `/programmer` without a day and an hour it reads.
pub const SCHEDULE_USAGE: &str = "Écris /programmer, le jour, l'heure, puis le message : \
     par exemple /programmer demain 9h Bonjour mamie !";

/// The characters of a text in the list of `/programmes`: twenty texts
/// whole would not fit in a Telegram message.
const LISTED_TEXT: usize = 60;

/// `text` cut to `max` characters, then « … » when it is cut.
pub fn shortened(text: &str, max: usize) -> String {
    let mut shortened: String = text.chars().take(max).collect();
    if text.chars().nth(max).is_some() {
        shortened.push('…');
    }
    shortened
}

/// The scheduled messages of a person, numbered (`/programmes`).
pub fn scheduled_list(messages: &[Scheduled], zone: &TimeZone) -> Reply {
    if messages.is_empty() {
        return Reply::text(
            "Tu n'as aucun message programmé. Pour en programmer un : \
             /programmer demain 9h Bonjour mamie !",
        );
    }
    let mut text = "Tes messages programmés :".to_owned();
    for (number, message) in messages.iter().enumerate() {
        let said = shortened(&message.text, LISTED_TEXT);
        text.push_str(&format!(
            "\n{}. {} : « {} »{}",
            number + 1,
            when::written(message.at, zone),
            said.replace(['\n', '\r'], " "),
            tone_mention(message.tone)
        ));
    }
    Reply::with(
        text,
        Choices::Unschedule(messages.iter().map(|message| message.id).collect()),
    )
}

/// The warning sent the day before a message whose voice is not ready
/// (`scheduled::warnings_due`).
pub fn warning(message: &Scheduled, zone: &TimeZone) -> String {
    format!(
        "Je dois dire « {} » {}, mais sa voix n'est pas encore prête (le serveur de \
         messages ne l'a pas encore faite). Si elle manque encore à l'heure, je ferai \
         seulement sonner un carillon.",
        message.text,
        when::written(message.at, zone)
    )
}

/// Each messaging service looks for the warnings to send this often.
pub const WARN_EVERY: Duration = Duration::from_secs(60);

/// A message waits this long for its recipient (then its tone), a list for
/// the number of a choice (Nostr)…
pub const PENDING_VALIDITY: SignedDuration = SignedDuration::from_mins(10);
/// … a reboot or a shut-down for its « oui ».
pub const CONFIRM_VALIDITY: SignedDuration = SignedDuration::from_mins(2);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_and_arguments() {
        assert_eq!(
            parse("/message Bonne nuit !"),
            Parsed::Command(Command::Message, "Bonne nuit !".to_owned())
        );
        assert_eq!(
            parse("/etat@NabzBot"),
            Parsed::Command(Command::Health, String::new())
        );
        assert_eq!(
            parse("  /DANSE  Fête du lapin "),
            Parsed::Command(Command::Dance, "Fête du lapin".to_owned())
        );
        assert_eq!(
            parse("/message\nBonjour mamie"),
            Parsed::Command(Command::Message, "Bonjour mamie".to_owned())
        );
        assert_eq!(
            parse("/ears 0 16"),
            Parsed::Command(Command::Ears, "0 16".to_owned())
        );
    }

    #[test]
    fn unknown_commands_and_texts() {
        assert_eq!(parse("/rm -rf"), Parsed::Unknown);
        assert_eq!(parse("/xyz"), Parsed::Unknown);
        assert_eq!(parse("coucou /etat"), Parsed::Text);
        assert_eq!(parse("/"), Parsed::Text);
        assert_eq!(parse("/ bonjour"), Parsed::Text);
        assert_eq!(parse(""), Parsed::Text);
    }

    #[test]
    fn positions_of_the_ears() {
        assert_eq!(ears("4 12"), Some((4, 12)));
        assert_eq!(ears(" 0   16 "), Some((0, 16)));
        assert_eq!(ears("4 17"), None);
        assert_eq!(ears("4"), None);
        assert_eq!(ears("4 5 6"), None);
        assert_eq!(ears("-1 3"), None);
        assert_eq!(ears(""), None);
    }

    #[test]
    fn texts_said_aloud() {
        assert_eq!(
            spoken("Coucou\nle lapin").as_deref(),
            Some("Coucou le lapin")
        );
        let long = "a".repeat(MAX_SPOKEN + 10);
        assert_eq!(spoken(&long), Some("a".repeat(MAX_SPOKEN)));
        assert_eq!(spoken(" \n\t "), None);
    }

    #[test]
    fn two_levels_on_nostr_one_on_telegram() {
        // On Telegram, the remote help is allowed as `/etat` and
        // `/redemarrer`: to every account paired.
        for command in [
            Command::Health,
            Command::Reboot,
            Command::Shutdown,
            Command::Upgrade,
            Command::Restart,
            Command::Journal,
        ] {
            assert!(command.offered(Channel::Telegram, false), "{command:?}");
            assert!(command.offered(Channel::Telegram, true), "{command:?}");
        }
        for command in [
            Command::Health,
            Command::Reboot,
            Command::Shutdown,
            Command::Upgrade,
            Command::Restart,
            Command::Journal,
        ] {
            assert!(!command.offered(Channel::Nostr, false), "{command:?}");
            assert!(command.offered(Channel::Nostr, true), "{command:?}");
        }
        // The warren: Nostr only.
        for command in [
            Command::Ears,
            Command::Family,
            Command::Think,
            Command::GiveDance,
            Command::Share,
        ] {
            assert!(!command.offered(Channel::Telegram, true), "{command:?}");
        }
        assert!(Command::Think.offered(Channel::Nostr, false));
        assert!(Command::GiveDance.offered(Channel::Nostr, false));
        assert!(Command::Share.offered(Channel::Nostr, false));
        assert_eq!(Command::from_name("partager"), Some(Command::Share));
        assert!(Command::Ears.offered(Channel::Nostr, false));
        assert!(!Command::Start.offered(Channel::Nostr, true));
        assert!(Command::Radio.offered(Channel::Telegram, true));
        assert!(Command::Radio.offered(Channel::Nostr, false));
        assert!(Command::Song.offered(Channel::Telegram, false));
        assert!(!Command::Song.offered(Channel::Nostr, true));
        // The rain written: a choice of a Telegram account (1.24).
        assert!(Command::Rain.offered(Channel::Telegram, false));
        assert!(!Command::Rain.offered(Channel::Nostr, true));
        assert_eq!(Action::RainAlerts(true).command(), Some(Command::Rain));
        // An exquisite corpse: nothing of an account, on both (1.25).
        assert!(Command::Corpse.offered(Channel::Telegram, false));
        assert!(Command::Corpse.offered(Channel::Nostr, false));
        assert!(!Command::Corpse.needs_awake(""));
    }

    #[test]
    fn help_follows_the_level() {
        let family = help(Channel::Nostr, "Nabz", false);
        let admin = help(Channel::Nostr, "Nabz", true);
        assert!(family.contains("/oreilles") && family.contains("/radio"));
        assert!(!family.contains("/eteindre") && !family.contains("/etat"));
        assert!(admin.contains("/eteindre") && admin.contains("/etat"));
        let telegram = help(Channel::Telegram, "Nabz", true);
        assert!(telegram.contains("/radio") && !telegram.contains("/oreilles"));
        assert!(telegram.contains("/morceau") && !admin.contains("/morceau"));
        assert!(telegram.contains("/pluie") && !admin.contains("/pluie"));
        assert!(telegram.contains("/cadavre") && family.contains("/cadavre"));
        assert!(family.contains("/pense") && family.contains("/fairedanser"));
        assert!(!family.contains("/mettreajour") && admin.contains("/mettreajour"));
        assert!(!telegram.contains("/pense") && telegram.contains("/relancer"));
        // The same lines on both channels, those of one channel aside.
        let common = |help: &str| -> Vec<String> {
            help.lines()
                .skip(1)
                .filter(|line| {
                    line.starts_with('/')
                        && ![
                            "/oreilles",
                            "/morceau",
                            "/famille",
                            "/pense",
                            "/fairedanser",
                            "/partager",
                            "/pluie",
                        ]
                        .iter()
                        .any(|start| line.starts_with(start))
                })
                .map(str::to_owned)
                .collect()
        };
        assert_eq!(common(&telegram), common(&admin));
        assert!(admin.contains("/danse 2") && admin.contains("/radio fip"));
    }

    #[test]
    fn every_command_named_once() {
        for entry in Command::ALL {
            assert_eq!(Command::from_name(entry.name), Some(entry.command));
            assert_eq!(entry.command.name(), entry.name);
        }
        for power in [Power::Reboot, Power::Shutdown, Power::Upgrade] {
            assert_eq!(Power::of(power.command()), Some(power));
        }
        assert_eq!(Power::of(Command::Taichi), None);
        // The key of a person, by its channel only.
        assert_eq!(Channel::Nostr.person("nostr:abc"), Some("abc"));
        assert_eq!(Channel::Nostr.person("telegram:42"), None);
        assert_eq!(Channel::telegram_chat("telegram:42"), Some(42));
        assert_eq!(Channel::telegram_chat("telegram:-7"), Some(-7));
        for other in ["nostr:42", "telegram:", "telegram:4x", "42"] {
            assert_eq!(Channel::telegram_chat(other), None, "{other}");
        }
    }

    /// The bot names the switch of the warren row as the card shows it.
    #[test]
    fn remote_help_off_names_the_switch() {
        let catalog =
            include_str!("../../nabweb-rs/locale/nabweb-rs/fr_FR/LC_MESSAGES/nabweb-rs.po");
        let switch = "Permettre l'aide à distance";
        assert!(catalog.contains(&format!(
            "msgid \"Allow the remote help\"\nmsgstr \"{switch}\""
        )));
        assert!(REMOTE_HELP_OFF.contains(&format!("« {switch} »")));
    }

    #[test]
    fn choices_numbered_on_nostr() {
        let reply = Reply::with(
            "Quel podcast ?",
            Choices::List(podcast_choices(&[
                (3, "Pompon".to_owned()),
                (4, "Lune".to_owned()),
            ])),
        );
        assert_eq!(
            reply.nostr_text(),
            "Quel podcast ?\n1. Pompon\n2. Lune\nRéponds par le numéro de ton choix."
        );
        let confirm = Reply::with("Vraiment ?", Choices::Confirm(Power::Reboot));
        assert!(
            confirm
                .nostr_text()
                .ends_with("Réponds OUI dans les 2 minutes pour confirmer.")
        );
    }
}
