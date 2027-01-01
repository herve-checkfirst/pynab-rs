//! The desk of the commands: the conversations of the people (a message
//! waiting for its recipient, a reboot for its « oui »…), and what each
//! command does, the same on every channel. A conversation is in memory
//! only, by the key of the person (a Telegram chat, a Nostr key).
//!
//! On Nostr, a person answers a list by its number, a confirmation by
//! « OUI » (or « NON »), and a text that is no command is said aloud; on
//! Telegram, the buttons do it all and a text that is no command shows the
//! help, as in 1.6 (a « oui » typed to a question: where its button is).

use std::collections::{HashMap, HashSet};
use std::fmt::Display;
use std::hash::Hash;

use jiff::{SignedDuration, Timestamp};
use nabvoices::{MAX_TEXT, Refusal, Tone};

use super::when::{self, Read};
use super::world::{ASLEEP, Said};
use super::{
    Action, CONFIRM_VALIDITY, Channel, Choice, Choices, Command, Gift, NO_CHOREOGRAPHY, NO_FAMILY,
    NOT_IN_THE_FAMILY, PENDING_VALIDITY, Parsed, Power, PowerDone, REMOTE_HELP_OFF, Recipient,
    Reply, World,
};
use crate::actions;
use crate::warren::Relative;
use crate::warren::share::{Kind, NotShared, Shared};

/// A packet for nabd is played within this many minutes, or never.
const EXPIRATION_MINUTES: i64 = 2;
/// On Nostr, a person has this many texts said an hour (texts said aloud,
/// forecasts said, voice messages, scheduled messages, together): the
/// voice server has its own limits, shared by every rabbit.
pub const VOICE_PER_HOUR: usize = 5;
const VOICE_WINDOW: SignedDuration = SignedDuration::from_hours(1);
/// Too many texts said for this person.
const TOO_MUCH_VOICE: &str = "Trop de messages vocaux pour l'instant, réessaie plus tard.";

/// Telegram: a « oui » (or « non ») typed to a question asked with its
/// buttons.
pub const PRESS_YES: &str = "Appuie sur le bouton « Oui » sous ma question (ou « Non »).";

/// `/journal` asked of root: its answer comes in another message.
pub const JOURNAL_ASKED: &str =
    "Je lis le journal du lapin… Je t'écris ses dernières erreurs dans un moment.";

/// `/pluie`, the alert asked for.
pub const RAIN_ALERTS_ON: &str = "D'accord : je t'écrirai quand il va pleuvoir (sauf quand je \
                                  dors). Pour arrêter : /pluie.";
/// `/pluie`, the alert no longer wanted.
pub const RAIN_ALERTS_OFF: &str = "D'accord : je ne t'écris plus quand il va pleuvoir.";

/// State of a conversation between two messages.
#[derive(Debug, Clone, PartialEq)]
enum Conversation {
    /// The next plain text is a message to say.
    Writing,
    ChoosingRecipient {
        text: String,
        valid_until: Timestamp,
    },
    /// What the message becomes is decided; the tone sends or schedules it.
    ChoosingTone {
        text: String,
        then: Then,
        valid_until: Timestamp,
    },
    Confirming {
        power: Power,
        valid_until: Timestamp,
    },
}

/// What a message becomes once its tone is chosen.
#[derive(Debug, Clone, PartialEq)]
enum Then {
    /// Sent to these rabbits of the message server (None: every one).
    Send(Option<Vec<i64>>),
    /// Said by this rabbit at this time (`/programmer`).
    Schedule(Timestamp),
}

impl Then {
    /// The command that asked it (to send it again).
    fn command(&self) -> Command {
        match self {
            Then::Send(_) => Command::Message,
            Then::Schedule(_) => Command::Schedule,
        }
    }
}

/// The choices of the last list shown to a person (Nostr: answered by
/// their number).
#[derive(Debug, Clone)]
struct Offer {
    actions: Vec<Action>,
    valid_until: Timestamp,
}

/// What a person sends.
#[derive(Debug, Clone, Copy)]
pub enum Input<'a> {
    Text(&'a str),
    /// A button pressed (Telegram).
    Action(&'a Action),
}

/// The commands of one channel, and the conversations of its people.
#[derive(Debug)]
pub struct Desk<K> {
    channel: Channel,
    conversations: HashMap<K, Conversation>,
    offers: HashMap<K, Offer>,
    /// Nostr: when each person had a text said, the last hour.
    voice: HashMap<K, Vec<Timestamp>>,
    /// Nostr: the people told what their texts do (once each).
    told: HashSet<K>,
}

/// Is `text` a « oui » (or a « non »)? Case, spaces and a final point or
/// exclamation mark do not count.
fn yes_or_no(text: &str) -> Option<bool> {
    let word = text
        .trim()
        .trim_end_matches(['!', '.'])
        .trim_end()
        .to_lowercase();
    match word.as_str() {
        "oui" => Some(true),
        "non" => Some(false),
        _ => None,
    }
}

impl<K: Eq + Hash + Clone + Display> Desk<K> {
    pub fn new(channel: Channel) -> Desk<K> {
        Desk {
            channel,
            conversations: HashMap::new(),
            offers: HashMap::new(),
            voice: HashMap::new(),
            told: HashSet::new(),
        }
    }

    /// Forgets the people not kept (no longer allowed).
    pub fn retain(&mut self, kept: impl Fn(&K) -> bool) {
        self.conversations.retain(|key, _| kept(key));
        self.offers.retain(|key, _| kept(key));
        self.voice.retain(|key, _| kept(key));
        self.told.retain(|key| kept(key));
    }

    /// May `person` have one more text said now (Nostr: [`VOICE_PER_HOUR`])?
    fn voice_left(&mut self, person: &K, now: Timestamp) -> bool {
        if self.channel != Channel::Nostr {
            return true;
        }
        let said = self.voice.entry(person.clone()).or_default();
        said.retain(|at| now.duration_since(*at) < VOICE_WINDOW);
        said.len() < VOICE_PER_HOUR
    }

    /// `person` had a text said at `now`.
    fn voice_spent(&mut self, person: &K, now: Timestamp) {
        if self.channel == Channel::Nostr {
            self.voice.entry(person.clone()).or_default().push(now);
        }
    }

    /// Has `text` said for `person`: Ok(true) waiting for its turn,
    /// Ok(false) the rabbit has no voice; Err: what to tell her (too much
    /// asked, too many waiting).
    async fn speak<W: World>(
        &mut self,
        world: &mut W,
        person: &K,
        text: String,
    ) -> Result<bool, &'static str> {
        let now = world.now();
        if !self.voice_left(person, now) {
            return Err(TOO_MUCH_VOICE);
        }
        match world.say(text).await {
            Said::Queued => {
                self.voice_spent(person, now);
                Ok(true)
            }
            Said::NoVoice => Ok(false),
            Said::Busy => Err(BUSY),
        }
    }

    /// What `person` sent; `admin`: may reboot and shut down the rabbit.
    /// The answer, if any (a text said aloud gets one the first time only).
    pub async fn handle<W: World>(
        &mut self,
        world: &mut W,
        person: &K,
        admin: bool,
        input: Input<'_>,
    ) -> Option<Reply> {
        let reply = match input {
            Input::Text(text) => self.text(world, person, admin, text).await,
            Input::Action(action) => self.act(world, person, admin, action).await,
        }?;
        // On Nostr, the numbers of a list stand for its choices for a while.
        let actions = reply.choices.actions();
        if self.channel == Channel::Nostr && !actions.is_empty() {
            self.offers.insert(
                person.clone(),
                Offer {
                    actions,
                    valid_until: world.now() + PENDING_VALIDITY,
                },
            );
        }
        Some(reply)
    }

    async fn text<W: World>(
        &mut self,
        world: &mut W,
        person: &K,
        admin: bool,
        text: &str,
    ) -> Option<Reply> {
        let parsed = super::parse(text);
        if self.channel == Channel::Nostr
            && parsed == Parsed::Text
            && let Some(action) = self.answer(world.now(), person, text)
        {
            return match action {
                // A list answers once: the next number is a text again.
                Ok(action) => {
                    self.offers.remove(person);
                    self.act(world, person, admin, &action).await
                }
                Err(reply) => Some(reply),
            };
        }
        let state = self.conversations.remove(person);
        match parsed {
            Parsed::Command(command, argument) if command.offered(self.channel, admin) => {
                self.offers.remove(person);
                Some(self.run(world, person, admin, command, &argument).await)
            }
            Parsed::Command(command, _) if self.channel == Channel::Nostr && command.reserved() => {
                Some(Reply::text(
                    "Cette commande est réservée aux personnes qui ont la case « Peut \
                     redémarrer et éteindre le lapin », dans la ligne Garenne de l'interface \
                     du lapin.",
                ))
            }
            Parsed::Command(..) | Parsed::Unknown if self.channel == Channel::Nostr => {
                Some(Reply::text(
                    "Je ne connais pas cette commande. Envoie /aide pour voir ce que je sais faire.",
                ))
            }
            // Telegram: as in 1.6, what is no command it offers is a text.
            _ => match state {
                Some(Conversation::Writing) => {
                    Some(self.choose_recipient(world, person, text).await)
                }
                // A « oui » typed to a question that waits for its button:
                // the question still waits.
                Some(confirming @ Conversation::Confirming { .. })
                    if self.channel == Channel::Telegram && yes_or_no(text).is_some() =>
                {
                    self.conversations.insert(person.clone(), confirming);
                    Some(Reply::text(PRESS_YES))
                }
                _ => match self.channel {
                    Channel::Telegram => Some(self.help(world, admin).await),
                    Channel::Nostr => self.say_aloud(world, person, text).await,
                },
            },
        }
    }

    /// A Nostr text that answers the question asked: the number of a
    /// choice, « OUI » or « NON » to a confirmation. None: not an answer
    /// (a text to say, or the message being written); Err: what to answer
    /// instead (expired, out of the list, neither yes nor no).
    fn answer(&mut self, now: Timestamp, person: &K, text: &str) -> Option<Result<Action, Reply>> {
        match self.conversations.get(person) {
            Some(Conversation::Writing) => return None,
            Some(Conversation::Confirming { power, valid_until }) => {
                // Too late, « oui » is still read: it gets « Demande expirée ».
                match (yes_or_no(text), now <= *valid_until) {
                    (Some(true), _) => return Some(Ok(Action::Confirm(Some(*power)))),
                    (Some(false), _) => return Some(Ok(Action::Confirm(None))),
                    (None, true) => return Some(Err(Reply::text("Réponds OUI ou NON."))),
                    (None, false) => {
                        self.conversations.remove(person);
                    }
                }
            }
            _ => {}
        }
        match yes_or_no(text) {
            // A « oui » to nothing (or to an old question): nothing is done.
            Some(true) => {
                return Some(Err(Reply::text("Demande expirée, recommence la commande.")));
            }
            Some(false) => return None,
            None => {}
        }
        let number: usize = text.trim().parse().ok()?;
        let offer = self.offers.get(person)?;
        if now > offer.valid_until {
            self.offers.remove(person);
            return Some(Err(Reply::text("Choix expiré, recommence la commande.")));
        }
        match number
            .checked_sub(1)
            .and_then(|index| offer.actions.get(index))
        {
            Some(action) => Some(Ok(action.clone())),
            None => Some(Err(Reply::text(format!(
                "Réponds par un numéro de 1 à {}.",
                offer.actions.len()
            )))),
        }
    }

    async fn act<W: World>(
        &mut self,
        world: &mut W,
        person: &K,
        admin: bool,
        action: &Action,
    ) -> Option<Reply> {
        // An old list, the role taken away since; a forged button: nothing.
        if action
            .command()
            .is_some_and(|command| !command.offered(self.channel, admin))
        {
            return None;
        }
        Some(match action {
            Action::Command(command) => {
                self.conversations.remove(person);
                self.run(world, person, admin, *command, "").await
            }
            Action::Recipient(recipient) => self.choose_tone(world, person, *recipient).await,
            Action::Tone(tone) => self.tone_chosen(world, person, *tone).await,
            Action::Confirm(answer) => self.confirm_power(world, person, admin, *answer).await,
            Action::Dance(name) => dance(world, name).await,
            Action::Podcast(feed) => podcast(world, *feed).await,
            Action::Radio(id) => radio(world, *id, &self.asked_by(person)).await,
            Action::Unschedule(id) => self.unschedule(world, person, *id).await,
            Action::Think(to) => gift(world, &Gift::Thinking, to.as_deref()).await,
            Action::DanceFor(name) => dance_to(world, name).await,
            Action::GiveDance(name, to) => {
                gift(world, &Gift::Dance(name.clone()), to.as_deref()).await
            }
            Action::ShareKind(kind) => match shareable(world).await {
                Ok(lists) => match lists.into_iter().find(|(listed, _)| listed == kind) {
                    Some((_, items)) => one_or_list(world, *kind, "", items).await,
                    None => Reply::text(NotShared::Missing.text()),
                },
                Err(reply) => reply,
            },
            Action::Share(shared) => share_to(world, shared).await,
            Action::ShareTo(shared, to) => {
                gift(world, &Gift::Share(shared.clone()), to.as_deref()).await
            }
            // A list of services shown before the switch went off.
            Action::Restart(_) if !world.remote_help_on().await => Reply::text(REMOTE_HELP_OFF),
            Action::Restart(unit) => self.ask_power(world, person, Power::Restart(*unit)),
            Action::RainAlerts(on) => {
                match world.set_rain_alerts(&self.asked_by(person), *on).await {
                    Ok(()) if *on => Reply::text(RAIN_ALERTS_ON),
                    Ok(()) => Reply::text(RAIN_ALERTS_OFF),
                    Err(why) => Reply::text(why),
                }
            }
        })
    }

    async fn run<W: World>(
        &mut self,
        world: &mut W,
        person: &K,
        admin: bool,
        command: Command,
        argument: &str,
    ) -> Reply {
        if command.needs_awake(argument) && world.asleep() {
            return Reply::text(ASLEEP);
        }
        match command {
            Command::Start | Command::Help => self.help(world, admin).await,
            Command::Health => Reply::text(world.health_text().await),
            Command::Message if argument.is_empty() => {
                self.conversations
                    .insert(person.clone(), Conversation::Writing);
                Reply::text("Écris ton message :")
            }
            Command::Message => self.choose_recipient(world, person, argument).await,
            Command::Schedule => self.schedule(world, person, argument).await,
            Command::ListScheduled => match world.scheduled(&self.asked_by(person)).await {
                Ok(messages) => super::scheduled_list(&messages, &world.zone()),
                Err(why) => Reply::text(why),
            },
            Command::Ears => match super::ears(argument) {
                Some((left, right)) => match world.move_ears(left, right) {
                    Ok(()) => Reply::text("Les oreilles bougent. 🐰"),
                    Err(why) => Reply::text(why),
                },
                None => Reply::text(
                    "Écris /oreilles puis deux nombres de 0 à 16, par exemple /oreilles 4 12.",
                ),
            },
            Command::Sleep => {
                world.sleep_now(true).await;
                Reply::text("Le lapin va dormir. 😴")
            }
            Command::WakeUp => {
                world.sleep_now(false).await;
                Reply::text("Le lapin se réveille. ☀️")
            }
            Command::Taichi => {
                let packet = actions::taichi(world.choreographies(), &expiration(world)).await;
                world.send_nabd(packet).await;
                Reply::text("Tai chi ! 🥋")
            }
            Command::Mood => {
                let packet = actions::mood(world.choreographies(), &expiration(world)).await;
                world.send_nabd(packet).await;
                Reply::text("Une humeur au hasard ! 🎲")
            }
            Command::EarsHome => match world.home_ears().await {
                Ok(()) => Reply::text(EARS_HOMING),
                Err(why) => Reply::text(why),
            },
            Command::Weather => self.weather(world, person, argument).await,
            Command::Rain => self.rain(world, person).await,
            Command::Corpse => Reply::text(world.corpse().await.unwrap_or_else(|why| why)),
            Command::Dance => {
                let saved = world.choreographies().saved().await;
                if saved.is_empty() {
                    return Reply::text(NO_CHOREOGRAPHY);
                }
                let choices = super::dance_choices(&saved, Action::Dance);
                match pick(&choices, argument) {
                    Some(Action::Dance(name)) => dance(world, &name).await,
                    _ => list(argument, "Quelle chorégraphie ?", choices),
                }
            }
            Command::Family => match world.family().await {
                Ok(family) => {
                    let zone = world.zone();
                    let today = world.now().to_zoned(zone.clone()).date();
                    Reply::text(super::family_text(&family, today, &zone))
                }
                Err(why) => Reply::text(why),
            },
            Command::Think => match family(world).await {
                Ok(family) => {
                    let choices = super::member_choices(&family, Action::Think);
                    match pick(&choices, argument) {
                        Some(Action::Think(to)) => {
                            gift(world, &Gift::Thinking, to.as_deref()).await
                        }
                        _ => list(argument, "À quel lapin ?", choices),
                    }
                }
                Err(reply) => reply,
            },
            Command::GiveDance => {
                if let Err(reply) = family(world).await {
                    return reply;
                }
                let saved = world.choreographies().saved().await;
                if saved.is_empty() {
                    return Reply::text(NO_CHOREOGRAPHY);
                }
                let choices = super::dance_choices(&saved, Action::DanceFor);
                match pick(&choices, argument) {
                    Some(Action::DanceFor(name)) => dance_to(world, &name).await,
                    _ => list(argument, "Quelle chorégraphie envoyer ?", choices),
                }
            }
            Command::Share => share(world, argument).await,
            Command::Podcast => match world.podcasts().await {
                Ok(feeds) if feeds.is_empty() => Reply::text(
                    "Aucun épisode de podcast : abonne le lapin à un podcast dans la ligne \
                     Podcasts de la page Services du lapin.",
                ),
                Ok(feeds) => {
                    let choices = super::podcast_choices(&feeds);
                    match pick(&choices, argument) {
                        Some(Action::Podcast(feed)) => podcast(world, feed).await,
                        _ => list(argument, "Quel podcast ?", choices),
                    }
                }
                Err(why) => Reply::text(why),
            },
            Command::Radio => match world.radios().await {
                Ok(radios) if radios.is_empty() => Reply::text(
                    "Aucune radio : ajoute-en une dans la ligne Radio de la page Services du \
                     lapin.",
                ),
                Ok(radios) => {
                    let choices = super::radio_choices(&radios);
                    match pick(&choices, argument) {
                        Some(Action::Radio(id)) => radio(world, id, &self.asked_by(person)).await,
                        _ => list(argument, "Quelle radio ?", choices),
                    }
                }
                Err(why) => Reply::text(why),
            },
            Command::Song => match world.listen_song(&self.asked_by(person)).await {
                Ok(()) => Reply::text(
                    "J'écoute pendant 10 secondes… 🎵 Je t'écris le morceau dans un moment.",
                ),
                Err(why) => Reply::text(why),
            },
            Command::Reboot => self.ask_power(world, person, Power::Reboot),
            Command::Shutdown => self.ask_power(world, person, Power::Shutdown),
            Command::Upgrade if !world.remote_help_on().await => Reply::text(REMOTE_HELP_OFF),
            Command::Upgrade => self.ask_power(world, person, Power::Upgrade),
            Command::Restart if !world.remote_help_on().await => Reply::text(REMOTE_HELP_OFF),
            // Read only: no « OUI » (the access checked again by the world);
            // the last errors are written later.
            Command::Journal => match world.remote_journal(&self.asked_by(person)).await {
                Ok(()) => Reply::text(JOURNAL_ASKED),
                Err(why) => Reply::text(why),
            },
            Command::Restart => {
                let choices = super::unit_choices();
                match pick(&choices, argument) {
                    Some(Action::Restart(unit)) => {
                        self.ask_power(world, person, Power::Restart(unit))
                    }
                    _ => list(argument, "Quel service relancer ?", choices),
                }
            }
        }
    }

    async fn help<W: World>(&self, world: &mut W, admin: bool) -> Reply {
        Reply::with(
            super::help(self.channel, &world.rabbit_name().await, admin),
            Choices::Menu,
        )
    }

    /// Asks the person to confirm a reboot, a shut-down, an upgrade or a
    /// restart.
    fn ask_power<W: World>(&mut self, world: &W, person: &K, power: Power) -> Reply {
        self.conversations.insert(
            person.clone(),
            Conversation::Confirming {
                power,
                valid_until: world.now() + CONFIRM_VALIDITY,
            },
        );
        Reply::with(power.question(), Choices::Confirm(power))
    }

    /// A "yes" counts only for the question just asked of this person, not
    /// an old one, and only for who may still reboot the rabbit.
    async fn confirm_power<W: World>(
        &mut self,
        world: &mut W,
        person: &K,
        admin: bool,
        answer: Option<Power>,
    ) -> Reply {
        let state = self.conversations.remove(person);
        let Some(power) = answer else {
            return Reply::text(match state {
                Some(Conversation::Confirming { power, .. }) => power.declined(),
                _ => Power::Reboot.declined(),
            });
        };
        let confirmed = matches!(
            state,
            Some(Conversation::Confirming { power: asked, valid_until })
                if asked == power && world.now() <= valid_until
        );
        if !confirmed || !power.command().offered(self.channel, admin) {
            return Reply::text("Demande expirée, recommence la commande.");
        }
        match power.done() {
            PowerDone::Nabd(mode) => {
                tracing::info!(mode, "power asked");
                world.send_nabd(actions::shutdown_packet(mode)).await;
                Reply::text(power.answer())
            }
            // The remote help, checked again (the box may have been
            // unticked since the question).
            PowerDone::Remote(request) => {
                match world.remote_help(request, &self.asked_by(person)).await {
                    Ok(()) => Reply::text(power.answer()),
                    Err(why) => Reply::text(why),
                }
            }
        }
    }

    /// A text of a person that is no command (Nostr): a wink, then the
    /// text said aloud if the row allows it. An answer to her first text
    /// (what texts do), or when it cannot be said now.
    async fn say_aloud<W: World>(
        &mut self,
        world: &mut W,
        person: &K,
        text: &str,
    ) -> Option<Reply> {
        world.wink().await;
        let said = match super::spoken(text).filter(|_| world.says_texts()) {
            Some(text) => match self.speak(world, person, text).await {
                Ok(said) => said,
                Err(why) => return Some(Reply::text(why)),
            },
            None => false,
        };
        self.told.insert(person.clone()).then(|| {
            Reply::text(if said {
                "Je le dis à voix haute. /aide pour mes commandes."
            } else {
                "Clin d'œil ! /aide pour mes commandes."
            })
        })
    }

    /// `/meteo` alone: the weather said by the rabbit, today then tomorrow.
    /// With a city or a day (`/meteo Moscou dimanche`): the forecast of
    /// that day, written (and said, if the rabbit has the voice of a
    /// message server).
    async fn weather<W: World>(&mut self, world: &mut W, person: &K, argument: &str) -> Reply {
        if argument.trim().is_empty() {
            return Reply::text(match world.say_weather().await {
                Ok(()) => "Le lapin dit la météo d'aujourd'hui, puis celle de demain.".to_owned(),
                Err(why) => why,
            });
        }
        let answer = world.weather_of(argument).await;
        let mut text = answer.text;
        if let Some(spoken) = answer.spoken
            && let Err(why) = self.speak(world, person, spoken).await
        {
            text.push('\n');
            text.push_str(why);
        }
        Reply::text(text)
    }

    /// `/pluie`: the rain within the hour at the town of the rabbit, and a
    /// button to be told when it is near, or no longer.
    async fn rain<W: World>(&self, world: &mut W, person: &K) -> Reply {
        let text = match world.rain_hour().await {
            Ok(text) => text,
            Err(why) => return Reply::text(why),
        };
        let alerted = world.rain_alerted(&self.asked_by(person)).await;
        let (label, on) = if alerted {
            ("Ne plus me prévenir", false)
        } else {
            ("Me prévenir quand il va pleuvoir", true)
        };
        let choice = Choice {
            label: label.to_owned(),
            action: Action::RainAlerts(on),
        };
        Reply::with(text, Choices::List(vec![vec![choice]]))
    }

    /// Keeps the message and asks which rabbit says it.
    async fn choose_recipient<W: World>(&mut self, world: &mut W, person: &K, text: &str) -> Reply {
        let text = text.trim();
        if text.is_empty() {
            self.conversations
                .insert(person.clone(), Conversation::Writing);
            return Reply::text("Écris ton message (du texte) :");
        }
        if text.chars().count() > MAX_TEXT {
            return Reply::text(super::refused(Refusal::BadText));
        }
        if !self.voice_left(person, world.now()) {
            return Reply::text(TOO_MUCH_VOICE);
        }
        match world.voice_rabbits().await {
            Ok(rabbits) => {
                self.conversations.insert(
                    person.clone(),
                    Conversation::ChoosingRecipient {
                        text: text.to_owned(),
                        valid_until: world.now() + PENDING_VALIDITY,
                    },
                );
                Reply::with(
                    format!("Qui doit dire « {text} » ?"),
                    Choices::List(super::recipient_choices(&rabbits)),
                )
            }
            Err(why) => Reply::text(why),
        }
    }

    /// Keeps the recipient and asks the tone of the message.
    async fn choose_tone<W: World>(
        &mut self,
        world: &mut W,
        person: &K,
        recipient: Recipient,
    ) -> Reply {
        let state = self.conversations.remove(person);
        let rabbit_ids = match recipient {
            Recipient::Cancel => return Reply::text("Message annulé."),
            Recipient::All => None,
            Recipient::Rabbit(id) => Some(vec![id]),
        };
        let now = world.now();
        let text = match state {
            Some(Conversation::ChoosingRecipient { text, valid_until }) if now <= valid_until => {
                text
            }
            _ => return message_expired(Command::Message),
        };
        // The tone waits as long as the recipient did.
        self.ask_tone(person, text, Then::Send(rabbit_ids), now)
    }

    /// Keeps the message and what it becomes, and asks its tone.
    fn ask_tone(&mut self, person: &K, text: String, then: Then, now: Timestamp) -> Reply {
        self.conversations.insert(
            person.clone(),
            Conversation::ChoosingTone {
                text,
                then,
                valid_until: now + PENDING_VALIDITY,
            },
        );
        Reply::with(
            "Sur quel ton ? Plus enjoué ou plus calme si le serveur de messages le permet ; sinon le message est dit normalement.",
            Choices::List(super::tone_choices()),
        )
    }

    /// Who scheduled a message, in the table (`telegram:<chat>`,
    /// `nostr:<public key>`).
    fn asked_by(&self, person: &K) -> String {
        format!("{}{person}", self.channel.asked_by_prefix())
    }

    /// `/programmer demain 9h texte`: reads the day and the hour, refuses
    /// at once what cannot be scheduled (before the time of the network,
    /// without a message server, beyond the texts of the hour on Nostr),
    /// then asks the tone.
    async fn schedule<W: World>(&mut self, world: &mut W, person: &K, argument: &str) -> Reply {
        if !world.clock_set() {
            return Reply::text(super::CLOCK_NOT_SET);
        }
        if !world.voice_enrolled().await {
            return Reply::text(super::refused(Refusal::NoVoiceServer));
        }
        let now = world.now();
        if !self.voice_left(person, now) {
            return Reply::text(TOO_MUCH_VOICE);
        }
        let (at, text) = match when::read(argument, now, &world.zone()) {
            Read::At(at, text) => (at, text),
            Read::Impossible => return Reply::text("Cette date n'existe pas."),
            Read::Usage => return Reply::text(super::SCHEDULE_USAGE),
        };
        match nabvoices::schedulable(text, at, now) {
            Ok(text) => self.ask_tone(person, text.to_owned(), Then::Schedule(at), now),
            Err(refusal) => Reply::text(super::refused(refusal)),
        }
    }

    /// The tone is chosen: the message is sent, or scheduled.
    async fn tone_chosen<W: World>(
        &mut self,
        world: &mut W,
        person: &K,
        tone: Option<Tone>,
    ) -> Reply {
        let state = self.conversations.remove(person);
        let Some(tone) = tone else {
            return Reply::text("Message annulé.");
        };
        let now = world.now();
        let (text, then) = match state {
            Some(Conversation::ChoosingTone {
                text,
                then,
                valid_until,
            }) if now <= valid_until => (text, then),
            Some(Conversation::ChoosingTone { then, .. }) => {
                return message_expired(then.command());
            }
            _ => return message_expired(Command::Message),
        };
        match then {
            Then::Send(rabbit_ids) => {
                self.send_voice_message(world, person, &text, rabbit_ids, tone)
                    .await
            }
            Then::Schedule(at) => {
                let asked_by = self.asked_by(person);
                Reply::text(match world.schedule(&text, tone, at, &asked_by).await {
                    Ok(()) => {
                        // Its voice is a request to the server, as a text said.
                        self.voice_spent(person, now);
                        format!(
                            "C'est noté{} : je le dirai {}.",
                            super::tone_mention(tone),
                            when::written(at, &world.zone())
                        )
                    }
                    Err(why) => why,
                })
            }
        }
    }

    /// Cancels a scheduled message of `person` (a button of `/programmes`
    /// on Telegram, its number on Nostr): never another person's.
    async fn unschedule<W: World>(&mut self, world: &mut W, person: &K, id: i32) -> Reply {
        Reply::text(match world.unschedule(id, &self.asked_by(person)).await {
            Ok(true) => "Message annulé : je ne le dirai pas.".to_owned(),
            Ok(false) => "Ce message n'est plus programmé (déjà dit ou annulé).".to_owned(),
            Err(why) => why,
        })
    }

    async fn send_voice_message<W: World>(
        &mut self,
        world: &mut W,
        person: &K,
        text: &str,
        rabbit_ids: Option<Vec<i64>>,
        tone: Tone,
    ) -> Reply {
        let now = world.now();
        if !self.voice_left(person, now) {
            return Reply::text(TOO_MUCH_VOICE);
        }
        Reply::text(
            match world.send_voice_message(text, rabbit_ids, tone).await {
                Ok(()) => {
                    self.voice_spent(person, now);
                    format!(
                        "C'est envoyé{} ! Le serveur prépare la voix ; le lapin le dira à sa prochaine relève des messages. 📨",
                        super::tone_mention(tone)
                    )
                }
                Err(why) => format!("Échec : {why}"),
            },
        )
    }
}

fn expiration<W: World>(world: &W) -> String {
    crate::services::expires_after(world.now(), EXPIRATION_MINUTES)
}

/// The message waited too long for its recipient or its tone: `command`
/// sends it again.
fn message_expired(command: Command) -> Reply {
    Reply::text(format!(
        "Message expiré, renvoie-le avec /{}.",
        command.name()
    ))
}

/// The choice an argument names: its number in the list (from 1), its
/// label (case aside), or the only label that holds it (`/radio fip` for
/// `fip-midfi`); None without argument, or for none of them.
fn pick(choices: &[Vec<Choice>], argument: &str) -> Option<Action> {
    let argument = argument.trim();
    if argument.is_empty() {
        return None;
    }
    let mut all = choices.iter().flatten();
    if let Ok(number) = argument.parse::<usize>() {
        return all
            .nth(number.checked_sub(1)?)
            .map(|choice| choice.action.clone());
    }
    let wanted = argument.to_lowercase();
    let labels: Vec<(String, &Choice)> = all
        .map(|choice| (choice.label.to_lowercase(), choice))
        .collect();
    let exact = labels.iter().find(|(label, _)| *label == wanted);
    // The first word of a label names it too: « nabz » is the label
    // « nabz (services…) », though « nabz-bt (le Bluetooth) » holds it.
    let named = only(
        labels
            .iter()
            .filter(|(label, _)| label.split_whitespace().next() == Some(wanted.as_str())),
    );
    let holding = only(labels.iter().filter(|(label, _)| label.contains(&wanted)));
    exact
        .or(named)
        .or(holding)
        .map(|(_, choice)| choice.action.clone())
}

/// The one item of `items`, if there is exactly one.
fn only<T>(mut items: impl Iterator<Item = T>) -> Option<T> {
    match (items.next(), items.next()) {
        (Some(one), None) => Some(one),
        _ => None,
    }
}

/// The list to choose from, saying first that the argument named none.
fn list(argument: &str, question: &str, choices: Vec<Vec<Choice>>) -> Reply {
    let text = if argument.trim().is_empty() {
        question.to_owned()
    } else {
        format!("Je ne trouve pas « {} ». {question}", argument.trim())
    };
    Reply::with(text, Choices::List(choices))
}

/// The other rabbits of the family; Err: the answer (none yet, or not
/// readable).
async fn family<W: World>(world: &mut W) -> Result<Vec<Relative>, Reply> {
    match world.family().await {
        Ok(family) if family.others.is_empty() => Err(Reply::text(NO_FAMILY)),
        Ok(family) => Ok(family.others),
        Err(why) => Err(Reply::text(why)),
    }
}

/// The choreography `name` is chosen: to which rabbit of the family?
async fn dance_to<W: World>(world: &mut W, name: &str) -> Reply {
    match family(world).await {
        Ok(family) => Reply::with(
            "Quel lapin la danse ?",
            Choices::List(super::member_choices(&family, |to| {
                Action::GiveDance(name.to_owned(), to)
            })),
        ),
        Err(reply) => reply,
    }
}

/// Nothing in the lists of the rabbit to share (`/partager`).
const NOTHING_TO_SHARE: &str = "Le lapin n'a encore ni radio, ni podcast, ni livre audio, ni \
     chorégraphie à partager : ajoute une radio dans la ligne Radio de la page Services, ou un \
     podcast, un livre audio, une chorégraphie dans leurs lignes.";

/// The question of the item to share, of its kind.
fn which(kind: Kind) -> &'static str {
    match kind {
        Kind::Radio => "Quelle radio ?",
        Kind::Podcast => "Quel podcast ?",
        Kind::Book => "Quel livre audio ?",
        Kind::Choreography => "Quelle chorégraphie ?",
    }
}

/// What a shared item became (`title`, its name in the lists of the
/// rabbit), said to the person: what, to whom, and where it shows.
fn shared_text(kind: Kind, title: &str, whom: &str) -> String {
    let (what, sent, it) = match kind {
        Kind::Radio => ("La radio", "envoyée", "la"),
        Kind::Podcast => ("Le podcast", "envoyé", "le"),
        Kind::Book => ("Le livre audio", "envoyé", "le"),
        Kind::Choreography => ("La chorégraphie", "envoyée", "la"),
    };
    format!(
        "🏷️ {what} « {title} » est {sent} à {whom}. Sur la page Tags NFC de son lapin, on pourra {it} \
         mettre sur un tag. Un lapin éteint, sans Internet ou pas encore à jour (1.16) ne {it} \
         recevra pas."
    )
}

/// `/partager`: what kind, which item, which rabbit; a step with one
/// choice only is skipped, and `/partager fip` looks in the four lists.
async fn share<W: World>(world: &mut W, argument: &str) -> Reply {
    if let Err(reply) = family(world).await {
        return reply;
    }
    let mut lists = match shareable(world).await {
        Ok(lists) => lists,
        Err(reply) => return reply,
    };
    let all: Vec<Vec<Choice>> = lists.iter().flat_map(|(_, items)| items.clone()).collect();
    if let Some(Action::Share(shared)) = pick(&all, argument) {
        return share_to(world, &shared).await;
    }
    match lists.len() {
        0 => Reply::text(NOTHING_TO_SHARE),
        1 => {
            let (kind, items) = lists.remove(0);
            one_or_list(world, kind, argument, items).await
        }
        _ => {
            let kinds: Vec<Kind> = lists.iter().map(|(kind, _)| *kind).collect();
            list(
                argument,
                "Que veux-tu partager ?",
                super::kind_choices(&kinds),
            )
        }
    }
}

/// The items of the lists, one per row (`Action::Share`), by kind; the
/// kinds with none left out. Err: the answer (a list unreadable).
async fn shareable<W: World>(world: &mut W) -> Result<Vec<(Kind, Vec<Vec<Choice>>)>, Reply> {
    let mut lists = Vec::new();
    for kind in Kind::ALL {
        let items: Vec<(String, Shared)> = match kind {
            Kind::Radio => world
                .radios()
                .await
                .map_err(Reply::text)?
                .into_iter()
                .map(|radio| (radio.name, Shared::Radio(radio.id)))
                .collect(),
            Kind::Podcast => world
                .podcasts()
                .await
                .map_err(Reply::text)?
                .into_iter()
                .map(|(id, name)| (name, Shared::Podcast(id)))
                .collect(),
            Kind::Book => world
                .books()
                .await
                .map_err(Reply::text)?
                .into_iter()
                .map(|(id, title)| (title, Shared::Book(id)))
                .collect(),
            Kind::Choreography => world
                .choreographies()
                .saved()
                .await
                .into_iter()
                .map(|(name, title)| (title, Shared::Choreography(name)))
                .collect(),
        };
        if !items.is_empty() {
            lists.push((
                kind,
                super::rows(&items, |(label, shared)| {
                    (label.as_str(), Action::Share(shared.clone()))
                }),
            ));
        }
    }
    Ok(lists)
}

/// The item the argument names, or the only one of the list (without
/// argument), goes on to its rabbit; else the list.
async fn one_or_list<W: World>(
    world: &mut W,
    kind: Kind,
    argument: &str,
    choices: Vec<Vec<Choice>>,
) -> Reply {
    let chosen = match choices.as_slice() {
        [row] if argument.trim().is_empty() => row.first().map(|choice| choice.action.clone()),
        _ => pick(&choices, argument),
    };
    match chosen {
        Some(Action::Share(shared)) => share_to(world, &shared).await,
        _ => list(argument, which(kind), choices),
    }
}

/// The name of `shared` in the lists of the rabbit (empty: gone meanwhile).
async fn shared_title<W: World>(world: &mut W, shared: &Shared) -> String {
    let wanted = Action::Share(shared.clone());
    shareable(world)
        .await
        .ok()
        .and_then(|lists| {
            lists
                .into_iter()
                .flat_map(|(_, rows)| rows.into_iter().flatten())
                .find(|choice| choice.action == wanted)
        })
        .map(|choice| choice.label)
        .unwrap_or_default()
}

/// `shared` is chosen: to which rabbit of the family (none to choose with
/// one only)?
async fn share_to<W: World>(world: &mut W, shared: &Shared) -> Reply {
    match family(world).await {
        Ok(family) => match family.as_slice() {
            [only] => {
                gift(
                    world,
                    &Gift::Share(shared.clone()),
                    Some(&only.key.to_hex()),
                )
                .await
            }
            _ => Reply::with(
                "À quel lapin ?",
                Choices::List(super::member_choices(&family, |to| {
                    Action::ShareTo(shared.clone(), to)
                })),
            ),
        },
        Err(reply) => reply,
    }
}

/// Sends `gift` to the member `to` (her key; None: every other member).
async fn gift<W: World>(world: &mut W, gift: &Gift, to: Option<&str>) -> Reply {
    let family = match family(world).await {
        Ok(family) => family,
        Err(reply) => return reply,
    };
    let whom = match to {
        None => "toute la famille".to_owned(),
        Some(key) => match family.iter().find(|member| member.key.to_hex() == key) {
            Some(member) => super::shown(&member.name).to_owned(),
            None => return Reply::text(NOT_IN_THE_FAMILY),
        },
    };
    let given = world.give(gift, to).await;
    Reply::text(match given {
        Ok(()) => match gift {
            Gift::Thinking => format!(
                "💗 C'est envoyé à {whom}. Un lapin qui dort, pas connecté ou pas encore en 1.15 \
                 ne le verra pas."
            ),
            Gift::Dance(_) => format!(
                "💃 C'est envoyé à {whom}. Un lapin qui dort, pas connecté ou pas encore en 1.15 \
                 ne la dansera pas."
            ),
            Gift::Share(shared) => {
                let title = shared_title(world, shared).await;
                shared_text(shared.kind(), &title, &whom)
            }
        },
        Err(why) => why,
    })
}

/// `/recaler`: the search of the ears started.
pub const EARS_HOMING: &str = "Je refais un tour de chaque oreille, puis je les remets droites. 🐰";

/// Too many texts wait to be said (the queue of the voice is full).
const BUSY: &str = "Le lapin en dit déjà d'autres : réessaie dans un moment.";

/// Plays a saved choreography; refused asleep (a button shown before the
/// rabbit fell asleep), as [`podcast`] and [`radio`].
async fn dance<W: World>(world: &mut W, name: &str) -> Reply {
    if world.asleep() {
        return Reply::text(ASLEEP);
    }
    let expiration = expiration(world);
    let Some(packet) = actions::dance(world.choreographies(), name, &expiration).await else {
        return Reply::text("Cette chorégraphie n'existe plus.");
    };
    world.send_nabd(packet).await;
    Reply::text("En piste ! 💃")
}

/// Plays the latest episode of a podcast; refused asleep (a button).
async fn podcast<W: World>(world: &mut W, feed: i32) -> Reply {
    if world.asleep() {
        return Reply::text(ASLEEP);
    }
    let expiration = expiration(world);
    match world.podcast(feed, &expiration).await {
        Ok(packet) => {
            world.send_nabd(packet).await;
            Reply::text("C'est parti ! 🎧")
        }
        Err(why) => Reply::text(why),
    }
}

/// `/radio`: the radio sent to the rabbit. Said at once: whether it plays,
/// waits for what the rabbit plays, or why not, is written a few seconds
/// later ([`World::play_radio`]), as the Radios page says it.
pub const RADIO_STARTING: &str = "Le lapin lance la radio… 📻";

/// Plays a radio of the list for `asked_by`; refused asleep (a button).
async fn radio<W: World>(world: &mut W, id: i32, asked_by: &str) -> Reply {
    if world.asleep() {
        return Reply::text(ASLEEP);
    }
    let radios = match world.radios().await {
        Ok(radios) => radios,
        Err(why) => return Reply::text(why),
    };
    let Some(radio) = radios.iter().find(|radio| radio.id == id) else {
        return Reply::text("Cette radio n'existe plus.");
    };
    let packet = actions::radio(&radio.stream, &expiration(world));
    world.play_radio(packet, asked_by).await;
    Reply::text(RADIO_STARTING)
}

#[cfg(test)]
pub(crate) mod tests;
