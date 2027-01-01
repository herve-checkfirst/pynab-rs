//! Logic of the bot: who may talk to it, pairing; the commands themselves
//! are the desk's (`crate::commands`), shown here with buttons.
//!
//! Everything outside goes through two traits: `Telegram` (Telegram and
//! the accounts of the bot: the real one in `real.rs`, a fake one in the
//! tests below) and `commands::World` (the rabbit: PostgreSQL, nabd, the
//! message server, the clock).

use std::collections::HashMap;

use jiff::Timestamp;

use super::api::{Buttons, Update, User};
use super::commands::{self, Callback};
use crate::commands::desk::Input;
use crate::commands::world::Later;
use crate::commands::{Channel, Command, Desk, Parsed, Reply, World};
use crate::scheduled::Warning;

/// Telegram and the accounts of the rabbit, as seen by the bot.
#[allow(async_fn_in_trait)] // used with static dispatch only
pub trait Telegram {
    /// Whether it was sent (an error is logged).
    async fn reply(&mut self, chat_id: i64, text: &str, buttons: Buttons) -> bool;
    /// Stops the spinner of a pressed button (errors ignored: an old button).
    async fn answer_callback(&mut self, callback_id: &str);
    async fn is_paired(&mut self, chat_id: i64) -> bool;
    /// Pending pairing code and its expiry ("" if none).
    async fn pairing_code(&mut self) -> (String, Option<Timestamp>);
    /// Consumes the code if it is still the pending one; true if it was.
    async fn consume_pairing_code(&mut self, code: &str) -> bool;
    async fn add_account(&mut self, chat_id: i64, name: &str);
}

pub struct Bot<T: Telegram, W: World> {
    pub telegram: T,
    pub world: W,
    /// The commands, by chat (one level: every account paired may do all,
    /// the remote help too).
    desk: Desk<i64>,
    /// Wrong codes per conversation, for the code below.
    pairing_failures: HashMap<i64, u32>,
    pairing_code: String,
}

impl<T: Telegram, W: World> Bot<T, W> {
    pub fn new(telegram: T, world: W) -> Self {
        Self {
            telegram,
            world,
            desk: Desk::new(Channel::Telegram),
            pairing_failures: HashMap::new(),
            pairing_code: String::new(),
        }
    }

    pub async fn handle(&mut self, update: &Update) {
        let (message, sender, data, text) = if let Some(query) = &update.callback_query {
            self.telegram.answer_callback(&query.id).await;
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
        if !self.telegram.is_paired(chat.id).await {
            if let Some(text) = text {
                self.pair(chat.id, text, sender).await;
            }
            return;
        }
        let reply = if let Some(data) = data {
            let Some(action) = Callback::parse(data) else {
                return;
            };
            self.desk
                .handle(&mut self.world, &chat.id, true, Input::Action(&action))
                .await
        } else if let Some(text) = text {
            self.desk
                .handle(&mut self.world, &chat.id, true, Input::Text(text))
                .await
        } else {
            None
        };
        if let Some(reply) = reply {
            self.send(chat.id, &reply).await;
        }
    }

    /// Sends the warning of a message whose voice is not ready the day
    /// before (`scheduled::warnings_due`) to its account, if still paired:
    /// whether it is done (sent, or nobody to send it to); not sent, it is
    /// tried again later.
    pub async fn warn(&mut self, warning: &Warning) -> bool {
        let text = crate::commands::warning(&warning.message, &self.world.zone());
        let id = warning.message.id;
        match self.reply_if_paired(&warning.asked_by, &text).await {
            None => {
                tracing::debug!(id, "warning: account removed");
                true
            }
            Some(true) => {
                tracing::info!(id, "warning sent");
                true
            }
            Some(false) => {
                tracing::info!(id, "warning not sent, tried again later");
                false
            }
        }
    }

    /// Writes an answer that came later (`/journal`) to the account that
    /// asked, if it is still paired.
    pub async fn send_later(&mut self, later: &Later) {
        if self
            .reply_if_paired(&later.asked_by, &later.text)
            .await
            .is_none()
        {
            tracing::debug!("an answer written later: account removed");
        }
    }

    /// Writes `text` to the account of `asked_by` (as the channel gives
    /// it), without buttons: whether Telegram took it; None: no such
    /// account paired (removed since, or not of Telegram).
    async fn reply_if_paired(&mut self, asked_by: &str, text: &str) -> Option<bool> {
        let chat_id = Channel::telegram_chat(asked_by)?;
        if !self.telegram.is_paired(chat_id).await {
            return None;
        }
        Some(self.telegram.reply(chat_id, text, Vec::new()).await)
    }

    async fn send(&mut self, chat_id: i64, reply: &Reply) {
        let buttons = commands::buttons(&reply.choices);
        self.telegram.reply(chat_id, &reply.text, buttons).await;
    }

    /// `/start CODE` from an unknown account: pair it if the code is good.
    async fn pair(&mut self, chat_id: i64, text: &str, sender: &User) {
        let Parsed::Command(Command::Start, code) = crate::commands::parse(text) else {
            return; // strangers get no answer
        };
        let (pending, expires) = self.telegram.pairing_code().await;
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
            self.telegram
                .reply(chat_id, "Code inconnu ou expiré.", Vec::new())
                .await;
            return;
        }
        // One account per code: consumed only if still the pending one.
        if !self.telegram.consume_pairing_code(&pending).await {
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
        self.telegram.add_account(chat_id, &name).await;
        tracing::info!(chat_id, "paired");
        let help = crate::commands::help(Channel::Telegram, &self.world.rabbit_name().await, true);
        self.telegram
            .reply(
                chat_id,
                &format!("C'est noté, je t'obéis maintenant ! 🐰\n\n{help}"),
                commands::menu_buttons(),
            )
            .await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::choreographies::Library;
    use crate::commands::CONFIRM_VALIDITY;
    use crate::commands::desk::PRESS_YES;
    use crate::commands::desk::tests::{FakeRabbit, fip, start};
    use crate::commands::remote::{Request, Unit};
    use crate::commands::world::JOURNAL_TOO_SOON;
    use crate::telegram::api::{CallbackQuery, Chat, Message};
    use jiff::SignedDuration;
    use nabvoices::MAX_TEXT;
    use nabvoices::Tone;
    use serde_json::json;

    /// Telegram and its accounts.
    #[derive(Default)]
    struct FakeTelegram {
        replies: Vec<String>,
        buttons: Vec<Buttons>,
        accounts: Vec<i64>,
        code: String,
        expires: Option<Timestamp>,
        /// Telegram does not answer: nothing is sent.
        unreachable: bool,
    }

    impl Telegram for FakeTelegram {
        async fn reply(&mut self, _chat_id: i64, text: &str, buttons: Buttons) -> bool {
            if self.unreachable {
                return false;
            }
            self.replies.push(text.to_owned());
            self.buttons.push(buttons);
            true
        }
        async fn answer_callback(&mut self, _callback_id: &str) {}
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
    }

    fn now() -> Timestamp {
        start()
    }

    fn bot() -> Bot<FakeTelegram, FakeRabbit> {
        Bot::new(
            FakeTelegram::default(),
            FakeRabbit {
                now: now(),
                ..FakeRabbit::default()
            },
        )
    }

    /// A bot with the account 42 paired.
    fn paired() -> Bot<FakeTelegram, FakeRabbit> {
        let mut bot = bot();
        bot.telegram.accounts.push(42);
        bot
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

    fn with_code(bot: &mut Bot<FakeTelegram, FakeRabbit>) {
        bot.telegram.code = "K7PM-Q3XD".to_owned();
        bot.telegram.expires = Some(now() + SignedDuration::from_mins(5));
    }

    #[tokio::test]
    async fn pairing_consumes_the_code() {
        let mut bot = bot();
        with_code(&mut bot);
        bot.handle(&text(42, "/start K7PMQ3XD")).await;
        assert_eq!(bot.telegram.accounts, vec![42]);
        assert!(bot.telegram.code.is_empty());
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
        assert!(bot.telegram.accounts.is_empty());
        assert!(bot.telegram.replies.is_empty());
    }

    #[tokio::test]
    async fn strangers_get_no_answer_without_pending_code() {
        let mut bot = bot();
        bot.handle(&text(42, "/start AAAA-BBBB")).await;
        bot.handle(&text(42, "/etat")).await;
        assert!(bot.telegram.replies.is_empty());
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
            bot.telegram.replies.len(),
            commands::PAIRING_MAX_FAILURES as usize
        );
        // Another account can still pair: the code was not cancelled.
        bot.handle(&text(42, "/start K7PM-Q3XD")).await;
        assert_eq!(bot.telegram.accounts, vec![42]);
    }

    #[tokio::test]
    async fn sleep_and_wakeup_override_the_schedule() {
        let mut bot = paired();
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
        let mut bot = paired();
        bot.handle(&button(42, "confirm:eteindre")).await;
        assert!(bot.world.nabd.is_empty());
    }

    #[tokio::test]
    async fn expired_confirmation_is_ignored() {
        let mut bot = paired();
        bot.handle(&text(42, "/eteindre")).await;
        bot.world.now = now() + SignedDuration::from_mins(3);
        bot.handle(&button(42, "confirm:eteindre")).await;
        assert!(bot.world.nabd.is_empty());
    }

    #[tokio::test]
    async fn confirmed_reboot() {
        let mut bot = paired();
        bot.handle(&text(42, "/redemarrer")).await;
        bot.handle(&button(42, "confirm:redemarrer")).await;
        assert_eq!(
            bot.world.nabd,
            vec![json!({"type": "shutdown", "mode": "reboot"})]
        );
    }

    #[tokio::test]
    async fn yes_to_another_question_is_ignored() {
        let mut bot = paired();
        bot.handle(&text(42, "/redemarrer")).await;
        bot.handle(&button(42, "confirm:eteindre")).await;
        assert!(bot.world.nabd.is_empty());
    }

    #[tokio::test]
    async fn message_then_recipient() {
        let mut bot = paired();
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
            bot.telegram
                .replies
                .last()
                .is_some_and(|reply| reply.starts_with("C'est envoyé !"))
        );
    }

    #[tokio::test]
    async fn writing_mode_waits_for_text() {
        let mut bot = paired();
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
        let mut bot = paired();
        bot.handle(&text(42, "/message Coucou")).await;
        bot.world.now = now() + SignedDuration::from_mins(11);
        bot.handle(&button(42, "to:2")).await;
        bot.handle(&button(42, "tone:normal")).await;
        assert!(bot.world.sent.is_empty());
    }

    /// `/message Coucou`, recipient 2, then this tone button.
    async fn sent_with(data: &str) -> Bot<FakeTelegram, FakeRabbit> {
        let mut bot = paired();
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
                bot.telegram
                    .replies
                    .last()
                    .is_some_and(|reply| reply.starts_with(mention)),
                "{:?}",
                bot.telegram.replies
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
            bot.telegram.replies.last().map(String::as_str),
            Some("Message annulé.")
        );
    }

    #[tokio::test]
    async fn stale_tone_button_is_ignored() {
        let mut bot = paired();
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
            bot.telegram
                .replies
                .last()
                .is_some_and(|reply| reply.starts_with("Message expiré"))
        );
    }

    #[tokio::test]
    async fn expired_tone_choice() {
        let mut bot = paired();
        bot.handle(&text(42, "/message Coucou")).await;
        bot.handle(&button(42, "to:2")).await;
        bot.world.now = now() + SignedDuration::from_mins(11);
        bot.handle(&button(42, "tone:enjoue")).await;
        assert!(bot.world.sent.is_empty());
    }

    #[tokio::test]
    async fn tone_waits_ten_minutes_after_the_recipient() {
        let mut bot = paired();
        bot.handle(&text(42, "/message Coucou")).await;
        bot.world.now = now() + SignedDuration::from_mins(9);
        bot.handle(&button(42, "to:2")).await;
        bot.world.now = now() + SignedDuration::from_mins(18);
        bot.handle(&button(42, "tone:enjoue")).await;
        assert_eq!(bot.world.sent.len(), 1);
    }

    #[tokio::test]
    async fn too_long_message_is_refused() {
        let mut bot = paired();
        let long = "x".repeat(MAX_TEXT + 1);
        bot.handle(&text(42, &format!("/message {long}"))).await;
        bot.handle(&button(42, "to:all")).await;
        bot.handle(&button(42, "tone:normal")).await;
        assert!(bot.world.sent.is_empty());
    }

    #[tokio::test]
    async fn taichi_and_mood_go_to_nabd() {
        let mut bot = paired();
        bot.handle(&button(42, "cmd:taichi")).await;
        bot.handle(&text(42, "/humeur")).await;
        assert_eq!(bot.world.nabd[0]["type"], "command");
        assert_eq!(bot.world.nabd[1]["type"], "message");
    }

    /// `/recaler`, typed or from the menu: the search of the ears, and
    /// its answer; asleep, refused at once, as `/taichi`.
    #[tokio::test]
    async fn ears_home_typed_or_from_the_menu() {
        let mut bot = paired();
        bot.handle(&text(42, "/recaler")).await;
        bot.handle(&button(42, "cmd:recaler")).await;
        assert_eq!(bot.world.ears_homed, 2);
        assert_eq!(
            bot.telegram.replies.last().map(String::as_str),
            Some(crate::commands::desk::EARS_HOMING)
        );
        bot.world.asleep = true;
        bot.handle(&text(42, "/recaler")).await;
        assert_eq!(bot.world.ears_homed, 2);
        assert_eq!(
            bot.telegram.replies.last().map(String::as_str),
            Some(crate::commands::world::ASLEEP)
        );
    }

    #[tokio::test]
    async fn weather_said_or_why_not() {
        let mut bot = paired();
        bot.handle(&text(42, "/meteo")).await;
        assert_eq!(bot.world.weather_said, 0);
        assert_eq!(
            bot.telegram.replies.last().map(String::as_str),
            Some("no place")
        );
        bot.world.weather_place = true;
        bot.handle(&button(42, "cmd:meteo")).await;
        assert_eq!(bot.world.weather_said, 1);
        assert!(
            bot.telegram
                .replies
                .last()
                .is_some_and(|reply| reply.contains("météo d'aujourd'hui"))
        );
    }

    /// `/meteo Moscou dimanche`: the answer written, the rabbit not asked
    /// to say today's weather.
    #[tokio::test]
    async fn weather_of_elsewhere_written() {
        let mut bot = paired();
        bot.handle(&text(42, "/meteo Moscou dimanche")).await;
        assert_eq!(bot.world.weathers, ["Moscou dimanche"]);
        assert_eq!(bot.world.weather_said, 0);
        assert_eq!(
            bot.telegram.replies.last().map(String::as_str),
            Some("La météo de « Moscou dimanche ».")
        );
    }

    fn help() -> String {
        crate::commands::help(Channel::Telegram, "Nabz", true)
    }

    #[test]
    fn weather_command_in_menu_and_help() {
        assert_eq!(Command::from_name("meteo"), Some(Command::Weather));
        assert!(help().contains("/meteo"));
    }

    /// pynab #22: /podcast offers the podcasts with an episode, a button
    /// plays one.
    #[tokio::test]
    async fn podcasts() {
        let mut bot = paired();
        bot.handle(&text(42, "/podcast")).await;
        assert!(bot.telegram.replies[0].starts_with("Aucun épisode"));
        bot.world.podcasts = vec![(3, "Les histoires de Pompon".to_owned())];
        bot.handle(&text(42, "/podcast")).await;
        assert_eq!(bot.telegram.replies[1], "Quel podcast ?");
        assert_eq!(
            bot.telegram.buttons[1],
            vec![vec![(
                "Les histoires de Pompon".to_owned(),
                "pod:3".to_owned()
            )]]
        );
        bot.handle(&button(42, "pod:3")).await;
        assert_eq!(bot.telegram.replies[2], "C'est parti ! 🎧");
        assert_eq!(
            bot.world.nabd[0]["sequence"][0]["audio"][0],
            "nabpodcastd/episodes/3.mp3"
        );
        bot.handle(&button(42, "pod:4")).await;
        assert_eq!(bot.telegram.replies[3], "Ce podcast n'a plus d'épisode.");
        bot.handle(&button(42, "pod:x")).await;
        assert_eq!(bot.telegram.replies.len(), 4);
        assert!(help().contains("/podcast"));
    }

    /// /radio offers the radios of the list, a button plays one; an
    /// argument plays one at once.
    #[tokio::test]
    async fn radios() {
        let mut bot = paired();
        bot.handle(&text(42, "/radio")).await;
        assert!(bot.telegram.replies[0].starts_with("Aucune radio"));
        bot.world.radios = vec![fip()];
        bot.handle(&button(42, "cmd:radio")).await;
        assert_eq!(bot.telegram.replies[1], "Quelle radio ?");
        assert_eq!(
            bot.telegram.buttons[1],
            vec![vec![("fip-midfi".to_owned(), "radio:2".to_owned())]]
        );
        bot.handle(&button(42, "radio:2")).await;
        assert_eq!(bot.telegram.replies[2], "Le lapin lance la radio… 📻");
        // Whether it plays is written later, for the person who asked.
        assert_eq!(bot.world.radios_for, ["telegram:42"]);
        assert_eq!(
            bot.world.nabd[0]["body"][0]["audio"][0],
            "http://radio.example/fip-midfi.mp3"
        );
        bot.handle(&text(42, "/radio 1")).await;
        assert_eq!(bot.world.nabd.len(), 2);
        bot.handle(&button(42, "radio:9")).await;
        assert_eq!(bot.telegram.replies[4], "Cette radio n'existe plus.");
        assert!(help().contains("/radio"));
        // Asleep: refused at once, by the command, its argument or a
        // button shown before; nothing sent to nabd.
        bot.world.asleep = true;
        for update in [
            text(42, "/radio"),
            text(42, "/radio fip"),
            button(42, "radio:2"),
        ] {
            bot.handle(&update).await;
            assert_eq!(
                bot.telegram.replies.last().map(String::as_str),
                Some(crate::commands::world::ASLEEP)
            );
        }
        assert_eq!(bot.world.nabd.len(), 2);
    }

    /// The ears are the warren's (Nostr): on Telegram, /oreilles is a text,
    /// as in 1.6.
    #[tokio::test]
    async fn ears_not_offered_on_telegram() {
        let mut bot = paired();
        bot.handle(&text(42, "/oreilles 4 12")).await;
        assert!(bot.telegram.replies[0].starts_with("Je suis Nabz"));
        assert!(bot.world.nabd.is_empty());
        bot.handle(&button(42, "cmd:oreilles")).await;
        assert_eq!(bot.telegram.replies.len(), 1);
    }

    #[tokio::test]
    async fn song_asked_for_the_chat() {
        let mut bot = paired();
        bot.handle(&text(42, "/morceau")).await;
        bot.handle(&button(42, "cmd:morceau")).await;
        assert_eq!(bot.world.songs, ["telegram:42", "telegram:42"]);
        assert!(bot.telegram.replies[0].starts_with("J'écoute pendant 10 secondes"));
    }

    #[tokio::test]
    async fn dance_and_taichi_with_saved_choreographies() -> anyhow::Result<()> {
        let mut bot = paired();
        // Nothing saved.
        bot.handle(&text(42, "/danse")).await;
        assert!(bot.telegram.replies[0].starts_with("Aucune chorégraphie"));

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
        assert_eq!(bot.telegram.replies[1], "Quelle chorégraphie ?");
        assert_eq!(
            bot.telegram.buttons[1],
            vec![vec![("Fête".to_owned(), "chor:fete".to_owned())]]
        );
        bot.handle(&button(42, "chor:fete")).await;
        assert_eq!(bot.telegram.replies[2], "En piste ! 💃");
        assert_eq!(
            bot.world.nabd[0]["sequence"][0]["choreography"],
            "nabchor/fete.chor"
        );
        // Deleted since the buttons were shown; a name that is not one.
        bot.handle(&button(42, "chor:partie")).await;
        assert_eq!(bot.telegram.replies[3], "Cette chorégraphie n'existe plus.");
        bot.handle(&button(42, "chor:../x")).await;
        assert_eq!(bot.telegram.replies.len(), 4);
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
        assert!(help().contains("/danse"));
        Ok(())
    }

    /// `/programmer` with the tone by its button, `/programmes` with a
    /// button « Annuler 1 », pressed.
    #[tokio::test]
    async fn schedule_and_cancel_by_buttons() {
        let mut bot = paired();
        bot.handle(&text(42, "/programmer demain 9h Coucou")).await;
        assert!(bot.world.scheduled.is_empty(), "nothing before the tone");
        bot.handle(&button(42, "tone:calme")).await;
        assert!(
            bot.telegram.replies.last().is_some_and(|reply| reply
                .starts_with("C'est noté (ton calme) : je le dirai samedi 16 janvier, 09:00")),
            "{:?}",
            bot.telegram.replies.last()
        );
        assert_eq!(bot.world.scheduled.len(), 1);
        assert_eq!(bot.world.scheduled[0].0, "telegram:42");
        bot.handle(&text(42, "/programmes")).await;
        assert!(bot.telegram.replies.last().is_some_and(|reply| {
            reply.starts_with(
                "Tes messages programmés :\n1. samedi 16 janvier, 09:00 : « Coucou » (ton calme)",
            ) && !reply.contains("Réponds")
        }));
        let id = bot.world.scheduled[0].1.id;
        assert_eq!(
            bot.telegram.buttons.last(),
            Some(&vec![vec![(
                "Annuler 1".to_owned(),
                format!("unsched:{id}")
            )]])
        );
        bot.handle(&button(42, &format!("unsched:{id}"))).await;
        assert!(bot.world.scheduled.is_empty());
        // An old button: nothing more to cancel.
        bot.handle(&button(42, &format!("unsched:{id}"))).await;
        assert_eq!(
            bot.telegram.replies.last().map(String::as_str),
            Some("Ce message n'est plus programmé (déjà dit ou annulé).")
        );
    }

    fn warning_for(asked_by: &str) -> Warning {
        Warning {
            asked_by: asked_by.to_owned(),
            message: crate::scheduled::Scheduled {
                id: 3,
                text: "Coucou".to_owned(),
                tone: Tone::Normal,
                at: now() + SignedDuration::from_hours(20),
                said: false,
                as_ready: false,
            },
        }
    }

    /// The last answer of the bot, and its buttons.
    fn last(bot: &Bot<FakeTelegram, FakeRabbit>) -> (String, Buttons) {
        (
            bot.telegram.replies.last().cloned().unwrap_or_default(),
            bot.telegram.buttons.last().cloned().unwrap_or_default(),
        )
    }

    fn buttons_data(buttons: &Buttons) -> Vec<String> {
        buttons
            .iter()
            .flatten()
            .map(|(_, data)| data.clone())
            .collect()
    }

    /// 1.20.0: the remote help on Telegram, as on Nostr: refused while the
    /// switch is off, even by its buttons; never to an account not paired.
    #[tokio::test]
    async fn remote_help_refused_switch_off_or_not_paired() {
        let mut bot = paired();
        for command in ["/mettreajour", "/relancer", "/relancer 2", "/journal"] {
            bot.handle(&text(42, command)).await;
            assert_eq!(last(&bot).0, crate::commands::REMOTE_HELP_OFF, "{command}");
        }
        // The buttons too, a service of an old list among them: no question.
        for data in [
            "cmd:mettreajour",
            "cmd:relancer",
            "cmd:journal",
            "restart:nabz",
        ] {
            bot.handle(&button(42, data)).await;
            assert_eq!(
                last(&bot),
                (crate::commands::REMOTE_HELP_OFF.to_owned(), Vec::new()),
                "{data}"
            );
        }
        // A list shown while on, the switch off before a service is chosen.
        bot.world.remote_help_on = true;
        bot.handle(&text(42, "/relancer")).await;
        bot.world.remote_help_on = false;
        bot.handle(&button(42, "restart:nabd-rs")).await;
        assert_eq!(last(&bot).0, crate::commands::REMOTE_HELP_OFF);
        bot.handle(&button(42, "confirm:relancer:nabd-rs")).await;
        assert_eq!(last(&bot).0, "Demande expirée, recommence la commande.");
        assert!(bot.world.remote_helps.is_empty());
        // The right of Telegram, as `/redemarrer`: an account paired. A
        // stranger gets no answer, the switch on or not.
        bot.world.remote_help_on = true;
        let answered = bot.telegram.replies.len();
        for command in ["/mettreajour", "/relancer 2", "/journal"] {
            bot.handle(&text(7, command)).await;
        }
        bot.handle(&button(7, "confirm:mettreajour")).await;
        bot.handle(&button(7, "restart:nabz")).await;
        assert_eq!(bot.telegram.replies.len(), answered);
        assert!(bot.world.remote_helps.is_empty());
        // The help and the menu speak of it.
        bot.handle(&text(42, "/aide")).await;
        assert!(last(&bot).0.contains("/mettreajour, /relancer, /journal"));
    }

    #[tokio::test]
    async fn remote_upgrade_confirmed_by_its_button() {
        let mut bot = paired();
        bot.world.remote_help_on = true;
        bot.handle(&text(42, "/mettreajour")).await;
        let (question, buttons) = last(&bot);
        assert!(
            question.starts_with("Vraiment mettre à jour le lapin ?"),
            "{question}"
        );
        assert_eq!(
            buttons,
            vec![vec![
                (
                    "Oui, mettre à jour".to_owned(),
                    "confirm:mettreajour".to_owned()
                ),
                ("Non".to_owned(), "confirm:cancel".to_owned()),
            ]]
        );
        // No.
        bot.handle(&button(42, "confirm:cancel")).await;
        assert_eq!(last(&bot).0, "D'accord, pas de mise à jour.");
        // Too late: two minutes to answer.
        bot.handle(&text(42, "/mettreajour")).await;
        bot.world.now = now() + SignedDuration::from_mins(3);
        bot.handle(&button(42, "confirm:mettreajour")).await;
        assert_eq!(last(&bot).0, "Demande expirée, recommence la commande.");
        // A « oui » (or « non ») typed is no answer on Telegram: where the
        // button is, and the question still waits for it.
        bot.handle(&text(42, "/mettreajour")).await;
        for typed in ["OUI", "non !"] {
            bot.handle(&text(42, typed)).await;
            assert_eq!(last(&bot), (PRESS_YES.to_owned(), Vec::new()), "{typed}");
        }
        assert!(bot.world.remote_helps.is_empty());
        // Another text: the help, as in 1.6.
        bot.handle(&text(42, "bonjour")).await;
        assert!(last(&bot).0.starts_with("Je suis Nabz"));
        // Yes, at the last second of the two minutes; then yes again: one
        // upgrade asked of root, the second button is too late.
        bot.handle(&text(42, "/mettreajour")).await;
        bot.world.now = now() + SignedDuration::from_mins(3) + CONFIRM_VALIDITY;
        bot.handle(&button(42, "confirm:mettreajour")).await;
        assert!(last(&bot).0.starts_with("La mise à jour commence"));
        bot.handle(&button(42, "confirm:mettreajour")).await;
        assert_eq!(last(&bot).0, "Demande expirée, recommence la commande.");
        assert_eq!(
            bot.world.remote_helps,
            [(Request::Upgrade, "telegram:42".to_owned())]
        );
        // The switch off between the question and the button.
        bot.handle(&text(42, "/mettreajour")).await;
        bot.world.remote_help_on = false;
        bot.handle(&button(42, "confirm:mettreajour")).await;
        assert_eq!(last(&bot).0, crate::commands::REMOTE_HELP_OFF);
        // The account removed between the question and the button.
        bot.world.remote_help_on = true;
        bot.handle(&text(42, "/mettreajour")).await;
        bot.telegram.accounts.clear();
        let answered = bot.telegram.replies.len();
        bot.handle(&button(42, "confirm:mettreajour")).await;
        assert_eq!(bot.telegram.replies.len(), answered);
        assert_eq!(bot.world.remote_helps.len(), 1);
        assert!(bot.world.nabd.is_empty());
    }

    #[tokio::test]
    async fn remote_restart_by_buttons() {
        let mut bot = paired();
        bot.world.remote_help_on = true;
        bot.handle(&text(42, "/relancer")).await;
        let (question, buttons) = last(&bot);
        assert_eq!(question, "Quel service relancer ?");
        assert_eq!(
            buttons_data(&buttons),
            [
                "restart:nabz",
                "restart:nabd-rs",
                "restart:nabweb",
                "restart:nabz-bt"
            ]
        );
        // A service chosen asks first: nothing is done yet.
        bot.handle(&button(42, "restart:nabd-rs")).await;
        let (question, buttons) = last(&bot);
        assert_eq!(
            question,
            "Vraiment relancer nabd-rs (lumières, oreilles, sons) ?"
        );
        assert_eq!(
            buttons_data(&buttons),
            ["confirm:relancer:nabd-rs", "confirm:cancel"]
        );
        assert!(bot.world.remote_helps.is_empty());
        // The « yes » of another service is not this one.
        bot.handle(&button(42, "confirm:relancer:nabweb")).await;
        assert_eq!(last(&bot).0, "Demande expirée, recommence la commande.");
        bot.handle(&text(42, "/relancer 2")).await;
        bot.handle(&button(42, "confirm:cancel")).await;
        assert_eq!(last(&bot).0, "D'accord, je ne relance rien.");
        bot.handle(&text(42, "/relancer nabd-rs")).await;
        bot.handle(&button(42, "confirm:relancer:nabd-rs")).await;
        assert_eq!(
            last(&bot).0,
            "Je relance nabd-rs (lumières, oreilles, sons) dans quelques secondes."
        );
        assert_eq!(
            bot.world.remote_helps,
            [(Request::Restart(Unit::NabdRs), "telegram:42".to_owned())]
        );
        // A forged button, without its question: nothing.
        bot.handle(&button(42, "confirm:relancer:nabz")).await;
        assert_eq!(bot.world.remote_helps.len(), 1);
    }

    /// `/journal`: no « oui »; once a minute, one at a time, whatever the
    /// channel; the errors come later, to the account if still paired.
    #[tokio::test]
    async fn remote_journal_on_telegram_and_nostr() {
        let mut bot = paired();
        bot.world.remote_help_on = true;
        bot.handle(&text(42, "/journal")).await;
        assert_eq!(last(&bot).0, crate::commands::desk::JOURNAL_ASKED);
        assert_eq!(
            bot.world.remote_helps,
            [(Request::Journal, "telegram:42".to_owned())]
        );
        // Twice in a minute, by its button too.
        bot.handle(&button(42, "cmd:journal")).await;
        assert_eq!(last(&bot).0, JOURNAL_TOO_SOON);
        // Nostr at the same time (its own desk and rabbit, the same turn).
        let mut nostr = Desk::<u8>::new(Channel::Nostr);
        let mut rabbit = FakeRabbit {
            now: now(),
            remote_help_on: true,
            journal: bot.world.journal.clone(),
            ..FakeRabbit::default()
        };
        let reply = nostr
            .handle(&mut rabbit, &1, true, Input::Text("/journal"))
            .await
            .map(|reply| reply.text);
        assert_eq!(reply.as_deref(), Some(JOURNAL_TOO_SOON));
        assert!(rabbit.remote_helps.is_empty());
        assert_eq!(bot.world.remote_helps.len(), 1);
        // The errors, written later.
        let answer = |asked_by: &str| Later {
            asked_by: asked_by.to_owned(),
            text: "Rien à signaler.".to_owned(),
        };
        let answered = bot.telegram.replies.len();
        bot.send_later(&answer("telegram:42")).await;
        assert_eq!(last(&bot), ("Rien à signaler.".to_owned(), Vec::new()));
        for other in ["telegram:7", "nostr:42", "telegram:x"] {
            bot.send_later(&answer(other)).await;
        }
        bot.telegram.accounts.clear();
        bot.send_later(&answer("telegram:42")).await;
        assert_eq!(bot.telegram.replies.len(), answered + 1);
    }

    /// A warning goes to its account if still paired; to an account
    /// removed since, nothing (done all the same: never tried again).
    #[tokio::test]
    async fn warning_skipped_for_a_person_removed() {
        let mut bot = paired();
        for asked_by in ["telegram:42", "telegram:7", "nostr:42", "telegram:x"] {
            assert!(bot.warn(&warning_for(asked_by)).await, "{asked_by}");
        }
        assert_eq!(bot.telegram.replies.len(), 1);
        assert!(bot.telegram.replies[0].starts_with("Je dois dire « Coucou » samedi 16 janvier"));
        assert!(bot.telegram.buttons.iter().all(Vec::is_empty));
    }

    /// Telegram unreachable at that minute: the warning is not done, it is
    /// tried again (not lost, as when it was claimed before being sent).
    #[tokio::test]
    async fn warning_not_sent_is_tried_again() {
        let mut bot = paired();
        bot.telegram.unreachable = true;
        assert!(!bot.warn(&warning_for("telegram:42")).await);
        bot.telegram.unreachable = false;
        assert!(bot.warn(&warning_for("telegram:42")).await);
        assert_eq!(bot.telegram.replies.len(), 1);
    }
}
