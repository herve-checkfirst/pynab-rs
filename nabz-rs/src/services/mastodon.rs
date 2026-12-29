//! Mastodon (replaces the Python daemon nabmastodond): two rabbits "marry"
//! through direct messages (NabPairing protocol of pynab,
//! `docs/protocole-mastodon.md`), then move each other's ears.
//!
//! The account is connected on the card of nabweb-rs (OAuth); the daemon
//! reads the direct messages: those already there at start, then the
//! account's live stream. It has its own nabd connection, since it listens
//! to the ears only while married.

use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use jiff::Timestamp;
use serde_json::{Value, json};
use tokio::sync::watch;
use tokio_postgres::Client;

use super::wait_or_reload;
use crate::nabd::{self, Event, Nabd, on_own_connection};

const RETRY: Duration = Duration::from_secs(60);
/// Longest line of the live stream kept waiting for its end.
const MAX_STREAM_LINE: usize = 64 * 1024;
/// The address of pynab that ends every message: part of the protocol, it
/// must never change (`docs/protocole-mastodon.md`); also in nabweb-rs,
/// which sends the proposals and answers of the card.
const PAIRING_URL: &str = "https://github.com/nabaztag2018/pynab";

/// A message of the pairing protocol.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Message {
    Proposal,
    Acceptation,
    Rejection,
    Divorce,
    Ears(i64, i64),
}

impl Message {
    /// Text of the direct message, as pynab writes it.
    pub fn text(self) -> String {
        match self {
            Message::Proposal => {
                format!("Would you accept to be my spouse? (NabPairing Proposal - {PAIRING_URL})")
            }
            Message::Acceptation => {
                format!(
                    "Oh yes, I do accept to be your spouse (NabPairing Acceptation - {PAIRING_URL})"
                )
            }
            Message::Rejection => {
                format!(
                    "Sorry, I cannot be your spouse right now (NabPairing Rejection - {PAIRING_URL})"
                )
            }
            Message::Divorce => format!(
                "I think we should split. Can we skip the lawyers? (NabPairing Divorce - {PAIRING_URL})"
            ),
            Message::Ears(left, right) => {
                format!("Let's dance (NabPairing Ears {left} {right} - {PAIRING_URL})")
            }
        }
    }

    /// Message found in the HTML content of a status.
    pub fn decode(content: &str) -> Option<Message> {
        let start = content.find("NabPairing ")? + "NabPairing ".len();
        let (command, rest) = content[start..].split_once(" - ")?;
        let rest = rest.strip_prefix("<a href=\"").unwrap_or(rest);
        if !rest.starts_with(PAIRING_URL) {
            return None;
        }
        Some(match command {
            "Proposal" => Message::Proposal,
            "Acceptation" => Message::Acceptation,
            "Rejection" => Message::Rejection,
            "Divorce" => Message::Divorce,
            ears => {
                let mut words = ears.split(' ');
                if words.next() != Some("Ears") {
                    return None;
                }
                let left = words.next()?.parse().ok()?;
                let right = words.next()?.parse().ok()?;
                Message::Ears(left, right)
            }
        })
    }
}

/// Pairing state (column spouse_pairing_state).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pairing {
    /// None, "proposed", "waiting_approval" or "married".
    pub state: Option<String>,
    pub spouse: Option<String>,
}

/// What to do after a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    /// Direct message to someone.
    Send(String, Message),
    /// Sound to play (proposal_received, ears…).
    Play(&'static str),
    StartEars,
    StopEars,
    MoveEars(i64, i64),
}

/// The pairing protocol of pynab (pure): new state and effects.
pub fn transition(pairing: &Pairing, sender: &str, message: Message) -> (Pairing, Vec<Effect>) {
    use Message::{Acceptation, Divorce, Ears, Proposal, Rejection};
    let matching = pairing.spouse.as_deref() == Some(sender);
    let single = Pairing {
        state: None,
        spouse: None,
    };
    let with = |state: &str| Pairing {
        state: Some(state.to_owned()),
        spouse: Some(sender.to_owned()),
    };
    let send = |message| Effect::Send(sender.to_owned(), message);
    let same = pairing.clone();
    match (pairing.state.as_deref(), message) {
        (None, Proposal) => (
            with("waiting_approval"),
            vec![Effect::Play("proposal_received")],
        ),
        (None, Acceptation | Ears(..)) => (same, vec![send(Divorce)]),
        (Some("proposed"), Rejection | Divorce) if matching => {
            (single, vec![Effect::Play("proposal_refused")])
        }
        (Some("proposed"), Acceptation) if matching => (
            with("married"),
            vec![Effect::StartEars, Effect::Play("proposal_accepted")],
        ),
        (Some("proposed"), Proposal) if matching => (
            with("married"),
            vec![
                send(Acceptation),
                Effect::StartEars,
                Effect::Play("proposal_accepted"),
            ],
        ),
        (Some("proposed"), Acceptation | Ears(..)) if !matching => (same, vec![send(Divorce)]),
        (Some("proposed"), Proposal) => (same, vec![send(Rejection)]),
        (Some("waiting_approval"), Rejection) if matching => (single, vec![]),
        (Some("waiting_approval"), Divorce) if matching => {
            (single, vec![Effect::Play("pairing_cancelled")])
        }
        (Some("waiting_approval"), Acceptation) if matching => (single, vec![send(Divorce)]),
        (Some("waiting_approval"), Proposal) => {
            let mut effects = Vec::new();
            if let (false, Some(former)) = (matching, &pairing.spouse) {
                effects.push(Effect::Send(former.clone(), Rejection));
            }
            effects.push(Effect::Play("proposal_received"));
            (with("waiting_approval"), effects)
        }
        (Some("waiting_approval"), Acceptation | Ears(..)) if !matching => {
            (same, vec![send(Divorce)])
        }
        (Some("married"), Rejection | Divorce) if matching => (
            single,
            vec![Effect::StopEars, Effect::Play("pairing_cancelled")],
        ),
        (Some("married"), Proposal) if matching => (same, vec![send(Acceptation)]),
        (Some("married"), Ears(left, right)) if matching => (
            same,
            vec![Effect::Play("ears"), Effect::MoveEars(left, right)],
        ),
        (Some("married"), Acceptation | Ears(..)) if !matching => (same, vec![send(Divorce)]),
        (Some("married"), Proposal) => (same, vec![send(Rejection)]),
        _ => (same, vec![]),
    }
}

/// [`transition`], for a rabbit married in the warren or not (1.17,
/// [`nabpresence::warren::SQL_WARREN_WEDDING`]): a rabbit has one spouse
/// only. Married in the warren, and not on Mastodon, a proposal gets no
/// answer (silence is a refusal: a Rejection for each would make the
/// account post for anyone), and the acceptance of a proposal it sent
/// before gets a Divorce (it is free again); a spouse of Mastodon kept
/// from before 1.17 stays as it was.
pub fn answer(
    pairing: &Pairing,
    sender: &str,
    message: Message,
    married_in_warren: bool,
) -> (Pairing, Vec<Effect>) {
    if !unanswered(pairing, message, married_in_warren) {
        return transition(pairing, sender, message);
    }
    let proposed =
        pairing.state.as_deref() == Some("proposed") && pairing.spouse.as_deref() == Some(sender);
    if proposed {
        let single = Pairing {
            state: None,
            spouse: None,
        };
        (
            single,
            vec![Effect::Send(sender.to_owned(), Message::Divorce)],
        )
    } else if message == Message::Proposal {
        (pairing.clone(), Vec::new())
    } else {
        transition(pairing, sender, message)
    }
}

/// Is `message` a proposal, or an acceptance, that [`answer`] does not
/// take as pynab would, the rabbit being married in the warren?
fn unanswered(pairing: &Pairing, message: Message, married_in_warren: bool) -> bool {
    married_in_warren
        && matches!(message, Message::Proposal | Message::Acceptation)
        && pairing.state.as_deref() != Some("married")
}

/// Minutes a sound waits for the rabbit (asleep, busy) before nabd drops it.
const SOUND_EXPIRATION_MINUTES: i64 = 5;

fn sound(name: &str) -> Value {
    let expiration = super::expires_in(SOUND_EXPIRATION_MINUTES);
    if name == "ears" {
        return json!({
            "type": "command",
            "sequence": [{"audio": ["nabmastodond/communion.wav"]}],
            "expiration": expiration,
        });
    }
    json!({
        "type": "message",
        "signature": {"audio": ["nabmastodond/respirations/*.mp3"]},
        "body": [{"audio": [format!("nabmastodond/{name}.mp3")]}],
        "expiration": expiration,
    })
}

/// Lines of the live stream, from chunks cut anywhere (even inside a
/// character); a line may not grow beyond MAX_STREAM_LINE.
#[derive(Default)]
struct StreamLines {
    buffer: Vec<u8>,
}

impl StreamLines {
    fn push(&mut self, chunk: &[u8]) -> Result<Vec<String>> {
        self.buffer.extend_from_slice(chunk);
        let mut lines = Vec::new();
        while let Some(end) = self.buffer.iter().position(|byte| *byte == b'\n') {
            let line: Vec<u8> = self.buffer.drain(..=end).collect();
            lines.push(String::from_utf8_lossy(&line).trim_end().to_owned());
        }
        if self.buffer.len() > MAX_STREAM_LINE {
            anyhow::bail!("stream line too long");
        }
        Ok(lines)
    }
}

struct Account {
    instance: String,
    token: String,
    username: String,
}

struct Mastodon {
    db: Arc<Client>,
    nabd: Arc<Nabd>,
    http: reqwest::Client,
    account: Account,
    /// Subscription to the ears asked to nabd (None: not asked yet).
    listening_to_ears: Option<bool>,
}

/// What processing a status needs from the outside world: a trait, so that
/// the order of the steps can be tested without Mastodon nor PostgreSQL.
#[allow(async_fn_in_trait)] // used with static dispatch only
trait Side {
    fn account(&self) -> &Account;
    /// Pairing, last processed status (id and date).
    async fn pairing(&self) -> Result<(Pairing, Option<i64>, Option<Timestamp>)>;
    /// Is the rabbit married in the warren (1.17)?
    async fn married_in_warren(&self) -> Result<bool>;
    async fn apply(&mut self, effect: Effect) -> Result<()>;
    async fn save_pairing(
        &mut self,
        pairing: &Pairing,
        date: Timestamp,
        ears: Option<(i64, i64)>,
    ) -> Result<()>;
    async fn mark_processed(&mut self, id: i64, date: Timestamp) -> Result<()>;
}

/// A status (direct message, or mention from the stream). It is marked
/// processed only after its effects: a failure (network) leaves it to be
/// processed again, so no answer of the protocol is lost.
async fn process(side: &mut impl Side, status: &Value) -> Result<()> {
    let (pairing, last_id, last_date) = side.pairing().await?;
    let id: Option<i64> = status["id"].as_str().and_then(|id| id.parse().ok());
    let date: Option<Timestamp> = status["created_at"]
        .as_str()
        .and_then(|date| date.parse().ok());
    let (Some(id), Some(date)) = (id, date) else {
        return Ok(());
    };
    if last_id.is_some_and(|last| id <= last) || last_date.is_some_and(|last| last > date) {
        return Ok(());
    }
    let account = &status["account"];
    let instance = side.account().instance.clone();
    let own = format!("https://{instance}/@{}", side.account().username);
    let message = status["content"].as_str().and_then(Message::decode);
    let direct = status["visibility"] == "direct" && account["url"].as_str() != Some(own.as_str());
    if let (true, Some(message)) = (direct, message) {
        let mut sender = account["acct"].as_str().unwrap_or_default().to_owned();
        if !sender.contains('@') {
            sender = format!("{sender}@{instance}");
        }
        let married_in_warren = matches!(message, Message::Proposal | Message::Acceptation)
            && side.married_in_warren().await?;
        if unanswered(&pairing, message, married_in_warren) {
            tracing::info!(
                ?message,
                "mastodon: not taken, the rabbit is married in the warren"
            );
        }
        let (next, effects) = answer(&pairing, &sender, message, married_in_warren);
        for effect in effects {
            side.apply(effect).await?;
        }
        let ears = match message {
            Message::Ears(left, right) if next.state.as_deref() == Some("married") => {
                Some((left, right))
            }
            _ => None,
        };
        side.save_pairing(&next, date, ears).await?;
    }
    side.mark_processed(id, date).await
}

impl Side for Mastodon {
    fn account(&self) -> &Account {
        &self.account
    }

    async fn pairing(&self) -> Result<(Pairing, Option<i64>, Option<Timestamp>)> {
        let row = self
            .db
            .query_one(
                "SELECT spouse_pairing_state, spouse_handle, last_processed_status_id, \
                 last_processed_status_date FROM nabmastodond_config WHERE id = 1",
                &[],
            )
            .await?;
        Ok((
            Pairing {
                state: row.try_get(0)?,
                spouse: row.try_get(1)?,
            },
            row.try_get(2)?,
            row.try_get(3)?,
        ))
    }

    async fn married_in_warren(&self) -> Result<bool> {
        Ok(self
            .db
            .query_opt(nabpresence::warren::SQL_WARREN_WEDDING, &[])
            .await?
            .is_some())
    }

    async fn apply(&mut self, effect: Effect) -> Result<()> {
        match effect {
            Effect::Send(target, message) => self.post_direct(&target, message).await,
            Effect::Play(name) => self.nabd.send(&sound(name)).await,
            Effect::StartEars => self.listen_to_ears(true).await,
            Effect::StopEars => self.listen_to_ears(false).await,
            Effect::MoveEars(left, right) => {
                self.nabd
                    .send(&json!({"type": "ears", "left": left, "right": right}))
                    .await
            }
        }
    }

    async fn save_pairing(
        &mut self,
        pairing: &Pairing,
        date: Timestamp,
        ears: Option<(i64, i64)>,
    ) -> Result<()> {
        self.db
            .execute(
                // The date of the last change of the pairing only, not
                // that of the last ears; and the wedding, for its
                // anniversary (1.17: `mastodon_wed_at`, ms), when it is
                // made (both updates read the row as it was).
                "WITH wed AS (UPDATE nabwarrend_config SET mastodon_wed_at = $6 \
                 WHERE id = 1 AND $1 = 'married' AND NOT EXISTS (SELECT 1 FROM \
                 nabmastodond_config WHERE id = 1 AND spouse_pairing_state = 'married' \
                 AND spouse_handle IS NOT DISTINCT FROM $2)) \
                 UPDATE nabmastodond_config SET spouse_pairing_state = $1, spouse_handle = $2, \
                 spouse_pairing_date = CASE WHEN spouse_pairing_state IS NOT DISTINCT FROM $1 \
                 AND spouse_handle IS NOT DISTINCT FROM $2 THEN spouse_pairing_date ELSE $3 END, \
                 spouse_left_ear_position = COALESCE($4, spouse_left_ear_position), \
                 spouse_right_ear_position = COALESCE($5, spouse_right_ear_position) WHERE id = 1",
                &[
                    &pairing.state,
                    &pairing.spouse,
                    &date,
                    &ears.map(|(l, _)| l as i32),
                    &ears.map(|(_, r)| r as i32),
                    &date.as_millisecond(),
                ],
            )
            .await?;
        Ok(())
    }

    async fn mark_processed(&mut self, id: i64, date: Timestamp) -> Result<()> {
        self.db
            .execute(
                "UPDATE nabmastodond_config SET last_processed_status_id = $1, \
                 last_processed_status_date = GREATEST(last_processed_status_date, $2) WHERE id = 1",
                &[&id, &date],
            )
            .await?;
        Ok(())
    }
}

impl Mastodon {
    async fn post_direct(&self, target: &str, message: Message) -> Result<()> {
        self.http
            .post(format!("https://{}/api/v1/statuses", self.account.instance))
            .bearer_auth(&self.account.token)
            .form(&[
                ("status", format!("@{target} {}", message.text())),
                ("visibility", "direct".to_owned()),
            ])
            .send()
            .await?
            .error_for_status()?;
        Ok(())
    }

    async fn listen_to_ears(&mut self, listen: bool) -> Result<()> {
        if self.listening_to_ears != Some(listen) {
            let subscriptions: &[&str] = if listen { &["ears"] } else { &[] };
            self.nabd.set_events(subscriptions, "ears").await?;
            self.listening_to_ears = Some(listen);
        }
        Ok(())
    }

    /// The ears moved by hand: tell the spouse.
    async fn ears_moved(&mut self, left: i64, right: i64) -> Result<()> {
        let (pairing, _, _) = self.pairing().await?;
        let (Some("married"), Some(spouse)) = (pairing.state.as_deref(), pairing.spouse) else {
            return Ok(());
        };
        self.nabd.send(&sound("ears")).await?;
        self.db
            .execute(
                "UPDATE nabmastodond_config SET spouse_left_ear_position = $1, spouse_right_ear_position = $2 WHERE id = 1",
                &[&(left as i32), &(right as i32)],
            )
            .await?;
        self.post_direct(&spouse, Message::Ears(left, right)).await
    }

    /// Direct messages received while the daemon was not running.
    async fn catch_up(&mut self) -> Result<()> {
        let (_, last_id, _) = self.pairing().await?;
        let mut request = self
            .http
            .get(format!(
                "https://{}/api/v1/conversations",
                self.account.instance
            ))
            .bearer_auth(&self.account.token);
        if let Some(last_id) = last_id {
            request = request.query(&[("since_id", last_id.to_string())]);
        }
        let conversations: Vec<Value> =
            crate::http::json_limited(request.send().await?.error_for_status()?).await?;
        let mut statuses: Vec<Value> = conversations
            .into_iter()
            .map(|c| c["last_status"].clone())
            .collect();
        statuses.sort_by_key(|status| status["id"].as_str().and_then(|id| id.parse::<i64>().ok()));
        for status in &statuses {
            process(self, status).await?;
        }
        Ok(())
    }

    /// The account's live stream (server-sent events): new statuses and mentions.
    async fn stream(&mut self, events: &mut tokio::sync::broadcast::Receiver<Event>) -> Result<()> {
        let instance: Value = crate::http::json_limited(
            self.http
                .get(format!("https://{}/api/v1/instance", self.account.instance))
                .send()
                .await?,
        )
        .await?;
        let base = instance["urls"]["streaming_api"].as_str().map_or_else(
            || format!("https://{}", self.account.instance),
            |url| url.replacen("wss://", "https://", 1),
        );
        let mut response = self
            .http
            .get(format!("{base}/api/v1/streaming/user"))
            .bearer_auth(&self.account.token)
            .timeout(Duration::from_secs(24 * 3600))
            .send()
            .await?
            .error_for_status()?;
        let (mut lines, mut event_name) = (StreamLines::default(), String::new());
        loop {
            let chunk = tokio::select! {
                chunk = response.chunk() => chunk?.context("stream closed")?,
                event = nabd::next_event(events) => {
                    if let Some(Event::Ears { left, right }) = event {
                        self.ears_moved(left, right).await?;
                    }
                    continue;
                }
            };
            for line in lines.push(&chunk)? {
                if let Some(name) = line.strip_prefix("event: ") {
                    event_name = name.to_owned();
                } else if let Some(data) = line.strip_prefix("data: ") {
                    let Ok(data) = serde_json::from_str::<Value>(data) else {
                        continue;
                    };
                    match event_name.as_str() {
                        "update" => process(self, &data).await?,
                        "notification" if data["type"] == "mention" => {
                            process(self, &data["status"]).await?
                        }
                        _ => {}
                    }
                }
            }
        }
    }
}

async fn account(db: &Client) -> Result<Option<Account>> {
    let row = db
        .query_opt(
            "SELECT instance, access_token, username FROM nabmastodond_config WHERE id = 1",
            &[],
        )
        .await?;
    let Some(row) = row else { return Ok(None) };
    let Some(token) = row.try_get::<_, Option<String>>(1)? else {
        return Ok(None);
    };
    Ok(Some(Account {
        instance: row.try_get(0)?,
        token,
        username: row.try_get::<_, Option<String>>(2)?.unwrap_or_default(),
    }))
}

/// Follows the account of the card (catch-up, then the live stream) and
/// the ears, on a nabd connection of its own; retries after a minute when
/// Mastodon fails, until nabd goes away.
pub async fn run(db: Arc<Client>, mut reload: watch::Receiver<()>) -> Result<()> {
    on_own_connection(&[], |nabd, mut events| async move {
        // Token at start: a new one later means the account was just connected.
        let mut known_token: Option<String> = None;
        let mut first = true;
        loop {
            let Some(account) = account(&db).await? else {
                first = false;
                wait_or_reload(&mut reload, None).await?;
                continue;
            };
            let just_connected = !first && known_token.as_deref() != Some(account.token.as_str());
            known_token = Some(account.token.clone());
            first = false;
            let mut mastodon = Mastodon {
                db: Arc::clone(&db),
                nabd: Arc::clone(&nabd),
                http: reqwest::Client::builder()
                    .timeout(Duration::from_secs(30))
                    .build()?,
                account,
                listening_to_ears: None,
            };
            // Initial state: the ears of the spouse, and listening to ours.
            let row = db
                .query_one(
                    "SELECT spouse_pairing_state, spouse_left_ear_position, spouse_right_ear_position \
                     FROM nabmastodond_config WHERE id = 1",
                    &[],
                )
                .await?;
            let state = row.try_get::<_, Option<String>>(0)?;
            let married = state.as_deref() == Some("married");
            if just_connected && state.is_none() {
                nabd.send(&sound("setup")).await?;
            }
            mastodon.listen_to_ears(married).await?;
            if let (true, Some(left), Some(right)) = (
                married,
                row.try_get::<_, Option<i32>>(1)?,
                row.try_get::<_, Option<i32>>(2)?,
            ) {
                nabd.send(&json!({"type": "ears", "left": left, "right": right}))
                    .await?;
            }
            let result = async {
                mastodon.catch_up().await?;
                mastodon.stream(&mut events).await
            };
            tokio::select! {
                changed = reload.changed() => changed?,
                result = result => {
                    if let Err(error) = result {
                        tracing::warn!(%error, "mastodon");
                    }
                    wait_or_reload(&mut reload, Some(RETRY)).await?;
                }
            }
        }
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_pynab_messages() {
        for message in [
            Message::Proposal,
            Message::Acceptation,
            Message::Rejection,
            Message::Divorce,
            Message::Ears(3, 12),
        ] {
            let html = format!(
                "<p><span>@lapin</span> {}</p>",
                message
                    .text()
                    .replace(PAIRING_URL, &format!("<a href=\"{PAIRING_URL}\">"))
            );
            assert_eq!(Message::decode(&html), Some(message), "{html}");
            assert_eq!(Message::decode(&message.text()), Some(message));
        }
        assert_eq!(
            Message::decode("NabPairing Proposal - https://example.org"),
            None
        );
        assert_eq!(Message::decode("bonjour"), None);
    }

    #[test]
    fn stream_lines() -> Result<()> {
        let mut lines = StreamLines::default();
        let text = "event: update\ndata: {\"content\": \"é\"}\n";
        let (start, end) = text.as_bytes().split_at(text.find('é').unwrap_or(0) + 1);
        assert_eq!(lines.push(start)?, vec!["event: update".to_owned()]);
        assert_eq!(
            lines.push(end)?,
            vec!["data: {\"content\": \"é\"}".to_owned()]
        );
        assert!(lines.push(&vec![b'x'; MAX_STREAM_LINE + 1]).is_err());
        Ok(())
    }

    /// A Side in memory; `apply` fails while `offline`.
    struct FakeSide {
        account: Account,
        pairing: Pairing,
        last_id: Option<i64>,
        offline: bool,
        applied: Vec<Effect>,
        married_in_warren: bool,
    }

    impl Side for FakeSide {
        fn account(&self) -> &Account {
            &self.account
        }

        async fn pairing(&self) -> Result<(Pairing, Option<i64>, Option<Timestamp>)> {
            Ok((self.pairing.clone(), self.last_id, None))
        }

        async fn married_in_warren(&self) -> Result<bool> {
            Ok(self.married_in_warren)
        }

        async fn apply(&mut self, effect: Effect) -> Result<()> {
            if self.offline {
                anyhow::bail!("offline");
            }
            self.applied.push(effect);
            Ok(())
        }

        async fn save_pairing(
            &mut self,
            pairing: &Pairing,
            _date: Timestamp,
            _ears: Option<(i64, i64)>,
        ) -> Result<()> {
            self.pairing = pairing.clone();
            Ok(())
        }

        async fn mark_processed(&mut self, id: i64, _date: Timestamp) -> Result<()> {
            self.last_id = Some(id);
            Ok(())
        }
    }

    #[tokio::test]
    async fn mastodon_effet_echoue_statut_retraite() -> Result<()> {
        let married = pairing(Some("married"), Some("tom@m.social"));
        let mut side = FakeSide {
            account: Account {
                instance: "m.social".to_owned(),
                token: String::new(),
                username: "lapin".to_owned(),
            },
            pairing: married.clone(),
            last_id: Some(41),
            offline: true,
            applied: Vec::new(),
            married_in_warren: false,
        };
        let status = json!({
            "id": "42",
            "created_at": "2026-11-28T10:00:00Z",
            "visibility": "direct",
            "account": {"acct": "eve", "url": "https://m.social/@eve"},
            "content": Message::Proposal.text(),
        });
        // The rejection cannot be posted: the status stays to be processed.
        assert!(process(&mut side, &status).await.is_err());
        assert_eq!(side.last_id, Some(41));
        side.offline = false;
        process(&mut side, &status).await?;
        assert_eq!(
            side.applied,
            vec![Effect::Send("eve@m.social".to_owned(), Message::Rejection)]
        );
        assert_eq!(side.last_id, Some(42));
        assert_eq!(side.pairing, married);
        // Processed once only.
        process(&mut side, &status).await?;
        assert_eq!(side.applied.len(), 1);
        Ok(())
    }

    fn pairing(state: Option<&str>, spouse: Option<&str>) -> Pairing {
        Pairing {
            state: state.map(str::to_owned),
            spouse: spouse.map(str::to_owned),
        }
    }

    #[test]
    fn proposal_then_marriage() {
        let (next, effects) = transition(&pairing(None, None), "tom@m.social", Message::Proposal);
        assert_eq!(
            next,
            pairing(Some("waiting_approval"), Some("tom@m.social"))
        );
        assert_eq!(effects, vec![Effect::Play("proposal_received")]);
        let (married, effects) = transition(
            &pairing(Some("proposed"), Some("tom@m.social")),
            "tom@m.social",
            Message::Acceptation,
        );
        assert_eq!(married.state.as_deref(), Some("married"));
        assert_eq!(
            effects,
            vec![Effect::StartEars, Effect::Play("proposal_accepted")]
        );
    }

    #[test]
    fn strangers_are_turned_down() {
        let married = pairing(Some("married"), Some("tom@m.social"));
        let (same, effects) = transition(&married, "eve@m.social", Message::Proposal);
        assert_eq!(same, married);
        assert_eq!(
            effects,
            vec![Effect::Send("eve@m.social".to_owned(), Message::Rejection)]
        );
        let (_, effects) = transition(&married, "eve@m.social", Message::Ears(1, 1));
        assert_eq!(
            effects,
            vec![Effect::Send("eve@m.social".to_owned(), Message::Divorce)]
        );
    }

    #[test]
    fn spouse_moves_the_ears_then_divorces() {
        let married = pairing(Some("married"), Some("tom@m.social"));
        let (_, effects) = transition(&married, "tom@m.social", Message::Ears(4, 9));
        assert_eq!(effects, vec![Effect::Play("ears"), Effect::MoveEars(4, 9)]);
        let (single, effects) = transition(&married, "tom@m.social", Message::Divorce);
        assert_eq!(single, pairing(None, None));
        assert_eq!(
            effects,
            vec![Effect::StopEars, Effect::Play("pairing_cancelled")]
        );
    }

    #[test]
    fn new_proposal_while_waiting_rejects_the_former() {
        let waiting = pairing(Some("waiting_approval"), Some("tom@m.social"));
        let (next, effects) = transition(&waiting, "eve@m.social", Message::Proposal);
        assert_eq!(next.spouse.as_deref(), Some("eve@m.social"));
        assert_eq!(
            effects,
            vec![
                Effect::Send("tom@m.social".to_owned(), Message::Rejection),
                Effect::Play("proposal_received")
            ]
        );
    }

    /// Married in the warren (1.17): a proposal gets no answer, the
    /// state unchanged (free, waiting for another); the acceptance of a
    /// proposal sent before gets a Divorce, the rabbit free again (never
    /// two spouses); a spouse of Mastodon kept from before stays; the
    /// other messages as pynab.
    #[test]
    fn married_in_the_warren_takes_no_proposal() {
        for before in [
            pairing(None, None),
            pairing(Some("waiting_approval"), Some("tom@m.social")),
            pairing(Some("proposed"), Some("tom@m.social")),
        ] {
            let (next, effects) = answer(&before, "eve@m.social", Message::Proposal, true);
            assert_eq!((&next, effects.is_empty()), (&before, true), "{before:?}");
        }
        let proposed = pairing(Some("proposed"), Some("eve@m.social"));
        let divorce = vec![Effect::Send("eve@m.social".to_owned(), Message::Divorce)];
        for message in [Message::Acceptation, Message::Proposal] {
            assert_eq!(
                answer(&proposed, "eve@m.social", message, true),
                (pairing(None, None), divorce.clone()),
                "{message:?}"
            );
        }
        let married = pairing(Some("married"), Some("eve@m.social"));
        assert_eq!(
            answer(&married, "eve@m.social", Message::Proposal, true),
            transition(&married, "eve@m.social", Message::Proposal)
        );
        let single = pairing(None, None);
        assert_eq!(
            answer(&single, "eve@m.social", Message::Proposal, false),
            transition(&single, "eve@m.social", Message::Proposal)
        );
        assert_eq!(
            answer(&single, "eve@m.social", Message::Acceptation, true),
            transition(&single, "eve@m.social", Message::Acceptation)
        );
    }

    /// The same through `process`: nothing posted, the status processed,
    /// the rabbit still free.
    #[tokio::test]
    async fn proposal_unanswered_when_married_in_the_warren() -> Result<()> {
        let mut side = FakeSide {
            account: Account {
                instance: "m.social".to_owned(),
                token: String::new(),
                username: "lapin".to_owned(),
            },
            pairing: pairing(None, None),
            last_id: None,
            offline: false,
            applied: Vec::new(),
            married_in_warren: true,
        };
        let status = json!({
            "id": "7",
            "created_at": "2027-05-03T10:00:00Z",
            "visibility": "direct",
            "account": {"acct": "eve", "url": "https://m.social/@eve"},
            "content": Message::Proposal.text(),
        });
        process(&mut side, &status).await?;
        assert!(side.applied.is_empty());
        assert_eq!(side.pairing, pairing(None, None));
        assert_eq!(side.last_id, Some(7));
        Ok(())
    }
}
