//! The desk on Nostr (the Telegram side is tested with its bot,
//! `telegram/bot.rs`): two levels, answers by number and by « OUI », texts
//! said aloud.

use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use nabvoices::MAX_SCHEDULED;
use serde_json::{Value, json};

use super::*;
use crate::actions::Radio;
use crate::choreographies::Library;
use crate::commands::remote::{Request, Unit};
use crate::commands::world::{JOURNAL_TOO_SOON, JournalTurn};
use crate::commands::{
    CLOCK_NOT_SET, NOT_ENROLLED, SCHEDULE_USAGE, refused, scheduled_list, warning,
};
use crate::scheduled::Scheduled;
use crate::warren::{Household, Relative};
use crate::weather_query::Answer;
use nabpresence::warren::FamilyRole;

/// The fake rabbit of every test of the commands (Nostr here, Telegram in
/// `telegram/bot.rs`, the people in `people/tests.rs`).
#[derive(Default)]
pub(crate) struct FakeRabbit {
    pub now: Timestamp,
    pub nabd: Vec<Value>,
    pub ears: Vec<(u8, u8)>,
    /// The warren is not running: the ears are refused.
    pub warren_off: bool,
    pub winks: usize,
    /// The searches of the ears (`/recaler`), and why nabd refuses them.
    pub ears_homed: usize,
    pub ears_refused: Option<String>,
    /// « Les lire à voix haute ».
    pub says_texts: bool,
    /// The texts given to the voice, and what becomes of them.
    pub said: Vec<String>,
    pub voice: Said,
    pub sent: Vec<(String, Option<Vec<i64>>, Tone)>,
    pub podcasts: Vec<(i32, String)>,
    pub radios: Vec<Radio>,
    /// Who each radio played was asked by (its answer written to them later).
    pub radios_for: Vec<String>,
    /// The audio books of the library: (number, title).
    pub books: Vec<(i32, String)>,
    pub choreographies: Library,
    pub overrides: Vec<bool>,
    /// A city in the Weather row (`/meteo` alone).
    pub weather_place: bool,
    /// `/meteo` alone, said.
    pub weather_said: usize,
    /// The questions of `/meteo <ville> <jour>`.
    pub weathers: Vec<String>,
    /// The scheduled messages, and who asked each (the table).
    pub scheduled: Vec<(String, Scheduled)>,
    /// The rabbit is on no message server: nothing is scheduled.
    pub no_voice_server: bool,
    /// No time of the network yet since the start.
    pub clock_unset: bool,
    /// Who asked for a song (`/morceau`).
    pub songs: Vec<String>,
    /// nabd says the rabbit is asleep.
    pub asleep: bool,

    /// The other rabbits of the family.
    pub family: Vec<Relative>,
    /// The rest of the family (`/famille`): its name, the wedding.
    pub household: Household,
    /// The gifts sent, and to whom.
    pub gifts: Vec<(Gift, Option<String>)>,
    /// A member had a gift less than a minute ago: the next ones wait.
    pub gift_waits: bool,
    /// The box « Aide à distance ».
    pub remote_help_on: bool,
    /// What the remote help did, and for whom.
    pub remote_helps: Vec<(Request, String)>,
    /// The turn of `/journal` (the real one), shared with the rabbit of
    /// another channel by a clone.
    pub journal: JournalTurn,
    /// `/pluie`: the rain within the hour, unless refused (why).
    pub rain: String,
    pub rain_refused: Option<String>,
    /// The accounts written to when the rain is near.
    pub rain_alerted: Vec<String>,
}

/// The time zone of the fake rabbit.
pub(crate) fn paris() -> TimeZone {
    TimeZone::get("Europe/Paris").unwrap_or(TimeZone::UTC)
}

/// A radio of the list.
pub(crate) fn fip() -> Radio {
    Radio {
        id: 2,
        name: "fip-midfi".to_owned(),
        stream: "http://radio.example/fip-midfi.mp3".to_owned(),
    }
}

impl World for FakeRabbit {
    fn now(&self) -> Timestamp {
        self.now
    }
    fn clock_set(&self) -> bool {
        !self.clock_unset
    }
    async fn voice_enrolled(&mut self) -> bool {
        !self.no_voice_server
    }
    fn zone(&self) -> TimeZone {
        paris()
    }
    fn choreographies(&self) -> &Library {
        &self.choreographies
    }
    async fn podcasts(&mut self) -> Result<Vec<(i32, String)>, String> {
        Ok(self.podcasts.clone())
    }
    async fn podcast(&mut self, feed_id: i32, expiration: &str) -> Result<Value, String> {
        if self.podcasts.iter().any(|(id, _)| *id == feed_id) {
            Ok(crate::podcasts::play_packet(
                feed_id,
                &format!("{feed_id}.mp3"),
                "pompon-12",
                expiration,
            ))
        } else {
            Err("Ce podcast n'a plus d'épisode.".to_owned())
        }
    }
    async fn radios(&mut self) -> Result<Vec<Radio>, String> {
        Ok(self.radios.clone())
    }
    async fn books(&mut self) -> Result<Vec<(i32, String)>, String> {
        Ok(self.books.clone())
    }
    fn asleep(&self) -> bool {
        self.asleep
    }
    async fn send_nabd(&mut self, packet: Value) {
        self.nabd.push(packet);
    }
    async fn play_radio(&mut self, packet: Value, asked_by: &str) {
        self.nabd.push(packet);
        self.radios_for.push(asked_by.to_owned());
    }
    async fn sleep_now(&mut self, asleep: bool) {
        self.overrides.push(asleep);
        self.nabd.push(crate::actions::sleep_packet(asleep));
    }
    async fn say_weather(&mut self) -> Result<(), String> {
        if !self.weather_place {
            return Err("no place".to_owned());
        }
        self.weather_said += 1;
        Ok(())
    }
    async fn weather_of(&mut self, question: &str) -> Answer {
        self.weathers.push(question.to_owned());
        Answer {
            text: format!("La météo de « {question} »."),
            spoken: Some(format!("La météo de {question}.")),
        }
    }
    async fn rain_hour(&mut self) -> Result<String, String> {
        match &self.rain_refused {
            Some(why) => Err(why.clone()),
            None => Ok(self.rain.clone()),
        }
    }
    async fn rain_alerted(&mut self, asked_by: &str) -> bool {
        self.rain_alerted.iter().any(|alerted| alerted == asked_by)
    }
    async fn corpse(&mut self) -> Result<String, String> {
        Ok("Le chat timide chatouille la lune.".to_owned())
    }
    async fn set_rain_alerts(&mut self, asked_by: &str, on: bool) -> Result<(), String> {
        self.rain_alerted.retain(|alerted| alerted != asked_by);
        if on {
            self.rain_alerted.push(asked_by.to_owned());
        }
        Ok(())
    }
    async fn rabbit_name(&mut self) -> String {
        "Nabz".to_owned()
    }
    async fn health_text(&mut self) -> String {
        "🐰 Nabz".to_owned()
    }
    async fn voice_rabbits(&mut self) -> Result<Vec<(i64, String)>, String> {
        Ok(vec![(2, "Nabz".to_owned())])
    }
    async fn send_voice_message(
        &mut self,
        text: &str,
        rabbit_ids: Option<Vec<i64>>,
        tone: Tone,
    ) -> Result<(), String> {
        self.sent.push((text.to_owned(), rabbit_ids, tone));
        Ok(())
    }
    fn move_ears(&mut self, left: u8, right: u8) -> Result<(), String> {
        if self.warren_off {
            return Err("La Garenne n'est pas encore prête.".to_owned());
        }
        self.ears.push((left, right));
        Ok(())
    }
    async fn wink(&mut self) {
        self.winks += 1;
    }
    async fn home_ears(&mut self) -> Result<(), String> {
        if let Some(why) = &self.ears_refused {
            return Err(why.clone());
        }
        self.ears_homed += 1;
        Ok(())
    }
    fn says_texts(&self) -> bool {
        self.says_texts
    }
    async fn say(&mut self, text: String) -> Said {
        if self.voice == Said::Queued {
            self.said.push(text);
        }
        self.voice
    }
    /// As `scheduled::add`: the same checks, in the same order.
    async fn schedule(
        &mut self,
        text: &str,
        tone: Tone,
        at: Timestamp,
        asked_by: &str,
    ) -> Result<(), String> {
        let text = nabvoices::schedulable(text, at, self.now).map_err(refused)?;
        if self.no_voice_server {
            return Err(refused(Refusal::NoVoiceServer));
        }
        let waiting = |mine: bool| {
            self.scheduled
                .iter()
                .filter(|(by, row)| !row.said && (!mine || by == asked_by))
                .count()
        };
        if waiting(false) >= MAX_SCHEDULED {
            return Err(refused(Refusal::Full));
        }
        if waiting(true) >= nabvoices::own_limit(asked_by) {
            return Err(refused(Refusal::FullForYou));
        }
        let id = self
            .scheduled
            .iter()
            .map(|(_, row)| row.id)
            .max()
            .unwrap_or(0)
            + 1;
        let row = Scheduled {
            id,
            text: text.to_owned(),
            tone,
            at,
            said: false,
            as_ready: false,
        };
        self.scheduled.push((asked_by.to_owned(), row));
        Ok(())
    }
    async fn scheduled(&mut self, asked_by: &str) -> Result<Vec<Scheduled>, String> {
        let mut rows: Vec<Scheduled> = self
            .scheduled
            .iter()
            .filter(|(by, row)| by == asked_by && !row.said)
            .map(|(_, row)| row.clone())
            .collect();
        rows.sort_by_key(|row| (row.at, row.id));
        Ok(rows)
    }
    async fn unschedule(&mut self, id: i32, asked_by: &str) -> Result<bool, String> {
        let before = self.scheduled.len();
        self.scheduled
            .retain(|(by, row)| !(row.id == id && by == asked_by && !row.said));
        Ok(self.scheduled.len() < before)
    }
    async fn listen_song(&mut self, asked_by: &str) -> Result<(), String> {
        self.songs.push(asked_by.to_owned());
        Ok(())
    }
    async fn family(&mut self) -> Result<Household, String> {
        Ok(Household {
            others: self.family.clone(),
            ..self.household.clone()
        })
    }
    async fn give(&mut self, gift: &Gift, to: Option<&str>) -> Result<(), String> {
        if self.warren_off {
            return Err("La Garenne n'est pas encore prête.".to_owned());
        }
        if self.gift_waits {
            return Err(crate::commands::waiting_for("Lapin de Tom"));
        }
        self.gifts.push((gift.clone(), to.map(str::to_owned)));
        Ok(())
    }
    async fn remote_help_on(&mut self) -> bool {
        self.remote_help_on
    }
    async fn remote_help(&mut self, request: Request, asked_by: &str) -> Result<(), String> {
        if !self.remote_help_on {
            return Err(crate::commands::REMOTE_HELP_OFF.to_owned());
        }
        self.remote_helps.push((request, asked_by.to_owned()));
        Ok(())
    }
    async fn remote_journal(&mut self, asked_by: &str) -> Result<(), String> {
        let turn = self.journal.clone();
        turn.take(self.remote_help(Request::Journal, asked_by), || async {})
            .await
    }
}

/// The answer to the first text of a person, said aloud.
const TOLD: &str = "Je le dis à voix haute. /aide pour mes commandes.";

pub(crate) fn start() -> Timestamp {
    Timestamp::from_second(1_800_000_000).unwrap_or_default()
}

/// The desk of Nostr and its rabbit; two people: Léa (1) and Tom (2).
struct Test {
    desk: Desk<u8>,
    rabbit: FakeRabbit,
}

const LEA: u8 = 1;
const TOM: u8 = 2;

impl Test {
    fn new() -> Test {
        Test {
            desk: Desk::new(Channel::Nostr),
            rabbit: FakeRabbit {
                now: start(),
                says_texts: true,
                weather_place: true,
                radios: vec![fip()],
                ..FakeRabbit::default()
            },
        }
    }

    /// The answer to `text` from `person`, as sent (its text on Nostr).
    async fn send(&mut self, person: u8, admin: bool, text: &str) -> Option<String> {
        self.desk
            .handle(&mut self.rabbit, &person, admin, Input::Text(text))
            .await
            .map(|reply| reply.nostr_text())
    }

    fn later(&mut self, minutes: i64) {
        self.rabbit.now = start() + SignedDuration::from_mins(minutes);
    }

    fn shut_down(&self) -> bool {
        self.rabbit
            .nabd
            .iter()
            .any(|packet| packet["type"] == "shutdown")
    }
}

#[tokio::test]
async fn shutdown_reserved_to_the_role() {
    let mut test = Test::new();
    let refused = test.send(LEA, false, "/eteindre").await;
    assert!(refused.is_some_and(|reply| reply.contains("réservée")));
    // No question asked: her « oui » does nothing.
    let yes = test.send(LEA, false, "OUI").await;
    assert_eq!(
        yes.as_deref(),
        Some("Demande expirée, recommence la commande.")
    );
    assert!(test.rabbit.nabd.is_empty());
    for reserved in ["/redemarrer", "/etat"] {
        let refused = test.send(LEA, false, reserved).await;
        assert!(
            refused.is_some_and(|reply| reply.contains("réservée")),
            "{reserved}"
        );
    }
    assert!(test.rabbit.said.is_empty());
}

#[tokio::test]
async fn shutdown_confirmed_by_yes() {
    let mut test = Test::new();
    let asked = test.send(LEA, true, "/eteindre").await;
    assert!(asked.is_some_and(|reply| {
        reply.starts_with("Vraiment éteindre le lapin ?") && reply.contains("Réponds OUI")
    }));
    assert!(!test.shut_down());
    let done = test.send(LEA, true, " oui ! ").await;
    assert_eq!(done.as_deref(), Some("Le lapin s'éteint. Bonne nuit ! 💤"));
    assert_eq!(
        test.rabbit.nabd,
        vec![json!({"type": "shutdown", "mode": "shutdown"})]
    );
    // Once only.
    test.send(LEA, true, "OUI").await;
    assert_eq!(test.rabbit.nabd.len(), 1);
}

#[tokio::test]
async fn yes_of_another_person_does_nothing() {
    let mut test = Test::new();
    test.send(LEA, true, "/redemarrer").await;
    let other = test.send(TOM, true, "OUI").await;
    assert_eq!(
        other.as_deref(),
        Some("Demande expirée, recommence la commande.")
    );
    assert!(!test.shut_down());
    // Léa's question still waits for her.
    test.send(LEA, true, "Oui").await;
    assert_eq!(
        test.rabbit.nabd,
        vec![json!({"type": "shutdown", "mode": "reboot"})]
    );
}

#[tokio::test]
async fn yes_after_two_minutes_does_nothing() {
    let mut test = Test::new();
    test.send(LEA, true, "/redemarrer").await;
    test.later(2);
    test.rabbit.now += SignedDuration::from_secs(1);
    let late = test.send(LEA, true, "OUI").await;
    assert_eq!(
        late.as_deref(),
        Some("Demande expirée, recommence la commande.")
    );
    assert!(!test.shut_down());
}

#[tokio::test]
async fn no_keeps_the_rabbit_on() {
    let mut test = Test::new();
    test.send(LEA, true, "/eteindre").await;
    let no = test.send(LEA, true, "non").await;
    assert_eq!(no.as_deref(), Some("D'accord, je reste allumé."));
    test.send(LEA, true, "oui").await;
    assert!(!test.shut_down());
}

/// The role taken away between the question and the « oui ».
#[tokio::test]
async fn yes_without_the_role_any_more() {
    let mut test = Test::new();
    test.send(LEA, true, "/eteindre").await;
    test.send(LEA, false, "OUI").await;
    assert!(!test.shut_down());
}

#[tokio::test]
async fn unknown_command_answered_text_said_aloud() {
    let mut test = Test::new();
    let unknown = test.send(LEA, false, "/xyz").await;
    assert_eq!(
        unknown.as_deref(),
        Some("Je ne connais pas cette commande. Envoie /aide pour voir ce que je sais faire.")
    );
    assert_eq!(test.send(LEA, false, "/start").await, unknown);
    // The answer of a song is written to Telegram only.
    assert_eq!(test.send(LEA, true, "/morceau").await, unknown);
    assert!(test.rabbit.songs.is_empty());
    assert_eq!(
        test.send(LEA, false, "Bonne nuit\nles lapins")
            .await
            .as_deref(),
        Some(TOLD)
    );
    // A « non » that answers nothing is a text too.
    assert_eq!(test.send(LEA, false, "non").await, None);
    assert_eq!(test.rabbit.said, ["Bonne nuit les lapins", "non"]);
    let help = test.send(LEA, false, "/aide").await.unwrap_or_default();
    assert!(help.contains("/oreilles") && !help.contains("/eteindre"));
}

#[tokio::test]
async fn ears() {
    let mut test = Test::new();
    let moved = test.send(LEA, false, "/oreilles 4 12").await;
    assert_eq!(moved.as_deref(), Some("Les oreilles bougent. 🐰"));
    test.send(LEA, false, "/ears 0 16").await;
    let wrong = test.send(LEA, false, "/oreilles 4 17").await;
    assert!(wrong.is_some_and(|reply| reply.contains("deux nombres")));
    assert_eq!(test.rabbit.ears, [(4, 12), (0, 16)]);
    // The warren not running (starting, or stopped): no « Les oreilles
    // bougent ».
    test.rabbit.warren_off = true;
    let refused = test.send(LEA, false, "/oreilles 1 2").await;
    assert_eq!(
        refused.as_deref(),
        Some("La Garenne n'est pas encore prête.")
    );
    assert_eq!(test.rabbit.ears.len(), 2);
}

/// `/recaler` asks nabd for the search of the ears, without the role of
/// rebooting; nabd's refusal (busy) is said as the world says it.
#[tokio::test]
async fn ears_home_for_the_family() {
    let mut test = Test::new();
    let homing = test.send(LEA, false, "/recaler").await;
    assert_eq!(homing.as_deref(), Some(EARS_HOMING));
    assert_eq!(test.rabbit.ears_homed, 1);
    test.rabbit.ears_refused = Some("Le lapin est occupé.".to_owned());
    let busy = test.send(LEA, false, "/recaler").await;
    assert_eq!(busy.as_deref(), Some("Le lapin est occupé."));
    assert_eq!(test.rabbit.ears_homed, 1);
}

#[tokio::test]
async fn lists_answered_by_number() {
    let mut test = Test::new();
    test.rabbit.podcasts = vec![(3, "Pompon".to_owned()), (4, "Lune".to_owned())];
    let list = test.send(LEA, false, "/podcast").await.unwrap_or_default();
    assert!(list.contains("1. Pompon\n2. Lune"), "{list}");
    let out = test.send(LEA, false, "3").await;
    assert_eq!(out.as_deref(), Some("Réponds par un numéro de 1 à 2."));
    assert_eq!(
        test.send(LEA, false, "2").await.as_deref(),
        Some("C'est parti ! 🎧")
    );
    assert_eq!(
        test.rabbit.nabd[0]["sequence"][0]["audio"][0],
        "nabpodcastd/episodes/4.mp3"
    );
    // Tom has no list: his « 1 » is a text.
    assert_eq!(test.send(TOM, false, "1").await.as_deref(), Some(TOLD));
    assert_eq!(test.rabbit.said, ["1"]);
    // Ten minutes later, the list is gone.
    test.send(LEA, false, "/podcast").await;
    test.later(11);
    let late = test.send(LEA, false, "1").await;
    assert_eq!(
        late.as_deref(),
        Some("Choix expiré, recommence la commande.")
    );
    assert_eq!(test.rabbit.nabd.len(), 1);
}

#[tokio::test]
async fn number_or_name_as_argument() {
    let mut test = Test::new();
    test.rabbit.podcasts = vec![(3, "Pompon".to_owned())];
    assert_eq!(
        test.send(LEA, false, "/podcast 1").await.as_deref(),
        Some("C'est parti ! 🎧")
    );
    assert_eq!(
        test.send(LEA, false, "/podcast pompon").await.as_deref(),
        Some("C'est parti ! 🎧")
    );
    let missing = test
        .send(LEA, false, "/podcast 7")
        .await
        .unwrap_or_default();
    assert!(
        missing.starts_with("Je ne trouve pas « 7 ». Quel podcast ?"),
        "{missing}"
    );
    assert_eq!(
        test.send(LEA, false, "/radio 1").await.as_deref(),
        Some(RADIO_STARTING)
    );
    // A part of the name, if it names one radio only.
    assert_eq!(
        test.send(LEA, false, "/radio FIP").await.as_deref(),
        Some(RADIO_STARTING)
    );
    // Whether it plays is written later, for the person who asked.
    let lea = test.desk.asked_by(&LEA);
    assert_eq!(test.rabbit.radios_for, [lea.clone(), lea]);
    test.rabbit.podcasts = vec![(3, "Pompon".to_owned()), (4, "Pompon du soir".to_owned())];
    let two = test
        .send(LEA, false, "/podcast pomp")
        .await
        .unwrap_or_default();
    assert!(two.starts_with("Je ne trouve pas « pomp »."), "{two}");
    assert_eq!(
        test.send(LEA, false, "/podcast pompon").await.as_deref(),
        Some("C'est parti ! 🎧")
    );
    assert_eq!(test.rabbit.nabd.len(), 5);
}

#[tokio::test]
async fn message_by_numbers() {
    let mut test = Test::new();
    assert_eq!(
        test.send(LEA, false, "/message").await.as_deref(),
        Some("Écris ton message :")
    );
    // The text being written is the message, even a number or a « oui ».
    let who = test.send(LEA, false, "oui").await.unwrap_or_default();
    assert!(who.starts_with("Qui doit dire « oui » ?"), "{who}");
    assert!(
        who.contains("1. Nabz\n2. Tous les lapins\n3. Annuler"),
        "{who}"
    );
    let tone = test.send(LEA, false, "1").await.unwrap_or_default();
    assert!(tone.starts_with("Sur quel ton ?"), "{tone}");
    let sent = test.send(LEA, false, "2").await.unwrap_or_default();
    assert!(sent.starts_with("C'est envoyé (ton enjoué) !"), "{sent}");
    assert_eq!(
        test.rabbit.sent,
        [("oui".to_owned(), Some(vec![2]), Tone::Enjoue)]
    );
    // The tones again: the list answered once, « 2 » is a text.
    assert_eq!(test.send(LEA, false, "2").await.as_deref(), Some(TOLD));
    assert_eq!(test.rabbit.sent.len(), 1);
    assert_eq!(test.rabbit.said, ["2"]);
}

#[tokio::test]
async fn telegram_answers_no_number_nor_yes() {
    let mut desk = Desk::new(Channel::Telegram);
    let mut rabbit = FakeRabbit {
        now: start(),
        ..FakeRabbit::default()
    };
    desk.handle(&mut rabbit, &42_i64, true, Input::Text("/eteindre"))
        .await;
    // A « oui » typed: where the button is, nothing done.
    let yes = desk
        .handle(&mut rabbit, &42, true, Input::Text("oui"))
        .await;
    assert_eq!(
        yes.map(|reply| reply.text).as_deref(),
        Some(super::PRESS_YES)
    );
    assert!(rabbit.nabd.is_empty() && rabbit.said.is_empty());
    // A number: the help, as in 1.6 (no list answered by number).
    let number = desk.handle(&mut rabbit, &42, true, Input::Text("1")).await;
    assert!(number.is_some_and(|reply| reply.choices == Choices::Menu));
    assert!(rabbit.nabd.is_empty() && rabbit.said.is_empty());
}

/// `/cadavre`: a sentence written, asleep too, nothing sent to nabd nor
/// said; on Nostr as well.
#[tokio::test]
async fn an_exquisite_corpse_written() {
    for channel in [Channel::Telegram, Channel::Nostr] {
        let mut desk = Desk::new(channel);
        let mut rabbit = FakeRabbit {
            now: start(),
            asleep: true,
            ..FakeRabbit::default()
        };
        let reply = desk
            .handle(&mut rabbit, &42_i64, false, Input::Text("/cadavre"))
            .await;
        assert_eq!(
            reply.map(|reply| reply.text).as_deref(),
            Some("Le chat timide chatouille la lune."),
            "{channel:?}"
        );
        assert!(rabbit.nabd.is_empty() && rabbit.said.is_empty());
    }
}

/// `/pluie` on Telegram: the rain within the hour and its button, which
/// follows the choice of the account; asleep too (written). Without it (no
/// town, out of France): why, no button. Not on Nostr.
#[tokio::test]
async fn rain_within_the_hour_and_its_alert() {
    let mut desk = Desk::new(Channel::Telegram);
    let mut rabbit = FakeRabbit {
        now: start(),
        asleep: true,
        rain: "Pluie dans l'heure à Brest\nPas de pluie prévue.".to_owned(),
        ..FakeRabbit::default()
    };
    let asked = |reply: Option<Reply>| {
        reply.map(|reply| match reply.choices {
            Choices::List(rows) => (reply.text, rows.concat()),
            _ => (reply.text, Vec::new()),
        })
    };
    let (text, choices) = asked(
        desk.handle(&mut rabbit, &42_i64, false, Input::Text("/pluie"))
            .await,
    )
    .unwrap_or_default();
    assert_eq!(text, "Pluie dans l'heure à Brest\nPas de pluie prévue.");
    assert_eq!(
        choices,
        [Choice {
            label: "Me prévenir quand il va pleuvoir".to_owned(),
            action: Action::RainAlerts(true),
        }]
    );
    let on = desk
        .handle(
            &mut rabbit,
            &42,
            false,
            Input::Action(&Action::RainAlerts(true)),
        )
        .await;
    assert_eq!(
        on.map(|reply| reply.text).as_deref(),
        Some(super::RAIN_ALERTS_ON)
    );
    assert_eq!(rabbit.rain_alerted, ["telegram:42"]);
    let (_, choices) = asked(
        desk.handle(&mut rabbit, &42, false, Input::Text("/pluie"))
            .await,
    )
    .unwrap_or_default();
    assert_eq!(
        choices.first().map(|choice| &choice.action),
        Some(&Action::RainAlerts(false))
    );
    // Another account: its own choice.
    let (_, choices) = asked(
        desk.handle(&mut rabbit, &7, false, Input::Text("/pluie"))
            .await,
    )
    .unwrap_or_default();
    assert_eq!(
        choices.first().map(|choice| &choice.action),
        Some(&Action::RainAlerts(true))
    );
    let off = desk
        .handle(
            &mut rabbit,
            &42,
            false,
            Input::Action(&Action::RainAlerts(false)),
        )
        .await;
    assert_eq!(
        off.map(|reply| reply.text).as_deref(),
        Some(super::RAIN_ALERTS_OFF)
    );
    assert!(rabbit.rain_alerted.is_empty());
    rabbit.rain_refused = Some("Pas ici.".to_owned());
    assert_eq!(
        asked(
            desk.handle(&mut rabbit, &42, false, Input::Text("/pluie"))
                .await
        ),
        Some(("Pas ici.".to_owned(), Vec::new()))
    );
    // Nostr: neither the command nor its button.
    let mut test = Test::new();
    assert_eq!(
        test.send(LEA, true, "/pluie").await.as_deref(),
        Some("Je ne connais pas cette commande. Envoie /aide pour voir ce que je sais faire.")
    );
    let pressed = test
        .desk
        .handle(
            &mut test.rabbit,
            &LEA,
            true,
            Input::Action(&Action::RainAlerts(true)),
        )
        .await;
    assert!(pressed.is_none() && test.rabbit.rain_alerted.is_empty());
}

/// `/meteo` alone is said by the rabbit; with a city or a day, the answer
/// is written.
#[tokio::test]
async fn weather_alone_or_of_elsewhere() {
    let mut test = Test::new();
    let said = test.send(LEA, false, "/meteo").await;
    assert_eq!(
        said.as_deref(),
        Some("Le lapin dit la météo d'aujourd'hui, puis celle de demain.")
    );
    assert_eq!(test.rabbit.weather_said, 1);
    assert!(test.rabbit.weathers.is_empty());
    let written = test.send(TOM, false, "/meteo Moscou dimanche").await;
    assert_eq!(written.as_deref(), Some("La météo de « Moscou dimanche »."));
    assert_eq!(test.rabbit.weathers, ["Moscou dimanche"]);
    assert_eq!(test.rabbit.weather_said, 1);
    // Spaces alone are no argument.
    test.send(LEA, false, "/meteo   ").await;
    assert_eq!(test.rabbit.weather_said, 2);
}

/// The forecast of elsewhere is said after the texts waiting; the queue
/// full, the answer says it is not (and so does a text to say).
#[tokio::test]
async fn weather_of_elsewhere_said_or_why_not() {
    let mut test = Test::new();
    test.send(LEA, false, "/meteo Moscou dimanche").await;
    assert_eq!(test.rabbit.said, ["La météo de Moscou dimanche."]);
    test.rabbit.voice = Said::Busy;
    let busy = test
        .send(LEA, false, "/meteo Lyon")
        .await
        .unwrap_or_default();
    assert_eq!(busy, format!("La météo de « Lyon ».\n{BUSY}"));
    assert_eq!(test.send(LEA, false, "Coucou").await.as_deref(), Some(BUSY));
    // Without a voice: written only.
    test.rabbit.voice = Said::NoVoice;
    assert_eq!(
        test.send(LEA, false, "/meteo Lyon").await.as_deref(),
        Some("La météo de « Lyon ».")
    );
    assert_eq!(test.rabbit.said.len(), 1);
}

/// A list answers once: after a choice, its numbers are texts again (a
/// « 2 » does not play the episode twice).
#[tokio::test]
async fn list_used_once() {
    let mut test = Test::new();
    test.rabbit.podcasts = vec![(3, "Pompon".to_owned()), (4, "Lune".to_owned())];
    test.send(LEA, false, "/podcast").await;
    test.send(LEA, false, "2").await;
    assert_eq!(test.send(LEA, false, "2").await.as_deref(), Some(TOLD));
    assert_eq!(test.rabbit.nabd.len(), 1);
    assert_eq!(test.rabbit.said, ["2"]);
}

/// While a reboot waits for its « oui », another text (« Oui 👍 ») is no
/// answer: asked again, nothing said aloud, and the question still waits.
#[tokio::test]
async fn other_text_while_confirming() {
    let mut test = Test::new();
    test.send(LEA, true, "/redemarrer").await;
    let other = test.send(LEA, true, "Oui 👍").await;
    assert_eq!(other.as_deref(), Some("Réponds OUI ou NON."));
    assert!(test.rabbit.said.is_empty() && test.rabbit.winks == 0);
    test.send(LEA, true, "oui").await;
    assert!(test.shut_down());
}

/// A number during a confirmation does not play the list shown before it.
#[tokio::test]
async fn number_while_confirming_does_not_run_old_list() {
    let mut test = Test::new();
    test.rabbit.podcasts = vec![(3, "Pompon".to_owned())];
    test.send(LEA, true, "/podcast").await;
    test.send(LEA, true, "/eteindre").await;
    let number = test.send(LEA, true, "1").await;
    assert_eq!(number.as_deref(), Some("Réponds OUI ou NON."));
    assert!(test.rabbit.nabd.is_empty());
    // The question gone (two minutes), a number is a text.
    test.later(3);
    assert_eq!(test.send(LEA, true, "1").await.as_deref(), Some(TOLD));
    assert!(test.rabbit.nabd.is_empty());
}

/// Five texts said an hour by person, texts, forecasts and messages
/// together; the others' are their own.
#[tokio::test]
async fn voice_per_person_per_hour() {
    let mut test = Test::new();
    test.send(LEA, false, "/message Coucou").await;
    test.send(LEA, false, "1").await;
    test.send(LEA, false, "1").await;
    assert_eq!(test.rabbit.sent.len(), 1);
    test.send(LEA, false, "/meteo Lyon").await;
    for text in ["un", "deux", "trois"] {
        test.send(LEA, false, text).await;
    }
    assert_eq!(test.rabbit.said.len(), 4);
    let refused = test.send(LEA, false, "quatre").await;
    assert_eq!(refused.as_deref(), Some(TOO_MUCH_VOICE));
    let weather = test
        .send(LEA, false, "/meteo Lyon")
        .await
        .unwrap_or_default();
    assert!(weather.ends_with(TOO_MUCH_VOICE), "{weather}");
    let message = test.send(LEA, false, "/message Re").await;
    assert_eq!(message.as_deref(), Some(TOO_MUCH_VOICE));
    assert_eq!(test.rabbit.said.len(), 4);
    assert_eq!(test.rabbit.sent.len(), 1);
    // Tom has his own.
    test.send(TOM, false, "Salut").await;
    assert_eq!(test.rabbit.said.len(), 5);
    // An hour later, Léa again.
    test.later(61);
    assert_eq!(test.send(LEA, false, "cinq").await, None);
    assert_eq!(test.rabbit.said.len(), 6);
}

/// The first text of a person tells what texts do, once; read aloud or
/// only winked at (the row does not read them).
#[tokio::test]
async fn first_text_told_once() {
    let mut test = Test::new();
    test.rabbit.says_texts = false;
    let first = test.send(LEA, false, "Coucou").await;
    assert_eq!(
        first.as_deref(),
        Some("Clin d'œil ! /aide pour mes commandes.")
    );
    assert_eq!(test.send(LEA, false, "Re").await, None);
    assert_eq!(test.rabbit.winks, 2);
    assert!(test.rabbit.said.is_empty());
    test.rabbit.says_texts = true;
    assert_eq!(test.send(TOM, false, "Salut").await.as_deref(), Some(TOLD));
    assert_eq!(test.send(TOM, false, "Re").await, None);
    assert_eq!(test.rabbit.said, ["Salut", "Re"]);
}

/// The instant of `local` (`2027-01-16T09:00`) in Paris.
pub(crate) fn paris_time(local: &str) -> Timestamp {
    local
        .parse::<jiff::civil::DateTime>()
        .ok()
        .and_then(|time| time.to_zoned(paris()).ok())
        .map(|zoned| zoned.timestamp())
        .unwrap_or_default()
}

/// The texts scheduled for `asked_by`, with their tone.
fn scheduled_by(rabbit: &FakeRabbit, asked_by: &str) -> Vec<(String, Tone, Timestamp)> {
    rabbit
        .scheduled
        .iter()
        .filter(|(by, _)| by == asked_by)
        .map(|(_, row)| (row.text.clone(), row.tone, row.at))
        .collect()
}

/// `/programmer`, its tone, `/programmes`, then cancelled by its number,
/// once (the list answers once).
#[tokio::test]
async fn schedule_list_and_cancel_by_number() {
    let mut test = Test::new();
    // Friday 15 January 2027, 09:00 in Paris.
    assert_eq!(test.rabbit.now, paris_time("2027-01-15T09:00"));
    let asked = test
        .send(LEA, false, "/programmer demain à 9h Coucou mamie")
        .await;
    assert!(
        asked.as_deref().is_some_and(
            |reply| reply.starts_with("Sur quel ton ?") && reply.contains("2. 😄 Enjoué")
        ),
        "{asked:?}"
    );
    assert!(test.rabbit.scheduled.is_empty(), "nothing before the tone");
    let done = test.send(LEA, false, "2").await;
    assert_eq!(
        done.as_deref(),
        Some("C'est noté (ton enjoué) : je le dirai samedi 16 janvier, 09:00.")
    );
    let tomorrow = paris_time("2027-01-16T09:00");
    assert_eq!(
        scheduled_by(&test.rabbit, "nostr:1"),
        vec![("Coucou mamie".to_owned(), Tone::Enjoue, tomorrow)]
    );
    test.send(LEA, false, "/programmer 21h30 Bonne nuit").await;
    test.send(LEA, false, "1").await;
    let list = test.send(LEA, false, "/programmes").await;
    assert_eq!(
        list.as_deref(),
        Some(
            "Tes messages programmés :\n\
             1. vendredi 15 janvier, 21:30 : « Bonne nuit »\n\
             2. samedi 16 janvier, 09:00 : « Coucou mamie » (ton enjoué)\n\
             Réponds par son numéro pour l'annuler."
        )
    );
    let cancelled = test.send(LEA, false, "2").await;
    assert_eq!(
        cancelled.as_deref(),
        Some("Message annulé : je ne le dirai pas.")
    );
    assert_eq!(scheduled_by(&test.rabbit, "nostr:1").len(), 1);
    // Used once: « 1 » is now a text, said aloud; « Bonne nuit » stays.
    let again = test.send(LEA, false, "1").await;
    assert_ne!(
        again.as_deref(),
        Some("Message annulé : je ne le dirai pas.")
    );
    assert_eq!(scheduled_by(&test.rabbit, "nostr:1").len(), 1);
}

/// Each person sees and cancels her own messages only, even with the
/// action of another's (a forged Telegram button).
#[tokio::test]
async fn each_sees_and_cancels_only_hers() {
    let mut test = Test::new();
    test.send(LEA, false, "/programmer demain 9h Coucou").await;
    test.send(LEA, false, "1").await;
    let theirs = test.send(TOM, false, "/programmes").await;
    assert!(
        theirs
            .as_deref()
            .is_some_and(|reply| reply.starts_with("Tu n'as aucun message programmé.")),
        "{theirs:?}"
    );
    let forged = test
        .desk
        .handle(
            &mut test.rabbit,
            &TOM,
            false,
            Input::Action(&Action::Unschedule(1)),
        )
        .await
        .map(|reply| reply.text);
    assert_eq!(
        forged.as_deref(),
        Some("Ce message n'est plus programmé (déjà dit ou annulé).")
    );
    assert_eq!(scheduled_by(&test.rabbit, "nostr:1").len(), 1);
}

/// What cannot be scheduled is refused before the tone, but for what only
/// the table knows (the messages waiting).
#[tokio::test]
async fn schedule_refusals() {
    let mut test = Test::new();
    for (asked, answer) in [
        ("/programmer aujourd'hui 8h Coucou", "C'est déjà passé."),
        (
            "/programmer 20 janvier 2028 9h Coucou",
            "Pas plus d'un an à l'avance.",
        ),
        ("/programmer 31/04 9h Coucou", "Cette date n'existe pas."),
        ("/programmer demain Coucou", SCHEDULE_USAGE),
        ("/programmer", SCHEDULE_USAGE),
    ] {
        assert_eq!(
            test.send(LEA, false, asked).await.as_deref(),
            Some(answer),
            "{asked}"
        );
    }
    let long = format!("/programmer demain 9h {}", "a".repeat(MAX_TEXT + 1));
    assert_eq!(
        test.send(LEA, false, &long).await.as_deref(),
        Some("Écris un message de 1 à 300 caractères.")
    );
    // A year ahead at most: 15 January 2028 at 10:00 is within it.
    test.send(LEA, false, "/programmer 15 janvier 2028 10h Coucou")
        .await;
    let far = test.send(LEA, false, "1").await;
    assert!(far.is_some_and(|reply| reply.starts_with("C'est noté")));
}

/// Without a message server, `/programmer` is refused before the tone is
/// asked: nothing to choose for nothing.
#[tokio::test]
async fn schedule_refused_at_once_without_voice_server() {
    let mut test = Test::new();
    test.rabbit.no_voice_server = true;
    assert_eq!(
        test.send(LEA, false, "/programmer demain 9h Coucou")
            .await
            .as_deref(),
        Some(NOT_ENROLLED)
    );
    // No tone waits: « 1 » is a text said aloud.
    test.send(LEA, false, "1").await;
    assert!(test.rabbit.scheduled.is_empty());
}

/// Before the time of the network, « demain » would be read on the clock
/// of the last stop: refused, nothing read, no tone asked.
#[tokio::test]
async fn schedule_refused_before_the_clock_is_set() {
    let mut test = Test::new();
    test.rabbit.clock_unset = true;
    assert_eq!(
        test.send(LEA, false, "/programmer demain 9h Coucou")
            .await
            .as_deref(),
        Some(CLOCK_NOT_SET)
    );
    test.send(LEA, false, "1").await;
    assert!(test.rabbit.scheduled.is_empty());
    test.rabbit.clock_unset = false;
    test.send(LEA, false, "/programmer demain 9h Coucou").await;
    let noted = test.send(LEA, false, "1").await;
    assert!(noted.is_some_and(|reply| reply.starts_with("C'est noté")));
}

/// On Nostr, a scheduled message counts in the texts of the hour (its
/// voice is a request to the server), with the others said.
#[tokio::test]
async fn schedule_counts_in_the_texts_of_the_hour() {
    let mut test = Test::new();
    for _ in 0..VOICE_PER_HOUR {
        test.send(LEA, false, "/programmer demain 9h Coucou").await;
        let noted = test.send(LEA, false, "1").await;
        assert!(noted.is_some_and(|reply| reply.starts_with("C'est noté")));
    }
    assert_eq!(
        test.send(LEA, false, "/programmer demain 9h Encore")
            .await
            .as_deref(),
        Some(TOO_MUCH_VOICE)
    );
    // Tom has his own.
    test.send(TOM, false, "/programmer demain 9h Coucou").await;
    let noted = test.send(TOM, false, "1").await;
    assert!(noted.is_some_and(|reply| reply.starts_with("C'est noté")));
    // An hour later, Léa again.
    test.later(61);
    test.send(LEA, false, "/programmer demain 10h Encore").await;
    let noted = test.send(LEA, false, "1").await;
    assert!(noted.is_some_and(|reply| reply.starts_with("C'est noté")));
    assert_eq!(test.rabbit.scheduled.len(), VOICE_PER_HOUR + 2);
}

/// Ten waiting for a person: « plein pour toi »; twenty for all: « plein »,
/// for everybody.
#[tokio::test]
async fn scheduled_full_for_one_then_for_all() {
    let mut test = Test::new();
    let waiting = |asked_by: &str, id: i32| {
        (
            asked_by.to_owned(),
            Scheduled {
                id,
                text: "Avant".to_owned(),
                tone: Tone::Normal,
                at: start() + SignedDuration::from_hours(5),
                said: false,
                as_ready: false,
            },
        )
    };
    for id in 1..=10 {
        test.rabbit.scheduled.push(waiting("nostr:2", id));
    }
    test.send(TOM, false, "/programmer demain 9h Coucou").await;
    let full = test.send(TOM, false, "1").await;
    assert_eq!(
        full.as_deref(),
        Some(
            "Tu as déjà 10 messages programmés qui attendent d'être dits : annules-en un \
             avec /programmes, ou réessaie quand l'un d'eux sera passé."
        )
    );
    for id in 11..=20 {
        test.rabbit.scheduled.push(waiting("web", id));
    }
    test.send(LEA, false, "/programmer demain 9h Coucou").await;
    let full = test.send(LEA, false, "1").await;
    assert!(
        full.as_deref()
            .is_some_and(|reply| reply.starts_with("20 messages programmés attendent déjà")),
        "{full:?}"
    );
    assert_eq!(test.rabbit.scheduled.len(), MAX_SCHEDULED);
}

/// The tone of a scheduled message waits ten minutes, as a message's.
#[tokio::test]
async fn schedule_tone_expires() {
    let mut test = Test::new();
    test.send(LEA, false, "/programmer demain 9h Coucou").await;
    test.later(11);
    let late = test
        .desk
        .handle(
            &mut test.rabbit,
            &LEA,
            false,
            Input::Action(&Action::Tone(Some(Tone::Calme))),
        )
        .await
        .map(|reply| reply.text);
    assert_eq!(
        late.as_deref(),
        Some("Message expiré, renvoie-le avec /programmer.")
    );
    assert!(test.rabbit.scheduled.is_empty());
}

/// A long text is cut in the list, on one line.
#[test]
fn listed_texts_cut_on_one_line() {
    let rows = [Scheduled {
        id: 4,
        text: format!("Ligne\n{}", "é".repeat(80)),
        tone: Tone::Normal,
        at: paris_time("2027-01-16T09:00"),
        said: false,
        as_ready: false,
    }];
    let reply = scheduled_list(&rows, &paris());
    assert_eq!(reply.choices, Choices::Unschedule(vec![4]));
    let line = reply.text.lines().nth(1).unwrap_or_default();
    assert_eq!(
        line,
        format!(
            "1. samedi 16 janvier, 09:00 : « Ligne {}… »",
            "é".repeat(54)
        )
    );
    assert_eq!(reply.text.lines().count(), 2);
}

#[test]
fn warning_of_the_day_before() {
    let row = Scheduled {
        id: 4,
        text: "Bon anniversaire !".to_owned(),
        tone: Tone::Normal,
        at: paris_time("2027-01-16T09:00"),
        said: false,
        as_ready: false,
    };
    assert_eq!(
        warning(&row, &paris()),
        "Je dois dire « Bon anniversaire ! » samedi 16 janvier, 09:00, mais sa voix n'est \
         pas encore prête (le serveur de messages ne l'a pas encore faite). Si elle manque \
         encore à l'heure, je ferai seulement sonner un carillon."
    );
}

/// The key of a rabbit of the family: its secret is `digit`, 64 times.
fn key(digit: char) -> nostr::prelude::PublicKey {
    nostr::prelude::Keys::parse(&digit.to_string().repeat(64))
        .unwrap_or_else(|_| unreachable!("{digit}"))
        .public_key()
}

/// A rabbit of the family: its [`key`], name, role.
fn member(digit: char, name: &str, role: FamilyRole) -> Relative {
    Relative {
        key: key(digit),
        name: name.to_owned(),
        role,
    }
}

/// Two rabbits in the family: Tom's, and one without a name.
fn family() -> Vec<Relative> {
    vec![
        member('a', "Lapin de Tom", FamilyRole::Member),
        member('b', "", FamilyRole::Member),
    ]
}

/// A library with one saved choreography, « Fête » (`fete`).
fn library() -> anyhow::Result<(tempfile::TempDir, Library)> {
    let directory = tempfile::tempdir()?;
    let folder = directory.path().join(nabchor::LIBRARY);
    std::fs::create_dir_all(&folder)?;
    std::fs::write(folder.join("fete.chor"), [0, 1, 10, 1, 0])?;
    let model = r#"{"title": "Fête", "choreography": {"tempo_ms": 100, "steps": [{"ticks": 1}]}}"#;
    std::fs::write(folder.join("fete.json"), model)?;
    let library = Library::at(directory.path());
    Ok((directory, library))
}

#[tokio::test]
async fn thinking_of_a_rabbit_of_the_family() {
    let mut test = Test::new();
    // No family yet.
    let alone = test.send(LEA, false, "/pense").await;
    assert_eq!(alone.as_deref(), Some(crate::commands::NO_FAMILY));
    test.rabbit.family = family();
    let list = test.send(LEA, false, "/pense").await.unwrap_or_default();
    assert!(
        list.starts_with("À quel lapin ?")
            && list.contains("1. Lapin de Tom\n2. un lapin sans nom\n3. Toute la famille"),
        "{list}"
    );
    let sent = test.send(LEA, false, "1").await.unwrap_or_default();
    assert!(
        sent.starts_with("💗 C'est envoyé à Lapin de Tom."),
        "{sent}"
    );
    // By name, and to all.
    test.send(LEA, false, "/pense tom").await;
    let all = test.send(LEA, false, "/pense 3").await.unwrap_or_default();
    assert!(all.contains("toute la famille"), "{all}");
    let tom = Some(key('a').to_hex());
    assert_eq!(
        test.rabbit.gifts,
        [
            (Gift::Thinking, tom.clone()),
            (Gift::Thinking, tom),
            (Gift::Thinking, None)
        ]
    );
    // A name of no rabbit: the list again, nothing sent.
    let unknown = test
        .send(LEA, false, "/pense lea")
        .await
        .unwrap_or_default();
    assert!(
        unknown.starts_with("Je ne trouve pas « lea »."),
        "{unknown}"
    );
    // Tom's rabbit left the family since the list.
    test.send(LEA, false, "/pense").await;
    test.rabbit.family.remove(0);
    let gone = test.send(LEA, false, "1").await;
    assert_eq!(
        gone.as_deref(),
        Some("Ce lapin n'est plus dans la famille.")
    );
    // The warren not running.
    test.rabbit.warren_off = true;
    let off = test.send(LEA, false, "/pense 2").await;
    assert_eq!(off.as_deref(), Some("La Garenne n'est pas encore prête."));
    assert_eq!(test.rabbit.gifts.len(), 3);
    // Never said aloud: these are commands.
    assert!(test.rabbit.said.is_empty());
}

#[tokio::test]
async fn dance_given_in_two_steps() -> anyhow::Result<()> {
    let mut test = Test::new();
    test.rabbit.family = family();
    // No choreography saved.
    let none = test.send(LEA, false, "/fairedanser").await;
    assert_eq!(none.as_deref(), Some(crate::commands::NO_CHOREOGRAPHY));
    let (_directory, library) = library()?;
    test.rabbit.choreographies = library;
    let which = test
        .send(LEA, false, "/fairedanser")
        .await
        .unwrap_or_default();
    assert!(
        which.starts_with("Quelle chorégraphie envoyer ?") && which.contains("1. Fête"),
        "{which}"
    );
    let whom = test.send(LEA, false, "1").await.unwrap_or_default();
    assert!(
        whom.starts_with("Quel lapin la danse ?") && whom.contains("3. Toute la famille"),
        "{whom}"
    );
    let sent = test.send(LEA, false, "3").await.unwrap_or_default();
    assert!(
        sent.starts_with("💃 C'est envoyé à toute la famille."),
        "{sent}"
    );
    assert_eq!(test.rabbit.gifts, [(Gift::Dance("fete".to_owned()), None)]);
    // By name in one go, then a number; this rabbit does not dance.
    test.send(LEA, false, "/fairedanser fête").await;
    test.send(LEA, false, "2").await;
    assert_eq!(test.rabbit.gifts.len(), 2);
    assert!(test.rabbit.nabd.is_empty());
    // No family: not even the choreographies.
    test.rabbit.family.clear();
    let alone = test.send(LEA, false, "/fairedanser").await;
    assert_eq!(alone.as_deref(), Some(crate::commands::NO_FAMILY));
    Ok(())
}

/// `/partager`: what kind, which item, which rabbit; one choice only is
/// no question; `/partager fip` finds the radio among the four lists.
#[tokio::test]
async fn shared_in_three_steps_or_fewer() -> anyhow::Result<()> {
    let mut test = Test::new();
    test.rabbit.radios.clear();
    // No family: nothing else is said.
    let alone = test.send(LEA, false, "/partager").await;
    assert_eq!(alone.as_deref(), Some(crate::commands::NO_FAMILY));
    test.rabbit.family = family();
    let nothing = test.send(LEA, false, "/partager").await;
    assert_eq!(nothing.as_deref(), Some(NOTHING_TO_SHARE));
    // One radio only: the kind and the item are no question.
    test.rabbit.radios = vec![fip()];
    let whom = test.send(LEA, false, "/partager").await.unwrap_or_default();
    assert!(
        whom.starts_with("À quel lapin ?") && whom.contains("2. un lapin sans nom"),
        "{whom}"
    );
    let sent = test.send(LEA, false, "1").await.unwrap_or_default();
    assert!(
        sent.starts_with(
            "🏷️ La radio « fip-midfi » est envoyée à Lapin de Tom. Sur la page Tags NFC de son lapin"
        ),
        "{sent}"
    );
    assert_eq!(
        test.rabbit.gifts,
        [(Gift::Share(Shared::Radio(2)), Some(key('a').to_hex()))]
    );
    // A name that is in no list is not the only radio.
    let unknown = test
        .send(LEA, false, "/partager xyz")
        .await
        .unwrap_or_default();
    assert!(
        unknown.starts_with("Je ne trouve pas « xyz ». Quelle radio ?"),
        "{unknown}"
    );
    // Four kinds: the kind first, then the item.
    let (_directory, library) = library()?;
    test.rabbit.choreographies = library;
    test.rabbit.podcasts = vec![(5, "Pompon".to_owned())];
    test.rabbit.books = vec![(47, "Les Misérables".to_owned())];
    let kinds = test.send(LEA, false, "/partager").await.unwrap_or_default();
    assert!(
        kinds.starts_with("Que veux-tu partager ?")
            && kinds.contains("1. Une radio")
            && kinds.contains("3. Un livre audio")
            && kinds.contains("4. Une chorégraphie"),
        "{kinds}"
    );
    // The kind of one item goes straight to the rabbit.
    let whom = test.send(LEA, false, "3").await.unwrap_or_default();
    assert!(whom.starts_with("À quel lapin ?"), "{whom}");
    test.send(LEA, false, "3").await;
    assert_eq!(
        test.rabbit.gifts.last(),
        Some(&(Gift::Share(Shared::Book(47)), None))
    );
    // Two podcasts: the question of their kind.
    test.rabbit.podcasts.push((6, "Lucie".to_owned()));
    test.send(LEA, false, "/partager").await;
    let which = test.send(LEA, false, "2").await.unwrap_or_default();
    assert!(which.starts_with("Quel podcast ?"), "{which}");
    test.rabbit.podcasts.truncate(1);
    // By its name, in any list; to the whole family, named.
    let to_all = test
        .send(LEA, false, "/partager pompon")
        .await
        .unwrap_or_default();
    assert!(to_all.starts_with("À quel lapin ?"), "{to_all}");
    let sent = test.send(LEA, false, "3").await.unwrap_or_default();
    assert!(
        sent.starts_with("🏷️ Le podcast « Pompon » est envoyé à toute la famille. Sur la page Tags NFC de son lapin"),
        "{sent}"
    );
    test.send(LEA, false, "/partager fête").await;
    test.send(LEA, false, "1").await;
    assert_eq!(
        test.rabbit.gifts.last(),
        Some(&(
            Gift::Share(Shared::Choreography("fete".to_owned())),
            Some(key('a').to_hex())
        ))
    );
    // One member only: no question either; a gift too soon is told.
    test.rabbit.family.truncate(1);
    test.rabbit.gift_waits = true;
    let wait = test
        .send(LEA, false, "/partager fip")
        .await
        .unwrap_or_default();
    assert!(
        wait.starts_with("Tu viens d'envoyer quelque chose à Lapin de Tom"),
        "{wait}"
    );
    assert_eq!(test.rabbit.gifts.len(), 4);
    Ok(())
}

#[tokio::test]
async fn remote_help_only_ticked_and_for_the_role() {
    let mut test = Test::new();
    // The role first: who may not restart the rabbit learns nothing more.
    for command in ["/mettreajour", "/relancer", "/journal"] {
        let refused = test.send(TOM, false, command).await.unwrap_or_default();
        assert!(refused.contains("réservée"), "{command} {refused}");
    }
    // The box not ticked.
    for command in ["/mettreajour", "/relancer", "/relancer 2", "/journal"] {
        let off = test.send(LEA, true, command).await;
        assert_eq!(
            off.as_deref(),
            Some(crate::commands::REMOTE_HELP_OFF),
            "{command}"
        );
    }
    // The help of an admin speaks of it; the help of the others, not.
    let help = test.send(LEA, true, "/aide").await.unwrap_or_default();
    assert!(
        help.contains("/mettreajour") && help.contains("/journal"),
        "{help}"
    );
    let help = test.send(TOM, false, "/aide").await.unwrap_or_default();
    assert!(
        !help.contains("/mettreajour") && !help.contains("/journal"),
        "{help}"
    );
    assert!(test.rabbit.remote_helps.is_empty());
}

#[tokio::test]
async fn remote_journal_without_yes_and_kept() {
    let mut test = Test::new();
    test.rabbit.remote_help_on = true;
    // Read only: no « OUI » asked; the last errors come later.
    let journal = test.send(LEA, true, "/journal").await;
    assert_eq!(journal.as_deref(), Some(JOURNAL_ASKED));
    assert_eq!(test.rabbit.remote_helps.len(), 1);
    let (request, asked_by) = &test.rabbit.remote_helps[0];
    assert_eq!(*request, Request::Journal);
    assert!(
        asked_by.starts_with(nabvoices::ASKED_BY_NOSTR),
        "{asked_by}"
    );
    // Twice in a minute: the second waits, nothing more asked of root.
    let again = test.send(LEA, true, "/journal").await;
    assert_eq!(again.as_deref(), Some(JOURNAL_TOO_SOON));
    assert_eq!(test.rabbit.remote_helps.len(), 1);
    // An argument changes nothing (no unit, no number of lines to choose).
    test.rabbit.journal = JournalTurn::default();
    let journal = test.send(LEA, true, "/journal nabz 1000").await;
    assert_eq!(journal.as_deref(), Some(JOURNAL_ASKED));
    // Who may not restart the rabbit: refused, nothing asked of root.
    let refused = test.send(TOM, false, "/journal").await.unwrap_or_default();
    assert!(refused.contains("réservée"), "{refused}");
    assert_eq!(test.rabbit.remote_helps.len(), 2);
    assert!(test.rabbit.nabd.is_empty());
}

#[tokio::test]
async fn remote_upgrade_confirmed_by_yes() {
    let mut test = Test::new();
    test.rabbit.remote_help_on = true;
    let asked = test
        .send(LEA, true, "/mettreajour")
        .await
        .unwrap_or_default();
    assert!(
        asked.starts_with("Vraiment mettre à jour le lapin ?") && asked.contains("OUI"),
        "{asked}"
    );
    let no = test.send(LEA, true, "non").await;
    assert_eq!(no.as_deref(), Some("D'accord, pas de mise à jour."));
    test.send(LEA, true, "/mettreajour").await;
    let done = test.send(LEA, true, "OUI").await.unwrap_or_default();
    assert!(done.starts_with("La mise à jour commence"), "{done}");
    assert_eq!(test.rabbit.remote_helps.len(), 1);
    assert_eq!(test.rabbit.remote_helps[0].0, Request::Upgrade);
    // Never a packet to nabd: no reboot, no shut-down.
    assert!(test.rabbit.nabd.is_empty());
    // The box unticked between the question and the « oui ».
    test.send(LEA, true, "/mettreajour").await;
    test.rabbit.remote_help_on = false;
    let late = test.send(LEA, true, "OUI").await;
    assert_eq!(late.as_deref(), Some(crate::commands::REMOTE_HELP_OFF));
    // The role taken away between the question and the « oui ».
    test.rabbit.remote_help_on = true;
    test.send(LEA, true, "/mettreajour").await;
    test.send(LEA, false, "OUI").await;
    assert_eq!(test.rabbit.remote_helps.len(), 1);
    // Two minutes to answer: later, « OUI » does nothing.
    test.send(LEA, true, "/mettreajour").await;
    test.later(3);
    let late = test.send(LEA, true, "OUI").await;
    assert_eq!(
        late.as_deref(),
        Some("Demande expirée, recommence la commande.")
    );
    assert_eq!(test.rabbit.remote_helps.len(), 1);
}

#[tokio::test]
async fn remote_restart_asks_yes() {
    let mut test = Test::new();
    test.rabbit.remote_help_on = true;
    let list = test.send(LEA, true, "/relancer").await.unwrap_or_default();
    assert!(
        list.starts_with("Quel service relancer ?")
            && list.contains("1. nabz (services : météo, Garenne…)")
            && list.contains("4. nabz-bt (le Bluetooth)"),
        "{list}"
    );
    // A number asks « OUI » first: nothing is done yet.
    let asked = test.send(LEA, true, "2").await.unwrap_or_default();
    assert!(
        asked.starts_with("Vraiment relancer nabd-rs (lumières, oreilles, sons) ?")
            && asked.contains("OUI"),
        "{asked}"
    );
    assert!(test.rabbit.remote_helps.is_empty());
    let done = test.send(LEA, true, "oui").await;
    assert_eq!(
        done.as_deref(),
        Some("Je relance nabd-rs (lumières, oreilles, sons) dans quelques secondes.")
    );
    let no = test.send(LEA, true, "/relancer 3").await;
    assert!(no.is_some_and(|asked| asked.contains("OUI")));
    let no = test.send(LEA, true, "NON").await;
    assert_eq!(no.as_deref(), Some("D'accord, je ne relance rien."));
    // A name picks its service, even held by another label (nabz-bt).
    let bluetooth = test.send(LEA, true, "/relancer nabz-bt").await;
    assert!(bluetooth.is_some_and(|asked| asked.starts_with("Vraiment relancer nabz-bt")));
    let no = test.send(LEA, true, "NON").await;
    assert_eq!(no.as_deref(), Some("D'accord, je ne relance rien."));
    let nabz = test.send(LEA, true, "/relancer nabz").await;
    assert!(nabz.is_some_and(|asked| asked.starts_with("Vraiment relancer nabz (")));
    let nabz = test.send(LEA, true, "OUI").await.unwrap_or_default();
    assert!(
        nabz.contains("je ne réponds plus pendant une minute"),
        "{nabz}"
    );
    assert_eq!(
        test.rabbit
            .remote_helps
            .iter()
            .map(|(request, _)| *request)
            .collect::<Vec<_>>(),
        [Request::Restart(Unit::NabdRs), Request::Restart(Unit::Nabz)]
    );
    // nabz restarted: the relays give the same « OUI » again to a new desk,
    // which asked nothing. Nothing is restarted twice.
    test.desk = Desk::new(Channel::Nostr);
    let replayed = test.send(LEA, true, "OUI").await;
    assert_eq!(
        replayed.as_deref(),
        Some("Demande expirée, recommence la commande.")
    );
    // The box unticked between the question and the « oui ».
    test.send(LEA, true, "/relancer 2").await;
    test.rabbit.remote_help_on = false;
    let late = test.send(LEA, true, "OUI").await;
    assert_eq!(late.as_deref(), Some(crate::commands::REMOTE_HELP_OFF));
    assert_eq!(test.rabbit.remote_helps.len(), 2);
    // Neither a shell nor a unit outside the list.
    test.rabbit.remote_help_on = true;
    let other = test
        .send(LEA, true, "/relancer postgresql")
        .await
        .unwrap_or_default();
    assert!(
        other.starts_with("Je ne trouve pas « postgresql »."),
        "{other}"
    );
    let other = test
        .send(LEA, true, "/relancer 5")
        .await
        .unwrap_or_default();
    assert!(other.starts_with("Je ne trouve pas"), "{other}");
    // An old list, the role taken away since: nothing.
    test.send(LEA, true, "/relancer").await;
    assert_eq!(test.send(LEA, false, "3").await, None);
    // The role taken away between the question and the « oui ».
    test.send(LEA, true, "/relancer 3").await;
    test.send(LEA, false, "OUI").await;
    assert_eq!(test.rabbit.remote_helps.len(), 2);
}

/// Asleep, what plays is refused at once, by the command, its argument or
/// a button shown before (nabd would keep it until it expires, unplayed);
/// what is written, and the wake-up, still work.
#[tokio::test]
async fn asleep_refuses_what_plays() -> anyhow::Result<()> {
    let mut test = Test::new();
    let (_directory, library) = library()?;
    test.rabbit.choreographies = library;
    test.rabbit.podcasts = vec![(3, "Pompon".to_owned())];
    test.rabbit.asleep = true;
    for text in [
        "/podcast",
        "/podcast pompon",
        "/danse",
        "/danse fete",
        "/taichi",
        "/humeur",
        "/recaler",
        "/meteo",
        "/radio",
        "/radio fip",
    ] {
        assert_eq!(
            test.send(LEA, false, text).await.as_deref(),
            Some(ASLEEP),
            "{text}"
        );
    }
    for action in [
        Action::Podcast(3),
        Action::Dance("fete".to_owned()),
        Action::Radio(2),
    ] {
        let reply = test
            .desk
            .handle(&mut test.rabbit, &LEA, false, Input::Action(&action))
            .await
            .map(|reply| reply.nostr_text());
        assert_eq!(reply.as_deref(), Some(ASLEEP), "{action:?}");
    }
    assert!(test.rabbit.nabd.is_empty());
    assert_eq!(test.rabbit.ears_homed, 0);
    assert_eq!(test.rabbit.weather_said, 0);
    // Written, not played.
    let written = test
        .send(LEA, false, "/meteo Moscou")
        .await
        .unwrap_or_default();
    assert!(written.starts_with("La météo de « Moscou »."), "{written}");
    assert_eq!(
        test.send(LEA, false, "/reveiller").await.as_deref(),
        Some("Le lapin se réveille. ☀️")
    );
    assert_eq!(test.rabbit.nabd, vec![json!({"type": "wakeup"})]);
    Ok(())
}

/// `/famille` (1.17) in its four situations: no family, a couple with its
/// kits and its next anniversary, a kit at home, a simple family; never a
/// crush; Nostr only.
#[tokio::test]
async fn the_family_told() {
    let mut test = Test::new();
    test.rabbit.now = paris_time("2028-04-01T10:00");
    let said = |text: Option<String>| text.unwrap_or_default();
    assert_eq!(
        said(test.send(LEA, false, "/famille").await),
        "Ce lapin n'a pas encore de famille."
    );
    test.rabbit.household = Household {
        name: "Biscotte".to_owned(),
        family_name: "des Carottes".to_owned(),
        wed_at: u64::try_from(paris_time("2027-05-03T15:00").as_millisecond()).ok(),
        others: Vec::new(),
    };
    test.rabbit.family = vec![
        member('c', "Flocon", FamilyRole::Spouse),
        member('d', "Myrtille", FamilyRole::Kit),
        member('e', "Praline", FamilyRole::Kit),
    ];
    assert_eq!(
        said(test.send(LEA, false, "/famille").await),
        "Famille des Carottes : Biscotte et Flocon, mariés depuis le 3 mai 2027 (noces de \
         trèfle le 3 mai). Lapereaux : Myrtille, Praline."
    );
    // The lists name the roles; a member is still found by its name.
    let list = said(test.send(LEA, false, "/pense").await);
    assert!(
        list.contains("1. Flocon (conjoint)\n2. Myrtille (lapereau)\n3. Praline (lapereau)\n4. Toute la famille"),
        "{list}"
    );
    let sent = said(test.send(LEA, false, "/pense flocon").await);
    assert!(sent.starts_with("💗 C'est envoyé à Flocon."), "{sent}");
    // A kit at home.
    test.rabbit.household.name = "Praline".to_owned();
    test.rabbit.household.wed_at = None;
    test.rabbit.family = vec![
        member('a', "Biscotte", FamilyRole::Parent),
        member('c', "Flocon", FamilyRole::Parent),
        member('d', "Myrtille", FamilyRole::Member),
    ];
    assert_eq!(
        said(test.send(LEA, false, "/famille").await),
        "Praline, lapereau de Biscotte et Flocon (famille des Carottes)."
    );
    // A simple family (before 1.17): every rabbit, this one first.
    test.rabbit.household.family_name.clear();
    test.rabbit.family = vec![
        member('a', "Léa", FamilyRole::Member),
        member('c', "Max", FamilyRole::Member),
    ];
    assert_eq!(
        said(test.send(LEA, false, "/famille").await),
        "Famille : Praline, Léa, Max."
    );
    let help = said(test.send(LEA, false, "/aide").await);
    assert!(help.contains("/famille"), "{help}");
    assert!(!help.contains("béguin"), "{help}");
    assert!(!Command::Family.offered(Channel::Telegram, true));
}
