//! Logic of the bot: who may talk to it, pairing, conversations, commands.
//!
//! Everything outside (Telegram, PostgreSQL, nabd, message server, clock) goes
//! through the `World` trait: the real one in `world.rs`, a fake one in the
//! tests below.

use std::collections::HashMap;

use jiff::Timestamp;
use serde_json::Value;

use super::api::{Buttons, Update, User};
use super::commands::{self, Callback, Command, Recipient};
use crate::actions;
use crate::choreographies::Library;
use crate::voice::Tone;

/// The rabbit, its database and its servers, as seen by the bot.
#[allow(async_fn_in_trait)] // used with static dispatch only
pub trait World {
    fn now(&self) -> Timestamp;
    /// The choreographies saved in the web page, and their usages.
    fn choreographies(&self) -> &Library;
    /// The podcasts with an episode: (feed id, name).
    async fn podcasts(&mut self) -> Result<Vec<(i32, String)>, String>;
    /// The packet that plays the episode of a podcast.
    async fn podcast(&mut self, feed_id: i32, expiration: &str) -> Result<Value, String>;
    async fn reply(&mut self, chat_id: i64, text: &str, buttons: Buttons);
    /// Stops the spinner of a pressed button (errors ignored: an old button).
    async fn answer_callback(&mut self, callback_id: &str);
    async fn send_nabd(&mut self, packet: Value);
    /// Overrides the sleep schedule of the clock (true: stay asleep) until
    /// the schedule agrees, as the sleep tag does: otherwise the clock
    /// undoes a sleep or a wakeup ordered outside the schedule.
    async fn override_schedule(&mut self, asleep: bool);
    /// Asks the weather service to say the forecast of today, then of
    /// tomorrow, as the voice commands do; Err: why it cannot (no place).
    async fn say_weather(&mut self) -> Result<(), String>;
    async fn is_paired(&mut self, chat_id: i64) -> bool;
    /// Pending pairing code and its expiry ("" if none).
    async fn pairing_code(&mut self) -> (String, Option<Timestamp>);
    /// Consumes the code if it is still the pending one; true if it was.
    async fn consume_pairing_code(&mut self, code: &str) -> bool;
    async fn add_account(&mut self, chat_id: i64, name: &str);
    async fn rabbit_name(&mut self) -> String;
    async fn health_text(&mut self) -> String;
    /// Rabbits enrolled on the message server: (id, name); Err: why not.
    async fn voice_rabbits(&mut self) -> Result<Vec<(i64, String)>, String>;
    async fn send_voice_message(
        &mut self,
        text: &str,
        rabbit_ids: Option<Vec<i64>>,
        tone: Tone,
    ) -> Result<(), String>;
}

/// State of a conversation between two messages.
#[derive(Debug, Clone, PartialEq)]
enum Conversation {
    /// The next plain text is a message to say.
    Writing,
    ChoosingRecipient {
        text: String,
        valid_until: Timestamp,
    },
    /// The recipient is chosen (None: every rabbit); the tone sends it.
    ChoosingTone {
        text: String,
        rabbit_ids: Option<Vec<i64>>,
        valid_until: Timestamp,
    },
    Confirming {
        command: Command,
        valid_until: Timestamp,
    },
}

/// Longest message of the message server (messages.longueur_max).
pub const MESSAGE_MAX_LENGTH: usize = 300;
const EXPIRATION_MINUTES: i64 = 2;

pub struct Bot<W: World> {
    pub world: W,
    conversations: HashMap<i64, Conversation>,
    /// Wrong codes per conversation, for the code below.
    pairing_failures: HashMap<i64, u32>,
    pairing_code: String,
}

impl<W: World> Bot<W> {
    pub fn new(world: W) -> Self {
        Self {
            world,
            conversations: HashMap::new(),
            pairing_failures: HashMap::new(),
            pairing_code: String::new(),
        }
    }

    pub async fn handle(&mut self, update: &Update) {
        let (message, sender, data, text) = if let Some(query) = &update.callback_query {
            self.world.answer_callback(&query.id).await;
            (
                query.message.as_ref(),
                &query.from,
                query.data.as_deref(),
                None,
            )
        } else if let Some(message) = &update.message {
            let Some(sender) = &message.from else { return };
            let text = message.text.as_deref().unwrap_or_default();
            (Some(message), sender, None, Some(text))
        } else {
            return;
        };
        let Some(chat) = message.map(|message| &message.chat) else {
            return;
        };
        // Private conversations only: in a group, anyone could drive the
        // rabbit. In a private chat, the chat id is the user id.
        if chat.kind != "private" || chat.id != sender.id {
            return;
        }
        if !self.world.is_paired(chat.id).await {
            if let Some(text) = text {
                self.pair(chat.id, text, sender).await;
            }
        } else if let Some(data) = data {
            self.handle_button(chat.id, data).await;
        } else if let Some(text) = text {
            self.handle_text(chat.id, text).await;
        }
    }

    /// `/start CODE` from an unknown account: pair it if the code is good.
    async fn pair(&mut self, chat_id: i64, text: &str, sender: &User) {
        let (Some(Command::Start), code) = commands::parse(text) else {
            return; // strangers get no answer
        };
        let (pending, expires) = self.world.pairing_code().await;
        let now = self.world.now();
        if code.is_empty() || !commands::code_pending(&pending, expires, now) {
            return;
        }
        if pending != self.pairing_code {
            self.pairing_code.clone_from(&pending);
            self.pairing_failures.clear();
        }
        let failures = self.pairing_failures.entry(chat_id).or_default();
        if *failures >= commands::PAIRING_MAX_FAILURES {
            return;
        }
        if !commands::code_matches(&code, &pending, expires, now) {
            *failures += 1;
            self.world
                .reply(chat_id, "Code inconnu ou expiré.", Vec::new())
                .await;
            return;
        }
        // One account per code: consumed only if still the pending one.
        if !self.world.consume_pairing_code(&pending).await {
            return;
        }
        let name = [sender.first_name.as_deref(), sender.last_name.as_deref()]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" ");
        let name = if name.is_empty() {
            sender
                .username
                .clone()
                .unwrap_or_else(|| chat_id.to_string())
        } else {
            name
        };
        let name: String = name.chars().take(100).collect();
        self.world.add_account(chat_id, &name).await;
        tracing::info!(chat_id, "paired");
        let help = commands::help(&self.world.rabbit_name().await);
        self.world
            .reply(
                chat_id,
                &format!("C'est noté, je t'obéis maintenant ! 🐰\n\n{help}"),
                commands::menu_buttons(),
            )
            .await;
    }

    async fn handle_text(&mut self, chat_id: i64, text: &str) {
        let (command, argument) = commands::parse(text);
        let state = self.conversations.remove(&chat_id);
        match (command, state) {
            (Some(command), _) => self.run(chat_id, command, &argument).await,
            (None, Some(Conversation::Writing)) => self.choose_recipient(chat_id, &argument).await,
            (None, _) => self.help(chat_id).await,
        }
    }

    async fn handle_button(&mut self, chat_id: i64, data: &str) {
        match Callback::parse(data) {
            Some(Callback::Command(command)) => {
                self.conversations.remove(&chat_id);
                self.run(chat_id, command, "").await;
            }
            Some(Callback::Recipient(recipient)) => self.choose_tone(chat_id, recipient).await,
            Some(Callback::Tone(tone)) => self.send_voice_message(chat_id, tone).await,
            Some(Callback::Confirm(answer)) => self.confirm_power(chat_id, answer).await,
            Some(Callback::Dance(name)) => self.dance(chat_id, &name).await,
            Some(Callback::Podcast(feed)) => self.podcast(chat_id, feed).await,
            None => {}
        }
    }

    async fn run(&mut self, chat_id: i64, command: Command, argument: &str) {
        match command {
            Command::Start | Command::Help => self.help(chat_id).await,
            Command::Health => {
                let text = self.world.health_text().await;
                self.world.reply(chat_id, &text, Vec::new()).await;
            }
            Command::Message if argument.is_empty() => {
                self.conversations.insert(chat_id, Conversation::Writing);
                self.world
                    .reply(chat_id, "Écris ton message :", Vec::new())
                    .await;
            }
            Command::Message => self.choose_recipient(chat_id, argument).await,
            Command::Sleep => {
                self.world.override_schedule(true).await;
                self.world.send_nabd(actions::sleep_packet(true)).await;
                self.world
                    .reply(chat_id, "Le lapin va dormir. 😴", Vec::new())
                    .await;
            }
            Command::WakeUp => {
                self.world.override_schedule(false).await;
                self.world.send_nabd(actions::sleep_packet(false)).await;
                self.world
                    .reply(chat_id, "Le lapin se réveille. ☀️", Vec::new())
                    .await;
            }
            Command::Taichi => {
                let packet = actions::taichi(self.world.choreographies(), &self.expiration()).await;
                self.world.send_nabd(packet).await;
                self.world.reply(chat_id, "Tai chi ! 🥋", Vec::new()).await;
            }
            Command::Mood => {
                let packet = actions::mood(self.world.choreographies(), &self.expiration()).await;
                self.world.send_nabd(packet).await;
                self.world
                    .reply(chat_id, "Une humeur au hasard ! 🎲", Vec::new())
                    .await;
            }
            Command::Dance => {
                let saved = self.world.choreographies().saved().await;
                if saved.is_empty() {
                    let none = "Aucune chorégraphie enregistrée : compose-en dans la page \
                        Chorégraphies de l'interface du lapin.";
                    self.world.reply(chat_id, none, Vec::new()).await;
                } else {
                    let buttons = commands::dance_buttons(&saved);
                    self.world
                        .reply(chat_id, "Quelle chorégraphie ?", buttons)
                        .await;
                }
            }
            Command::Podcast => match self.world.podcasts().await {
                Ok(feeds) if feeds.is_empty() => {
                    let none = "Aucun épisode de podcast : abonne le lapin à un podcast dans la \
                        carte Podcasts de l'interface (page Services).";
                    self.world.reply(chat_id, none, Vec::new()).await;
                }
                Ok(feeds) => {
                    let buttons = commands::podcast_buttons(&feeds);
                    self.world.reply(chat_id, "Quel podcast ?", buttons).await;
                }
                Err(why) => self.world.reply(chat_id, &why, Vec::new()).await,
            },
            Command::Weather => {
                let answer = match self.world.say_weather().await {
                    Ok(()) => {
                        "Le lapin dit la météo d'aujourd'hui, puis celle de demain.".to_owned()
                    }
                    Err(why) => why,
                };
                self.world.reply(chat_id, &answer, Vec::new()).await;
            }
            Command::Reboot | Command::Shutdown => {
                let Some(power) = command.power() else { return };
                let valid_until = self.world.now() + commands::confirm_validity();
                self.conversations.insert(
                    chat_id,
                    Conversation::Confirming {
                        command,
                        valid_until,
                    },
                );
                self.world
                    .reply(
                        chat_id,
                        &format!("Vraiment {} le lapin ?{}", power.verb, power.warning),
                        commands::confirm_buttons(command, power),
                    )
                    .await;
            }
        }
    }

    /// Plays a saved choreography (button of /danse).
    async fn dance(&mut self, chat_id: i64, name: &str) {
        let expiration = self.expiration();
        let Some(packet) = actions::dance(self.world.choreographies(), name, &expiration).await
        else {
            self.world
                .reply(chat_id, "Cette chorégraphie n'existe plus.", Vec::new())
                .await;
            return;
        };
        self.world.send_nabd(packet).await;
        self.world.reply(chat_id, "En piste ! 💃", Vec::new()).await;
    }

    /// Plays the latest episode of a podcast (button of /podcast).
    async fn podcast(&mut self, chat_id: i64, feed: i32) {
        let expiration = self.expiration();
        match self.world.podcast(feed, &expiration).await {
            Ok(packet) => {
                self.world.send_nabd(packet).await;
                self.world
                    .reply(chat_id, "C'est parti ! 🎧", Vec::new())
                    .await;
            }
            Err(why) => self.world.reply(chat_id, &why, Vec::new()).await,
        }
    }

    fn expiration(&self) -> String {
        crate::services::expires_after(self.world.now(), EXPIRATION_MINUTES)
    }

    async fn help(&mut self, chat_id: i64) {
        let text = commands::help(&self.world.rabbit_name().await);
        self.world
            .reply(chat_id, &text, commands::menu_buttons())
            .await;
    }

    /// A "yes" counts only for the question just asked, not an old one.
    async fn confirm_power(&mut self, chat_id: i64, answer: Option<Command>) {
        let state = self.conversations.remove(&chat_id);
        let Some(command) = answer else {
            self.world
                .reply(chat_id, "D'accord, je reste allumé.", Vec::new())
                .await;
            return;
        };
        let confirmed = matches!(
            state,
            Some(Conversation::Confirming { command: asked, valid_until })
                if asked == command && self.world.now() <= valid_until
        );
        let Some(power) = command.power().filter(|_| confirmed) else {
            self.world
                .reply(
                    chat_id,
                    "Demande expirée, recommence la commande.",
                    Vec::new(),
                )
                .await;
            return;
        };
        self.world.reply(chat_id, power.answer, Vec::new()).await;
        tracing::info!(chat_id, mode = power.nabd_mode, "power asked");
        self.world
            .send_nabd(actions::shutdown_packet(power.nabd_mode))
            .await;
    }

    /// Keeps the message and asks which rabbit says it.
    async fn choose_recipient(&mut self, chat_id: i64, text: &str) {
        let text = text.trim();
        if text.is_empty() {
            self.conversations.insert(chat_id, Conversation::Writing);
            self.world
                .reply(chat_id, "Écris ton message (du texte) :", Vec::new())
                .await;
            return;
        }
        if text.chars().count() > MESSAGE_MAX_LENGTH {
            self.world
                .reply(
                    chat_id,
                    &format!("Message trop long ({MESSAGE_MAX_LENGTH} caractères au plus)."),
                    Vec::new(),
                )
                .await;
            return;
        }
        match self.world.voice_rabbits().await {
            Ok(rabbits) => {
                let valid_until = self.world.now() + commands::pending_validity();
                self.conversations.insert(
                    chat_id,
                    Conversation::ChoosingRecipient {
                        text: text.to_owned(),
                        valid_until,
                    },
                );
                self.world
                    .reply(
                        chat_id,
                        &format!("Qui doit dire « {text} » ?"),
                        commands::recipient_buttons(&rabbits),
                    )
                    .await;
            }
            Err(why) => self.world.reply(chat_id, &why, Vec::new()).await,
        }
    }

    /// Keeps the recipient and asks the tone of the message.
    async fn choose_tone(&mut self, chat_id: i64, recipient: Recipient) {
        let state = self.conversations.remove(&chat_id);
        let rabbit_ids = match recipient {
            Recipient::Cancel => return self.cancel_message(chat_id).await,
            Recipient::All => None,
            Recipient::Rabbit(id) => Some(vec![id]),
        };
        let now = self.world.now();
        let text = match state {
            Some(Conversation::ChoosingRecipient { text, valid_until }) if now <= valid_until => {
                text
            }
            _ => return self.message_expired(chat_id).await,
        };
        // The tone waits as long as the recipient did.
        self.conversations.insert(
            chat_id,
            Conversation::ChoosingTone {
                text,
                rabbit_ids,
                valid_until: now + commands::pending_validity(),
            },
        );
        self.world
            .reply(
                chat_id,
                "Sur quel ton ? Plus enjoué ou plus calme si le serveur de messages le permet ; sinon le message est dit normalement.",
                commands::tone_buttons(),
            )
            .await;
    }

    async fn send_voice_message(&mut self, chat_id: i64, tone: Option<Tone>) {
        let state = self.conversations.remove(&chat_id);
        let Some(tone) = tone else {
            return self.cancel_message(chat_id).await;
        };
        let now = self.world.now();
        let (text, rabbit_ids) = match state {
            Some(Conversation::ChoosingTone {
                text,
                rabbit_ids,
                valid_until,
            }) if now <= valid_until => (text, rabbit_ids),
            _ => return self.message_expired(chat_id).await,
        };
        let answer = match self.world.send_voice_message(&text, rabbit_ids, tone).await {
            Ok(()) => format!(
                "C'est envoyé{} ! Le serveur prépare la voix ; le lapin le dira à sa prochaine relève des messages. 📨",
                commands::tone_mention(tone)
            ),
            Err(why) => format!("Échec : {why}"),
        };
        self.world.reply(chat_id, &answer, Vec::new()).await;
    }

    async fn cancel_message(&mut self, chat_id: i64) {
        self.world
            .reply(chat_id, "Message annulé.", Vec::new())
            .await;
    }

    async fn message_expired(&mut self, chat_id: i64) {
        self.world
            .reply(
                chat_id,
                "Message expiré, renvoie-le avec /message.",
                Vec::new(),
            )
            .await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telegram::api::{CallbackQuery, Chat, Message};
    use jiff::SignedDuration;
    use serde_json::json;

    #[derive(Default)]
    struct FakeWorld {
        now: Timestamp,
        replies: Vec<String>,
        nabd: Vec<Value>,
        accounts: Vec<i64>,
        code: String,
        expires: Option<Timestamp>,
        sent: Vec<(String, Option<Vec<i64>>, Tone)>,
        overrides: Vec<bool>,
        weather_place: bool,
        weather_asked: usize,
        choreographies: Library,
        buttons: Vec<Buttons>,
        podcasts: Vec<(i32, String)>,
    }

    impl World for FakeWorld {
        fn now(&self) -> Timestamp {
            self.now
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
        async fn reply(&mut self, _chat_id: i64, text: &str, buttons: Buttons) {
            self.replies.push(text.to_owned());
            self.buttons.push(buttons);
        }
        async fn answer_callback(&mut self, _callback_id: &str) {}
        async fn send_nabd(&mut self, packet: Value) {
            self.nabd.push(packet);
        }
        async fn override_schedule(&mut self, asleep: bool) {
            self.overrides.push(asleep);
        }
        async fn say_weather(&mut self) -> Result<(), String> {
            if !self.weather_place {
                return Err("no place".to_owned());
            }
            self.weather_asked += 1;
            Ok(())
        }
        async fn is_paired(&mut self, chat_id: i64) -> bool {
            self.accounts.contains(&chat_id)
        }
        async fn pairing_code(&mut self) -> (String, Option<Timestamp>) {
            (self.code.clone(), self.expires)
        }
        async fn consume_pairing_code(&mut self, code: &str) -> bool {
            let pending = self.code == code;
            if pending {
                self.code.clear();
            }
            pending
        }
        async fn add_account(&mut self, chat_id: i64, _name: &str) {
            self.accounts.push(chat_id);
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
    }

    fn now() -> Timestamp {
        Timestamp::from_second(1_800_000_000).unwrap_or_default()
    }

    fn bot() -> Bot<FakeWorld> {
        Bot::new(FakeWorld {
            now: now(),
            ..FakeWorld::default()
        })
    }

    fn user(id: i64) -> User {
        User {
            id,
            first_name: Some("Léa".to_owned()),
            ..User::default()
        }
    }

    fn text(chat_id: i64, text: &str) -> Update {
        Update {
            update_id: 1,
            message: Some(Message {
                chat: Chat {
                    id: chat_id,
                    kind: "private".to_owned(),
                },
                from: Some(user(chat_id)),
                text: Some(text.to_owned()),
            }),
            callback_query: None,
        }
    }

    fn button(chat_id: i64, data: &str) -> Update {
        Update {
            update_id: 1,
            message: None,
            callback_query: Some(CallbackQuery {
                id: "q".to_owned(),
                from: user(chat_id),
                message: Some(Message {
                    chat: Chat {
                        id: chat_id,
                        kind: "private".to_owned(),
                    },
                    from: None,
                    text: None,
                }),
                data: Some(data.to_owned()),
            }),
        }
    }

    fn with_code(bot: &mut Bot<FakeWorld>) {
        bot.world.code = "K7PM-Q3XD".to_owned();
        bot.world.expires = Some(now() + SignedDuration::from_mins(5));
    }

    #[tokio::test]
    async fn pairing_consumes_the_code() {
        let mut bot = bot();
        with_code(&mut bot);
        bot.handle(&text(42, "/start K7PMQ3XD")).await;
        assert_eq!(bot.world.accounts, vec![42]);
        assert!(bot.world.code.is_empty());
    }

    #[tokio::test]
    async fn pairing_refused_in_a_group() {
        let mut bot = bot();
        with_code(&mut bot);
        let mut update = text(-100, "/start K7PMQ3XD");
        if let Some(message) = update.message.as_mut() {
            message.chat.kind = "group".to_owned();
            message.from = Some(user(7));
        }
        bot.handle(&update).await;
        assert!(bot.world.accounts.is_empty());
        assert!(bot.world.replies.is_empty());
    }

    #[tokio::test]
    async fn strangers_get_no_answer_without_pending_code() {
        let mut bot = bot();
        bot.handle(&text(42, "/start AAAA-BBBB")).await;
        bot.handle(&text(42, "/etat")).await;
        assert!(bot.world.replies.is_empty());
        assert!(bot.world.nabd.is_empty());
    }

    #[tokio::test]
    async fn failures_counted_per_conversation() {
        let mut bot = bot();
        with_code(&mut bot);
        for _ in 0..commands::PAIRING_MAX_FAILURES + 2 {
            bot.handle(&text(13, "/start AAAA-BBBB")).await;
        }
        assert_eq!(
            bot.world.replies.len(),
            commands::PAIRING_MAX_FAILURES as usize
        );
        // Another account can still pair: the code was not cancelled.
        bot.handle(&text(42, "/start K7PM-Q3XD")).await;
        assert_eq!(bot.world.accounts, vec![42]);
    }

    #[tokio::test]
    async fn sleep_and_wakeup_override_the_schedule() {
        let mut bot = bot();
        bot.world.accounts.push(42);
        bot.handle(&text(42, "/dormir")).await;
        bot.handle(&text(42, "/reveiller")).await;
        assert_eq!(bot.world.overrides, vec![true, false]);
        assert_eq!(
            bot.world.nabd,
            vec![json!({"type": "sleep"}), json!({"type": "wakeup"})]
        );
    }

    #[tokio::test]
    async fn stale_shutdown_button_is_ignored() {
        let mut bot = bot();
        bot.world.accounts.push(42);
        bot.handle(&button(42, "confirm:eteindre")).await;
        assert!(bot.world.nabd.is_empty());
    }

    #[tokio::test]
    async fn expired_confirmation_is_ignored() {
        let mut bot = bot();
        bot.world.accounts.push(42);
        bot.handle(&text(42, "/eteindre")).await;
        bot.world.now = now() + SignedDuration::from_mins(3);
        bot.handle(&button(42, "confirm:eteindre")).await;
        assert!(bot.world.nabd.is_empty());
    }

    #[tokio::test]
    async fn confirmed_reboot() {
        let mut bot = bot();
        bot.world.accounts.push(42);
        bot.handle(&text(42, "/redemarrer")).await;
        bot.handle(&button(42, "confirm:redemarrer")).await;
        assert_eq!(
            bot.world.nabd,
            vec![json!({"type": "shutdown", "mode": "reboot"})]
        );
    }

    #[tokio::test]
    async fn yes_to_another_question_is_ignored() {
        let mut bot = bot();
        bot.world.accounts.push(42);
        bot.handle(&text(42, "/redemarrer")).await;
        bot.handle(&button(42, "confirm:eteindre")).await;
        assert!(bot.world.nabd.is_empty());
    }

    #[tokio::test]
    async fn message_then_recipient() {
        let mut bot = bot();
        bot.world.accounts.push(42);
        bot.handle(&text(42, "/message\nBonjour mamie")).await;
        bot.handle(&button(42, "to:2")).await;
        // Nothing is sent before the tone is chosen.
        assert!(bot.world.sent.is_empty());
        bot.handle(&button(42, "tone:normal")).await;
        assert_eq!(
            bot.world.sent,
            vec![("Bonjour mamie".to_owned(), Some(vec![2]), Tone::Normal)]
        );
        // The normal tone is not mentioned.
        assert!(
            bot.world
                .replies
                .last()
                .is_some_and(|reply| reply.starts_with("C'est envoyé !"))
        );
    }

    #[tokio::test]
    async fn writing_mode_waits_for_text() {
        let mut bot = bot();
        bot.world.accounts.push(42);
        bot.handle(&text(42, "/message")).await;
        bot.handle(&text(42, "")).await; // a sticker: no text
        bot.handle(&text(42, "Coucou")).await;
        bot.handle(&button(42, "to:all")).await;
        bot.handle(&button(42, "tone:calme")).await;
        assert_eq!(
            bot.world.sent,
            vec![("Coucou".to_owned(), None, Tone::Calme)]
        );
    }

    #[tokio::test]
    async fn expired_recipient_choice() {
        let mut bot = bot();
        bot.world.accounts.push(42);
        bot.handle(&text(42, "/message Coucou")).await;
        bot.world.now = now() + SignedDuration::from_mins(11);
        bot.handle(&button(42, "to:2")).await;
        bot.handle(&button(42, "tone:normal")).await;
        assert!(bot.world.sent.is_empty());
    }

    /// `/message Coucou`, recipient 2, then this tone button.
    async fn sent_with(data: &str) -> Bot<FakeWorld> {
        let mut bot = bot();
        bot.world.accounts.push(42);
        bot.handle(&text(42, "/message Coucou")).await;
        bot.handle(&button(42, "to:2")).await;
        bot.handle(&button(42, data)).await;
        bot
    }

    #[tokio::test]
    async fn every_tone_reaches_the_server() {
        for (data, tone, mention) in [
            ("tone:normal", Tone::Normal, "C'est envoyé !"),
            ("tone:enjoue", Tone::Enjoue, "C'est envoyé (ton enjoué) !"),
            ("tone:calme", Tone::Calme, "C'est envoyé (ton calme) !"),
        ] {
            let bot = sent_with(data).await;
            assert_eq!(
                bot.world.sent,
                vec![("Coucou".to_owned(), Some(vec![2]), tone)],
                "{data}"
            );
            assert!(
                bot.world
                    .replies
                    .last()
                    .is_some_and(|reply| reply.starts_with(mention)),
                "{:?}",
                bot.world.replies
            );
        }
    }

    #[test]
    fn default_tone_is_normal() {
        assert_eq!(Tone::default(), Tone::Normal);
    }

    #[tokio::test]
    async fn cancelled_at_the_tone() {
        let bot = sent_with("tone:cancel").await;
        assert!(bot.world.sent.is_empty());
        assert_eq!(
            bot.world.replies.last().map(String::as_str),
            Some("Message annulé.")
        );
    }

    #[tokio::test]
    async fn stale_tone_button_is_ignored() {
        let mut bot = bot();
        bot.world.accounts.push(42);
        // No message pending.
        bot.handle(&button(42, "tone:enjoue")).await;
        // A message waiting for its recipient, not for its tone.
        bot.handle(&text(42, "/message Coucou")).await;
        bot.handle(&button(42, "tone:enjoue")).await;
        // Pressed twice: the second press finds nothing.
        let mut twice = sent_with("tone:calme").await;
        twice.handle(&button(42, "tone:calme")).await;
        assert!(bot.world.sent.is_empty());
        assert_eq!(twice.world.sent.len(), 1);
        assert!(
            bot.world
                .replies
                .last()
                .is_some_and(|reply| reply.starts_with("Message expiré"))
        );
    }

    #[tokio::test]
    async fn expired_tone_choice() {
        let mut bot = bot();
        bot.world.accounts.push(42);
        bot.handle(&text(42, "/message Coucou")).await;
        bot.handle(&button(42, "to:2")).await;
        bot.world.now = now() + SignedDuration::from_mins(11);
        bot.handle(&button(42, "tone:enjoue")).await;
        assert!(bot.world.sent.is_empty());
    }

    #[tokio::test]
    async fn tone_waits_ten_minutes_after_the_recipient() {
        let mut bot = bot();
        bot.world.accounts.push(42);
        bot.handle(&text(42, "/message Coucou")).await;
        bot.world.now = now() + SignedDuration::from_mins(9);
        bot.handle(&button(42, "to:2")).await;
        bot.world.now = now() + SignedDuration::from_mins(18);
        bot.handle(&button(42, "tone:enjoue")).await;
        assert_eq!(bot.world.sent.len(), 1);
    }

    #[tokio::test]
    async fn too_long_message_is_refused() {
        let mut bot = bot();
        bot.world.accounts.push(42);
        let long = "x".repeat(MESSAGE_MAX_LENGTH + 1);
        bot.handle(&text(42, &format!("/message {long}"))).await;
        bot.handle(&button(42, "to:all")).await;
        bot.handle(&button(42, "tone:normal")).await;
        assert!(bot.world.sent.is_empty());
    }

    #[tokio::test]
    async fn taichi_and_mood_go_to_nabd() {
        let mut bot = bot();
        bot.world.accounts.push(42);
        bot.handle(&button(42, "cmd:taichi")).await;
        bot.handle(&text(42, "/humeur")).await;
        assert_eq!(bot.world.nabd[0]["type"], "command");
        assert_eq!(bot.world.nabd[1]["type"], "message");
    }

    #[tokio::test]
    async fn weather_said_or_why_not() {
        let mut bot = bot();
        bot.world.accounts.push(42);
        bot.handle(&text(42, "/meteo")).await;
        assert_eq!(bot.world.weather_asked, 0);
        assert_eq!(
            bot.world.replies.last().map(String::as_str),
            Some("no place")
        );
        bot.world.weather_place = true;
        bot.handle(&button(42, "cmd:meteo")).await;
        assert_eq!(bot.world.weather_asked, 1);
        assert!(
            bot.world
                .replies
                .last()
                .is_some_and(|reply| reply.contains("météo d'aujourd'hui"))
        );
    }

    #[test]
    fn weather_command_in_menu_and_help() {
        assert_eq!(Command::from_name("meteo"), Some(Command::Weather));
        assert!(commands::help("Nabz").contains("/meteo"));
    }

    /// pynab #22: /podcast offers the podcasts with an episode, a button
    /// plays one.
    #[tokio::test]
    async fn podcasts() {
        let mut bot = bot();
        bot.world.accounts.push(42);
        bot.handle(&text(42, "/podcast")).await;
        assert!(bot.world.replies[0].starts_with("Aucun épisode"));
        bot.world.podcasts = vec![(3, "Les histoires de Pompon".to_owned())];
        bot.handle(&text(42, "/podcast")).await;
        assert_eq!(bot.world.replies[1], "Quel podcast ?");
        assert_eq!(
            bot.world.buttons[1],
            vec![vec![(
                "Les histoires de Pompon".to_owned(),
                "pod:3".to_owned()
            )]]
        );
        bot.handle(&button(42, "pod:3")).await;
        assert_eq!(bot.world.replies[2], "C'est parti ! 🎧");
        assert_eq!(
            bot.world.nabd[0]["sequence"][0]["audio"][0],
            "nabpodcastd/episodes/3.mp3"
        );
        bot.handle(&button(42, "pod:4")).await;
        assert_eq!(bot.world.replies[3], "Ce podcast n'a plus d'épisode.");
        bot.handle(&button(42, "pod:x")).await;
        assert_eq!(bot.world.replies.len(), 4);
        assert!(commands::help("Nabz").contains("/podcast"));
    }

    #[tokio::test]
    async fn dance_and_taichi_with_saved_choreographies() -> anyhow::Result<()> {
        let mut bot = bot();
        bot.world.accounts.push(42);
        // Nothing saved.
        bot.handle(&text(42, "/danse")).await;
        assert!(bot.world.replies[0].starts_with("Aucune chorégraphie"));

        let directory = tempfile::tempdir()?;
        let folder = directory.path().join(nabchor::LIBRARY);
        std::fs::create_dir_all(folder.join("boucle"))?;
        std::fs::create_dir_all(directory.path().join("nabchor/etat"))?;
        std::fs::write(folder.join("fete.chor"), [0, 1, 10, 1, 0])?;
        std::fs::write(folder.join("boucle/fete.chor"), [0, 1, 10, 1, 0])?;
        let model =
            r#"{"title": "Fête", "choreography": {"tempo_ms": 100, "steps": [{"ticks": 1}]}}"#;
        std::fs::write(folder.join("fete.json"), model)?;
        std::fs::write(
            directory.path().join(nabchor::USAGES),
            r#"{"usages": {"taichi": "fete", "surprise": "fete"}}"#,
        )?;
        bot.world.choreographies = Library::at(directory.path());
        bot.handle(&text(42, "/danse")).await;
        assert_eq!(bot.world.replies[1], "Quelle chorégraphie ?");
        assert_eq!(
            bot.world.buttons[1],
            vec![vec![("Fête".to_owned(), "chor:fete".to_owned())]]
        );
        bot.handle(&button(42, "chor:fete")).await;
        assert_eq!(bot.world.replies[2], "En piste ! 💃");
        assert_eq!(
            bot.world.nabd[0]["sequence"][0]["choreography"],
            "nabchor/fete.chor"
        );
        // Deleted since the buttons were shown; a name that is not one.
        bot.handle(&button(42, "chor:partie")).await;
        assert_eq!(bot.world.replies[3], "Cette chorégraphie n'existe plus.");
        bot.handle(&button(42, "chor:../x")).await;
        assert_eq!(bot.world.replies.len(), 4);
        // The tai chi chosen in the page.
        bot.handle(&text(42, "/taichi")).await;
        assert_eq!(
            bot.world.nabd[1]["sequence"][0]["choreography"],
            "nabchor/fete.chor"
        );
        // The moods too.
        bot.handle(&text(42, "/humeur")).await;
        assert_eq!(
            bot.world.nabd[2]["body"][0]["choreography"],
            "nabchor/boucle/fete.chor"
        );
        assert!(commands::help("Nabz").contains("/danse"));
        Ok(())
    }
}
