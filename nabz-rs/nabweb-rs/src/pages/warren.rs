//! The row of the warren (« Garenne », new in nabz; `warren` in the code,
//! `nabwarrend` for its tables, as the services of pynab): rabbits married
//! into a family move their ears together through Nostr (nabz-rs/src/warren).
//! The row draws and checks the codes of four words, keeps the name of the
//! rabbit, the people allowed to write to it and the relays, and asks nabz
//! to leave the family; nabz writes back the key of the rabbit (public
//! part only), the members and how the last pairing ended. Saved in the
//! tables of the migration 0006_warren, then nabz is told (SIGUSR1).
//!
//! The words: the French list of BIP-39 without accents
//! (data/mots-garenne.txt, MIT licence, its notice in the file).

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use askama::Template;
use axum::Extension;
use axum::extract::{Form, State};
use axum::response::Response;
use nabpresence::settings::{MAX_NAME, valid_name};
use nabpresence::warren::{MAX_MEMBERS, MAX_RELAYS, RelayUrl};
use sha2::{Digest, Sha256};
use tokio_postgres::Client;

use crate::app::{App, AppError, html};
use crate::auth::Session;
use crate::i18n::{Lang, interpolate};

/// The words of the codes: 2048, so 11 bits each (44 for a code).
const WORDS_FILE: &str = include_str!("../../data/mots-garenne.txt");
const WORDS: usize = 4;
/// A code lives this long.
const CODE_MINUTES: i32 = 10;
pub const MAX_HUMANS: usize = 16;
/// The words of a print of a key (33 bits).
const PRINT_WORDS: usize = 3;
/// The last actions of the remote help shown (nabz keeps 20).
const HELPED_SHOWN: i64 = 5;

fn words() -> &'static [&'static str] {
    static WORDS_LIST: OnceLock<Vec<&'static str>> = OnceLock::new();
    WORDS_LIST.get_or_init(|| {
        WORDS_FILE
            .lines()
            .filter(|line| !line.starts_with('#') && !line.is_empty())
            .collect()
    })
}

/// A new code: four words drawn by the system's generator.
fn new_code() -> anyhow::Result<String> {
    let list = words();
    let mut bytes = [0u8; 2 * WORDS];
    getrandom::fill(&mut bytes).map_err(|error| anyhow::anyhow!("random: {error}"))?;
    let drawn: Vec<&str> = bytes
        .chunks(2)
        // 2048 words: 11 bits of each pair, uniform.
        .map(|pair| list[usize::from(u16::from_le_bytes([pair[0], pair[1]])) % list.len()])
        .collect();
    Ok(drawn.join("-"))
}

/// A code typed in the row: four words of the list, whatever the case,
/// the accents and what separates them; kept as `mot-mot-mot-mot`.
fn typed_code(text: &str) -> Option<String> {
    if text.len() > 200 {
        return None;
    }
    // The words of the list have no accent.
    let text = nabweb_settings::text::fold(text);
    let typed: Vec<&str> = text
        .split(|c: char| !c.is_ascii_lowercase())
        .filter(|word| !word.is_empty())
        .collect();
    let list = words();
    (typed.len() == WORDS && typed.iter().all(|word| list.contains(word))).then(|| typed.join("-"))
}

/// The `npub1…` of a public key (hexadecimal, as nabz writes it).
fn npub(hex: &str) -> Option<String> {
    let bytes = decode_hex(hex)?;
    let hrp = bech32::Hrp::parse("npub").ok()?;
    bech32::encode::<bech32::Bech32>(hrp, &bytes).ok()
}

fn decode_hex(hex: &str) -> Option<Vec<u8>> {
    if hex.len() != 64 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    (0..32)
        .map(|index| u8::from_str_radix(&hex[2 * index..2 * index + 2], 16).ok())
        .collect()
}

/// A key typed in the row (`npub1…`, or 64 hexadecimal digits), kept in
/// lower case hexadecimal.
fn typed_key(text: &str) -> Option<String> {
    let text = text.trim();
    if text.len() == 64 {
        return decode_hex(text).map(|_| text.to_ascii_lowercase());
    }
    if !text.starts_with("npub1") || text.len() > 100 {
        return None;
    }
    let (hrp, bytes) = bech32::decode(text).ok()?;
    if hrp.as_str() != "npub" || bytes.len() != 32 {
        return None;
    }
    Some(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// A relay typed in the row, as nabz reads it (nabpresence::warren):
/// `wss://`, or `ws://` for a relay of the house; kept as written there.
fn typed_relay(text: &str) -> Option<String> {
    RelayUrl::parse(text.trim()).map(|url| url.to_string())
}

/// The print of a key (hexadecimal): three words of the list drawn from
/// its SHA-256, the same on every rabbit. Two people compare the prints
/// on their rows: the same words, the right rabbit.
fn print(hex: &str) -> Option<String> {
    let digest = Sha256::digest(decode_hex(hex)?);
    let list = words();
    let bits = u64::from_be_bytes(digest.get(..8)?.try_into().ok()?);
    let drawn: Vec<&str> = (0..PRINT_WORDS)
        // 11 bits a word, from the first.
        .map(|index| list[usize::try_from(bits >> (53 - 11 * index) & 0x7ff).unwrap_or(0)])
        .collect();
    Some(drawn.join("-"))
}

/// A person allowed to write to the rabbit.
pub struct Human {
    id: i32,
    name: String,
    npub: String,
    /// « Can restart and shut down the rabbit » (/etat, /redemarrer,
    /// /eteindre): off by default.
    admin: bool,
    /// « Receives the alerts » (1.15): off by default.
    alerts: bool,
}

/// An action of the remote help (1.15), written by nabz: when, who, what.
pub struct Helped {
    when: String,
    person: String,
    what: String,
}

/// What the remote help did (`nabwarrend_help.action`), told to the person.
/// The words are those of the CHECK of the table (migration 0018); a word
/// it did not know, by its name.
fn helped_text(lang: Lang, action: &str) -> String {
    match action {
        "upgrade" => lang.t("Upgrade started").to_owned(),
        "nabz" => lang.t("Services restarted").to_owned(),
        "nabd-rs" => lang.t("Lights, ears and sounds restarted").to_owned(),
        "nabweb" => lang.t("Web interface restarted").to_owned(),
        "nabz-bt" => lang.t("Bluetooth restarted").to_owned(),
        service => interpolate(lang.t("%(service)s restarted"), &[("service", service)]),
    }
}

/// A member of the family (the other rabbits).
pub struct Member {
    name: String,
    npub: String,
    print: String,
}

pub struct Relay {
    id: i32,
    url: String,
}

#[derive(Template)]
#[template(path = "nabwarrend/settings.html")]
struct Card {
    lang: Lang,
    csrf_token: String,
    error: Option<String>,
    enabled: bool,
    name: String,
    speak_messages: bool,
    /// The alerts sent to the people who receive them (1.15).
    alert_upgrade: bool,
    alert_failure: bool,
    alert_room: bool,
    /// The remote help (1.15): off by default.
    remote_help: bool,
    /// Its last actions, the latest first.
    helped: Vec<Helped>,
    /// The key of the rabbit (empty until nabz made it), and its print.
    npub: String,
    print: String,
    /// nabz waits for the network time before it starts the warren.
    waiting_clock: bool,
    /// The family has its most rabbits: no code to give.
    family_full: bool,
    members: Vec<Member>,
    humans: Vec<Human>,
    relays: Vec<Relay>,
    connected: i32,
    /// "propose", "accept" or "none".
    role: String,
    code: String,
    minutes_left: i32,
    /// How the last pairing ended, translated (empty: nothing to say).
    pairing_news: String,
    leave_pending: bool,
    /// What the card answers: the part of the row marked as the message of
    /// the action just done (`data-card-message`, nabz.js).
    answer: Answer,
    max_name: usize,
    humans_full: bool,
    relays_full: bool,
}

/// What a card answers. A lasting state (a code shown, a leave asked) is
/// the message of the card only when it is the answer of the action just
/// done: marked after every action, it would take the focus and the
/// "Saved." of all the others (nabz.js, `data-card-message`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Answer {
    /// The card loaded (Refresh): the state of the pairing is the answer.
    Shown,
    /// A code given or typed: the code shown is the answer.
    Pairing,
    /// The leave asked: its note is the answer.
    Leave,
    /// Any other action: only a refusal speaks.
    Other,
}

impl Answer {
    /// Is the state of the pairing (its code, how it ended) the answer?
    fn pairing(self) -> bool {
        matches!(self, Answer::Shown | Answer::Pairing)
    }

    fn leave(self) -> bool {
        self == Answer::Leave
    }

    /// The answer of an `action` accepted.
    fn of_action(action: &str) -> Answer {
        match action {
            "propose" | "accept" => Answer::Pairing,
            "leave" => Answer::Leave,
            _ => Answer::Other,
        }
    }
}

fn news(lang: Lang, state: &str) -> String {
    let msgid = match state {
        "done" => "Married! Compare the prints on both rabbits: the same words, the right rabbit.",
        "expired" => "The code expired before the other rabbit used it.",
        "full" => {
            let count = MAX_MEMBERS.to_string();
            return interpolate(
                lang.t("The family is full (%(count)s rabbits)."),
                &[("count", count.as_str())],
            );
        }
        "busy" => "This rabbit is already in a family: leave it before accepting a code.",
        "failed" => "This code could not be used: give or type another one.",
        _ => return String::new(),
    };
    lang.t(msgid).to_owned()
}

async fn render(
    app: &App,
    session: &Session,
    error: Option<String>,
    answer: Answer,
) -> Result<Response, AppError> {
    let db = app.db.client().await?;
    let row = db
        .query_one(
            "SELECT enabled, name, speak_messages, public_key, pairing_role, pairing_code, \
             GREATEST(0, ceil(extract(epoch FROM pairing_expires - now()) / 60))::integer, \
             pairing_state, leave_requested, relays_connected, waiting_clock, \
             alert_upgrade, alert_failure, alert_room, remote_help \
             FROM nabwarrend_config WHERE id = 1",
            &[],
        )
        .await?;
    let card = app.card(session).await?;
    let own: String = row.try_get(3)?;
    let members = db
        .query(
            "SELECT name, public_key FROM nabwarrend_member WHERE present AND public_key <> $1 \
             ORDER BY name, public_key",
            &[&own],
        )
        .await?
        .iter()
        .map(|row| {
            let key: &str = row.try_get(1)?;
            Ok(Member {
                name: row.try_get(0)?,
                npub: npub(key).unwrap_or_default(),
                print: print(key).unwrap_or_default(),
            })
        })
        .collect::<Result<Vec<_>, tokio_postgres::Error>>()?;
    let humans = db
        .query(
            "SELECT id, name, public_key, admin, alerts FROM nabwarrend_human ORDER BY name",
            &[],
        )
        .await?
        .iter()
        .map(|row| {
            Ok(Human {
                id: row.try_get(0)?,
                name: row.try_get(1)?,
                npub: npub(row.try_get(2)?).unwrap_or_default(),
                admin: row.try_get(3)?,
                alerts: row.try_get(4)?,
            })
        })
        .collect::<Result<Vec<_>, tokio_postgres::Error>>()?;
    let relays = db
        .query("SELECT id, url FROM nabwarrend_relay ORDER BY id", &[])
        .await?
        .iter()
        .map(|row| {
            Ok(Relay {
                id: row.try_get(0)?,
                url: row.try_get(1)?,
            })
        })
        .collect::<Result<Vec<_>, tokio_postgres::Error>>()?;
    let zone = crate::dates::rabbit_zone(&app.settings.timezone_file);
    let helped = db
        .query(
            "SELECT done_at, person, action FROM nabwarrend_help ORDER BY id DESC LIMIT $1",
            &[&HELPED_SHOWN],
        )
        .await?
        .iter()
        .map(|row| {
            let at: jiff::Timestamp = row.try_get(0)?;
            Ok(Helped {
                when: crate::dates::format(
                    card.lang,
                    at.to_zoned(zone.clone()).datetime(),
                    "j F, H:i",
                ),
                person: row.try_get(1)?,
                what: helped_text(card.lang, row.try_get(2)?),
            })
        })
        .collect::<Result<Vec<_>, tokio_postgres::Error>>()?;
    let minutes_left: Option<i32> = row.try_get(6)?;
    let mut role: String = row.try_get(4)?;
    if minutes_left.unwrap_or(0) == 0 {
        // Past its end: nabz is about to erase it.
        role = "none".to_owned();
    }
    let state: String = row.try_get(7)?;
    html(
        &Card {
            pairing_news: if role == "none" {
                news(card.lang, &state)
            } else {
                String::new()
            },
            lang: card.lang,
            csrf_token: card.csrf_token,
            error,
            enabled: row.try_get(0)?,
            name: row.try_get(1)?,
            speak_messages: row.try_get(2)?,
            alert_upgrade: row.try_get(11)?,
            alert_failure: row.try_get(12)?,
            alert_room: row.try_get(13)?,
            remote_help: row.try_get(14)?,
            helped,
            npub: npub(&own).unwrap_or_default(),
            print: print(&own).unwrap_or_default(),
            waiting_clock: row.try_get(10)?,
            family_full: members.len() + 1 >= MAX_MEMBERS,
            humans_full: humans.len() >= MAX_HUMANS,
            relays_full: relays.len() >= MAX_RELAYS,
            members,
            humans,
            relays,
            connected: row.try_get(9)?,
            role,
            code: row.try_get(5)?,
            minutes_left: minutes_left.unwrap_or(0),
            leave_pending: row.try_get(8)?,
            answer,
            max_name: MAX_NAME,
        },
        &card.locale,
    )
}

pub async fn settings(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
) -> Result<Response, AppError> {
    render(&app, &session, None, Answer::Shown).await
}

/// Why the row refused an action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Refusal {
    Name,
    Key,
    Code,
    Disabled,
    Married,
    Relay,
    FullHumans,
    FullRelays,
    Taken,
    InvalidValue,
    UnknownAction,
}

impl Refusal {
    fn message(self, lang: Lang) -> String {
        let counted = |msgid: &str, count: usize| {
            interpolate(lang.t(msgid), &[("count", count.to_string().as_str())])
        };
        match self {
            Refusal::Name => counted(
                "A name has 1 to %(count)s characters, on one line, without invisible characters.",
                MAX_NAME,
            ),
            Refusal::Key => lang
                .t("A Nostr public key starts with npub1 (or is 64 hexadecimal digits).")
                .to_owned(),
            Refusal::Code => lang
                .t("A code is four words of the list, such as carotte-lune-violon-tambour: check the spelling.")
                .to_owned(),
            Refusal::Disabled => lang.t("Turn the warren on first.").to_owned(),
            Refusal::Married => lang
                .t("This rabbit is already in a family: leave it before accepting a code.")
                .to_owned(),
            Refusal::Relay => lang
                .t("A relay address starts with wss:// (ws://, unencrypted, only for a relay of the house: a name without a dot, .local, .lan or a private address).")
                .to_owned(),
            Refusal::FullHumans => counted("%(count)s people at most.", MAX_HUMANS),
            Refusal::FullRelays => counted("%(count)s relays at most.", MAX_RELAYS),
            Refusal::Taken => lang.t("Already in the list.").to_owned(),
            Refusal::InvalidValue => lang.t("Invalid value").to_owned(),
            Refusal::UnknownAction => lang.t("Unknown action").to_owned(),
        }
    }
}

/// Adds a row to `table` (humans or relays), at most `max`: the count and
/// the insertion in one transaction, the table locked meanwhile.
async fn add_row(
    app: &App,
    table: &str,
    insert: &str,
    values: &[&(dyn tokio_postgres::types::ToSql + Sync)],
    max: usize,
    full: Refusal,
) -> Result<Result<(), Refusal>, AppError> {
    let mut db = app.db.dedicated().await?;
    let transaction = db.transaction().await?;
    transaction
        .batch_execute(&format!("LOCK TABLE {table} IN SHARE ROW EXCLUSIVE MODE"))
        .await?;
    let count: i64 = transaction
        .query_one(&format!("SELECT count(*) FROM {table}"), &[])
        .await?
        .try_get(0)?;
    if usize::try_from(count).is_ok_and(|count| count >= max) {
        return Ok(Err(full));
    }
    let added = transaction.execute(insert, values).await?;
    transaction.commit().await?;
    Ok(if added == 0 {
        Err(Refusal::Taken)
    } else {
        Ok(())
    })
}

/// Is the rabbit in a family (another rabbit present)?
async fn married(db: &Client) -> Result<bool, AppError> {
    let count: i64 = db
        .query_one(
            "SELECT count(*) FROM nabwarrend_member m, nabwarrend_config c \
             WHERE m.present AND m.public_key <> c.public_key",
            &[],
        )
        .await?
        .try_get(0)?;
    Ok(count > 0)
}

async fn enabled(db: &Client) -> Result<bool, AppError> {
    Ok(db
        .query_one("SELECT enabled FROM nabwarrend_config WHERE id = 1", &[])
        .await?
        .try_get(0)?)
}

/// Starts a pairing: `role` and `code`, for ten minutes.
async fn pair(db: &Client, role: &str, code: &str) -> Result<(), AppError> {
    db.execute(
        "UPDATE nabwarrend_config SET pairing_role = $1, pairing_code = $2, \
         pairing_expires = now() + make_interval(mins => $3), pairing_state = 'waiting' WHERE id = 1",
        &[&role, &code, &CODE_MINUTES],
    )
    .await?;
    Ok(())
}

async fn apply_action(
    app: &App,
    db: &Client,
    form: &HashMap<String, String>,
) -> Result<Result<(), Refusal>, AppError> {
    let field = |name: &str| form.get(name).map_or("", |value| value.trim()).to_owned();
    let id = || {
        field("id")
            .parse::<i32>()
            .map_err(|_| Refusal::InvalidValue)
    };
    match field("action").as_str() {
        "settings" => {
            let name = field("name");
            if !name.is_empty() && !valid_name(&name) {
                return Ok(Err(Refusal::Name));
            }
            let ticked = |name: &str| field(name) == "on";
            db.execute(
                "UPDATE nabwarrend_config SET enabled = $1, name = $2, speak_messages = $3, \
                 alert_upgrade = $4, alert_failure = $5, alert_room = $6, remote_help = $7 \
                 WHERE id = 1",
                &[
                    &ticked("enabled"),
                    &name,
                    &ticked("speak_messages"),
                    &ticked("alert_upgrade"),
                    &ticked("alert_failure"),
                    &ticked("alert_room"),
                    &ticked("remote_help"),
                ],
            )
            .await?;
        }
        "propose" => {
            if !enabled(db).await? {
                return Ok(Err(Refusal::Disabled));
            }
            pair(db, "propose", &new_code()?).await?;
        }
        "accept" => {
            if !enabled(db).await? {
                return Ok(Err(Refusal::Disabled));
            }
            let Some(code) = typed_code(&field("code")) else {
                return Ok(Err(Refusal::Code));
            };
            if married(db).await? {
                return Ok(Err(Refusal::Married));
            }
            pair(db, "accept", &code).await?;
        }
        "cancel" => {
            db.execute(
                "UPDATE nabwarrend_config SET pairing_role = 'none', pairing_code = '', \
                 pairing_expires = NULL, pairing_state = 'none' WHERE id = 1",
                &[],
            )
            .await?;
        }
        "leave" => {
            db.execute(
                "UPDATE nabwarrend_config SET leave_requested = true WHERE id = 1",
                &[],
            )
            .await?;
        }
        "add_human" => {
            let name = field("name");
            if !valid_name(&name) {
                return Ok(Err(Refusal::Name));
            }
            let Some(key) = typed_key(&field("key")) else {
                return Ok(Err(Refusal::Key));
            };
            return add_row(
                app,
                "nabwarrend_human",
                "INSERT INTO nabwarrend_human (name, public_key) VALUES ($1, $2) \
                 ON CONFLICT DO NOTHING",
                &[&name, &key],
                MAX_HUMANS,
                Refusal::FullHumans,
            )
            .await;
        }
        "remove_human" => {
            let Ok(id) = id() else {
                return Ok(Err(Refusal::InvalidValue));
            };
            // Her messages not said yet go with her, in the same statement.
            db.execute(
                "WITH gone AS (DELETE FROM nabwarrend_human WHERE id = $1 RETURNING public_key) \
                 DELETE FROM nabmessagesd_scheduled WHERE NOT said \
                 AND asked_by IN (SELECT $2::text || public_key FROM gone)",
                &[&id, &nabvoices::ASKED_BY_NOSTR],
            )
            .await?;
        }
        // The two boxes of a person, a closed list of columns.
        action @ ("set_admin" | "set_alerts") => {
            let Ok(id) = id() else {
                return Ok(Err(Refusal::InvalidValue));
            };
            let column = if action == "set_admin" {
                "admin"
            } else {
                "alerts"
            };
            db.execute(
                &format!("UPDATE nabwarrend_human SET {column} = $1 WHERE id = $2"),
                &[&(field(column) == "on"), &id],
            )
            .await?;
        }
        "add_relay" => {
            let Some(url) = typed_relay(&field("url")) else {
                return Ok(Err(Refusal::Relay));
            };
            return add_row(
                app,
                "nabwarrend_relay",
                "INSERT INTO nabwarrend_relay (url) VALUES ($1) ON CONFLICT DO NOTHING",
                &[&url],
                MAX_RELAYS,
                Refusal::FullRelays,
            )
            .await;
        }
        "remove_relay" => {
            let Ok(id) = id() else {
                return Ok(Err(Refusal::InvalidValue));
            };
            db.execute("DELETE FROM nabwarrend_relay WHERE id = $1", &[&id])
                .await?;
        }
        _ => return Ok(Err(Refusal::UnknownAction)),
    }
    Ok(Ok(()))
}

pub async fn save(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
    Form(form): Form<HashMap<String, String>>,
) -> Result<Response, AppError> {
    let db = app.db.client().await?;
    let lang = Lang::of_locale(&app.locale().await?);
    let (error, answer) = match apply_action(&app, &db, &form).await? {
        Ok(()) => {
            app.privileged.reload("nabwarrend").await;
            let action = form.get("action").map_or("", |action| action.trim());
            (None, Answer::of_action(action))
        }
        Err(refusal) => (Some(refusal.message(lang)), Answer::Other),
    };
    render(&app, &session, error, answer).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn word_list() {
        let list = words();
        assert_eq!(list.len(), 2048);
        assert!(list.iter().all(|word| {
            (1..=8).contains(&word.len()) && word.bytes().all(|b| b.is_ascii_lowercase())
        }));
        let mut sorted = list.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), 2048);
    }

    #[test]
    fn codes_drawn_and_typed() -> anyhow::Result<()> {
        let code = new_code()?;
        assert_eq!(code.split('-').count(), WORDS);
        assert_eq!(typed_code(&code), Some(code.clone()));
        assert_ne!(new_code()?, code);
        for (typed, kept) in [
            (
                "abaisser-abandon-abdiquer-abeille",
                "abaisser-abandon-abdiquer-abeille",
            ),
            (
                " Abaisser abandon, ABDIQUER  abeille ",
                "abaisser-abandon-abdiquer-abeille",
            ),
            (
                "élève-abandon-abdiquer-abeille",
                "eleve-abandon-abdiquer-abeille",
            ),
        ] {
            assert_eq!(typed_code(typed).as_deref(), Some(kept), "{typed}");
        }
        for refused in [
            "",
            "abaisser-abandon-abdiquer",
            "abaisser-abandon-abdiquer-abeille-abeille",
            "abaisser-abandon-abdiquer-lapinou",
            "abaisser-abandon-abdiquer-abeilles",
        ] {
            assert_eq!(typed_code(refused), None, "{refused}");
        }
        Ok(())
    }

    #[test]
    fn keys_typed_and_shown() {
        // NIP-19's example key.
        let hex = "3bf0c63fcb93463407af97a5e5ee64fa883d107ef9e558472c4eb9aaaefa459d";
        let npub = "npub180cvv07tjdrrgpa0j7j7tmnyl2yr6yr7l8j4s3evf6u64th6gkwsyjh6w6";
        assert_eq!(super::npub(hex).as_deref(), Some(npub));
        assert_eq!(typed_key(npub).as_deref(), Some(hex));
        assert_eq!(
            typed_key(&format!(" {} ", hex.to_uppercase())).as_deref(),
            Some(hex)
        );
        let changed = npub.replace('w', "q");
        let nsec = npub.replace("npub", "nsec");
        let odd = format!("{}g", &hex[1..]);
        for refused in [
            "",
            "npub1",
            &npub[..npub.len() - 1],
            changed.as_str(),
            nsec.as_str(),
            &hex[1..],
            odd.as_str(),
        ] {
            assert_eq!(typed_key(refused), None, "{refused}");
        }
    }

    #[test]
    fn relays_typed() {
        assert_eq!(
            typed_relay(" wss://Nos.lol ").as_deref(),
            Some("wss://nos.lol")
        );
        assert_eq!(
            typed_relay("ws://relais.local:7777/nostr").as_deref(),
            Some("ws://relais.local:7777/nostr")
        );
        for refused in [
            "",
            "https://nos.lol",
            "wss://",
            "wss://user@nos.lol",
            "wss://nos.lol:0",
            "wss://nos.lol/?a=1",
            "wss://nos..lol",
            "wss://nos.lol/a b",
            "ws://nos.lol",
        ] {
            assert_eq!(typed_relay(refused), None, "{refused}");
        }
    }

    #[test]
    fn prints_of_the_keys() {
        // NIP-19's example key: the same print every time, three words.
        let hex = "3bf0c63fcb93463407af97a5e5ee64fa883d107ef9e558472c4eb9aaaefa459d";
        let one = print(hex).unwrap_or_default();
        assert_eq!(one.split('-').count(), PRINT_WORDS);
        assert!(one.split('-').all(|word| words().contains(&word)));
        assert_eq!(print(hex), Some(one.clone()));
        let other = hex.replace('3', "4");
        assert_ne!(print(&other), Some(one));
        assert_eq!(print("pas une clé"), None);
    }

    #[test]
    fn remote_help_told() {
        let english = Lang::of_locale("en_US");
        let french = Lang::of_locale("fr_FR");
        assert_eq!(helped_text(english, "upgrade"), "Upgrade started");
        assert_eq!(helped_text(french, "upgrade"), "Mise à jour lancée");
        assert_eq!(
            helped_text(french, "nabd-rs"),
            "Lumières, oreilles et sons relancés"
        );
        // Each word of the table said simply, translated: never the unit.
        let migration = include_str!("../../migrations/0018_nostr_help.sql");
        let words = migration
            .split_once("'^(")
            .and_then(|(_, rest)| rest.split_once(")$'"))
            .map_or("", |(words, _)| words);
        assert_eq!(words.split('|').count(), 5, "{words}");
        for word in words.split('|') {
            let told = helped_text(english, word);
            assert!(!told.contains(word), "{word}: {told}");
            assert_ne!(helped_text(french, word), told, "{word}");
        }
    }

    #[test]
    fn refusals_and_news_translated() {
        let english = Lang::of_locale("en_US");
        assert_eq!(Refusal::FullRelays.message(english), "8 relays at most.");
        assert_eq!(news(english, "none"), "");
        assert_eq!(news(english, "full"), "The family is full (8 rabbits).");
        assert!(crate::i18n::has_french(
            "The family is full (%(count)s rabbits)."
        ));
        for state in ["done", "expired", "busy", "failed"] {
            assert!(crate::i18n::has_french(&news(english, state)), "{state}");
        }
    }

    /// A row rendered without the database: `role` of the pairing, the
    /// news of the last one, a leave asked or not, and the answer.
    fn row(role: &str, news: &str, leave_pending: bool, answer: Answer) -> anyhow::Result<String> {
        Ok(card(role, news, leave_pending, answer).render()?)
    }

    /// The card of `row`.
    fn card(role: &str, news: &str, leave_pending: bool, answer: Answer) -> Card {
        let member = Member {
            name: "Lapin de Léa".to_owned(),
            npub: "npub1example".to_owned(),
            print: "carotte lune".to_owned(),
        };
        Card {
            lang: Lang::of_locale("en_US"),
            csrf_token: "token".to_owned(),
            error: None,
            enabled: true,
            name: String::new(),
            speak_messages: false,
            alert_upgrade: true,
            alert_failure: true,
            alert_room: true,
            remote_help: false,
            helped: Vec::new(),
            npub: String::new(),
            print: String::new(),
            waiting_clock: false,
            family_full: false,
            // A member: the form to leave is shown (with its note).
            members: if role == "none" {
                vec![member]
            } else {
                Vec::new()
            },
            humans: Vec::new(),
            relays: Vec::new(),
            connected: 0,
            role: role.to_owned(),
            code: "abaisser-abandon-abdiquer-abeille".to_owned(),
            minutes_left: 9,
            pairing_news: news.to_owned(),
            leave_pending,
            answer,
            max_name: MAX_NAME,
            humans_full: false,
            relays_full: false,
        }
    }

    /// A rabbit already married sees why it cannot accept a code, and how
    /// to bring another rabbit in (not when the family is full: no code).
    #[test]
    fn married_rabbit_told_how_to_change_family() -> anyhow::Result<()> {
        let leave_first =
            "This rabbit already has a family: to accept another one, leave it first.";
        let bring = "To bring another rabbit into this family";
        let married = row("none", "", false, Answer::Other)?;
        assert!(married.contains(leave_first) && married.contains(bring));
        let mut full = card("none", "", false, Answer::Other);
        full.family_full = true;
        let full = full.render()?;
        assert!(full.contains(leave_first) && !full.contains(bring));
        let single = row("accept", "", false, Answer::Other)?;
        assert!(!single.contains(leave_first));
        assert!(crate::i18n::has_french(leave_first));
        assert!(crate::i18n::has_french(
            "To bring another rabbit into this family, click Propose to a rabbit above, then type the code on the other rabbit."
        ));
        Ok(())
    }

    /// The alerts and the remote help save themselves, as the other
    /// switches of the row, in a group named for screen readers; the row
    /// off, they are hidden and kept as they are when the row is saved.
    #[test]
    fn alerts_and_remote_help_only_row_on() -> anyhow::Result<()> {
        let on = row("none", "", false, Answer::Other)?;
        assert!(
            on.contains(r#"role="group" aria-labelledby="warrenAlerts""#),
            "{on}"
        );
        for name in [
            "alert_upgrade",
            "alert_failure",
            "alert_room",
            "remote_help",
        ] {
            assert!(
                on.contains(&format!(r#"name="{name}" data-autosave"#)),
                "{name}"
            );
        }
        let mut off = card("none", "", false, Answer::Other);
        off.enabled = false;
        let off = off.render()?;
        let note = "Turn on the Warren row to receive the alerts and allow the remote help.";
        assert!(off.contains(note) && crate::i18n::has_french(note));
        assert!(!off.contains("warrenAlerts") && !off.contains("Allow the remote help"));
        // Ticked (alerts), unticked (remote help): only the ticked ones sent.
        for name in ["alert_upgrade", "alert_failure", "alert_room"] {
            assert!(
                off.contains(&format!(
                    r#"<input type="hidden" name="{name}" value="on">"#
                )),
                "{name}"
            );
        }
        assert!(!off.contains(r#"name="remote_help""#));
        for msgid in [
            "Alerts to send",
            "When a new version of nabz comes out",
            "When a service of the rabbit keeps stopping",
            "When the air of the room is too dry or too humid (Room row)",
        ] {
            assert!(crate::i18n::has_french(msgid), "{msgid}");
        }
        Ok(())
    }

    /// A lasting state (the code shown, the news of a pairing, the leave
    /// asked) is the message of the card only when it answers the action
    /// just done: after another action (a relay added, the switch), the
    /// focus stays on that action's control and "Saved." is said (nabz.js).
    #[test]
    fn lasting_states_marked_only_as_an_answer() -> anyhow::Result<()> {
        let marked = |html: &str| html.matches("data-card-message").count();
        for (answer, code, leave) in [
            (Answer::Shown, 1, 0),
            (Answer::Pairing, 1, 0),
            (Answer::Leave, 0, 1),
            (Answer::Other, 0, 0),
        ] {
            for role in ["propose", "accept"] {
                assert_eq!(
                    marked(&row(role, "", false, answer)?),
                    code,
                    "{role} {answer:?}"
                );
            }
            assert_eq!(
                marked(&row("none", "Married!", false, answer)?),
                code,
                "news {answer:?}"
            );
            assert_eq!(
                marked(&row("none", "", true, answer)?),
                leave,
                "leave {answer:?}"
            );
        }
        assert_eq!(Answer::of_action("propose"), Answer::Pairing);
        assert_eq!(Answer::of_action("accept"), Answer::Pairing);
        assert_eq!(Answer::of_action("leave"), Answer::Leave);
        for action in [
            "settings",
            "cancel",
            "add_relay",
            "set_admin",
            "set_alerts",
            "",
        ] {
            assert_eq!(Answer::of_action(action), Answer::Other, "{action}");
        }
        Ok(())
    }

    /// As every row: no change without the CSRF token of the session, nor
    /// from another site (refused before the database is reached).
    #[tokio::test]
    async fn csrf_like_the_other_cards() -> anyhow::Result<()> {
        use crate::app::tests::TestApp;
        use axum::body::Body;
        use axum::http::StatusCode;
        use axum::http::header::{CONTENT_TYPE, COOKIE, HOST, ORIGIN};
        let test = TestApp::new(|_| {})?;
        let (cookie, token) = test.login()?;
        let post = |origin: &str, body: String| {
            axum::extract::Request::post("/nabwarrend/settings")
                .header(HOST, "lapin.local")
                .header(ORIGIN, origin)
                .header(COOKIE, &cookie)
                .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(body))
        };
        let leave = "action=leave";
        for request in [
            post("http://lapin.local", leave.to_owned())?,
            post(
                "http://lapin.local",
                format!("csrfmiddlewaretoken=forged&{leave}"),
            )?,
            post(
                "http://evil.example",
                format!("csrfmiddlewaretoken={token}&{leave}"),
            )?,
        ] {
            assert_eq!(test.send(request).await?.status(), StatusCode::FORBIDDEN);
        }
        Ok(())
    }

    /// The row with the database (in French, the language of a new
    /// rabbit): settings, codes, people, relays, and what nabz writes shown.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn warren_card() -> anyhow::Result<()> {
        use crate::app::tests::{TestApp, body_text};
        let base = std::env::var("NABWEB_TEST_DATABASE")?;
        let mut db = crate::migrate::tests::scratch_database("nabz_carte_garenne").await?;
        crate::migrate::migrate(&mut db).await?;
        let test = TestApp::new(|settings| {
            settings.database = format!("{base} dbname=nabz_carte_garenne");
        })?;
        const CARD: &str = "/nabwarrend/settings";
        let post = |fields: &'static [(&'static str, &'static str)]| test.post_form(CARD, fields);
        // Off: no code.
        let card = body_text(post(&[("action", "propose")]).await?).await?;
        assert!(card.contains("abord la Garenne"), "{card}");
        body_text(
            post(&[
                ("action", "settings"),
                ("enabled", "on"),
                ("name", "Lapin de Léa"),
            ])
            .await?,
        )
        .await?;
        let card = body_text(post(&[("action", "propose")]).await?).await?;
        let code: String = db
            .query_one("SELECT pairing_code FROM nabwarrend_config", &[])
            .await?
            .try_get(0)?;
        assert!(
            typed_code(&code).is_some() && card.contains(&code),
            "{card}"
        );
        // Accept a code typed loosely.
        body_text(
            post(&[
                ("action", "accept"),
                ("code", "Abaisser abandon abdiquer ABEILLE"),
            ])
            .await?,
        )
        .await?;
        let row = db
            .query_one(
                "SELECT pairing_role, pairing_code FROM nabwarrend_config",
                &[],
            )
            .await?;
        assert_eq!(
            (row.try_get::<_, String>(0)?, row.try_get::<_, String>(1)?),
            (
                "accept".to_owned(),
                "abaisser-abandon-abdiquer-abeille".to_owned()
            )
        );
        let card = body_text(post(&[("action", "accept"), ("code", "carotte")]).await?).await?;
        assert!(card.contains("quatre mots de la liste"), "{card}");
        body_text(post(&[("action", "cancel")]).await?).await?;
        // Married (written by nabz): no code accepted.
        db.batch_execute(
            "UPDATE nabwarrend_config SET public_key = repeat('a', 64); \
             INSERT INTO nabwarrend_member VALUES (repeat('a', 64), 'Moi', true, 1), \
             (repeat('b', 64), 'Lapin de Tom', true, 2), (repeat('c', 64), 'Parti', false, 3)",
        )
        .await?;
        let card = body_text(
            post(&[
                ("action", "accept"),
                ("code", "abaisser abandon abdiquer abeille"),
            ])
            .await?,
        )
        .await?;
        assert!(card.contains("déjà dans une famille"), "{card}");
        // The key of the rabbit at the top of the row, with its button.
        let own = npub(&"a".repeat(64)).unwrap_or_default();
        assert!(
            card.contains(&format!("data-copy=\"{own}\"")) && card.contains(">Copier<"),
            "{card}"
        );
        assert!(
            card.contains("Lapin de Tom") && !card.contains("Parti") && !card.contains(">Moi<"),
            "{card}"
        );
        // The prints, the same as on the other rabbits; a code to give.
        let tom = print(&"b".repeat(64)).unwrap_or_default();
        assert!(
            card.contains(&tom) && card.contains("Donner un code"),
            "{card}"
        );
        // Eight rabbits: no code to give; the network time awaited.
        db.batch_execute(
            "INSERT INTO nabwarrend_member SELECT repeat(d, 64), 'Lapin ' || d, true, 4 \
             FROM unnest(array['d', 'e', '0', '1', '2', '3']) AS d; \
             UPDATE nabwarrend_config SET waiting_clock = true",
        )
        .await?;
        let card = body_text(post(&[("action", "cancel")]).await?).await?;
        assert!(!card.contains("Donner un code"), "{card}");
        assert!(card.contains("En attente de l&#39;heure"), "{card}");
        // People and relays.
        let card = body_text(
            post(&[
                ("action", "add_human"),
                ("name", "Léa"),
                (
                    "key",
                    "npub180cvv07tjdrrgpa0j7j7tmnyl2yr6yr7l8j4s3evf6u64th6gkwsyjh6w6",
                ),
            ])
            .await?,
        )
        .await?;
        assert!(card.contains("Léa"), "{card}");
        // Her box: off when added, then ticked (the switch sends « on »),
        // then unticked (nothing sent).
        let lea: i32 = db
            .query_one("SELECT id FROM nabwarrend_human WHERE name = 'Léa'", &[])
            .await?
            .try_get(0)?;
        let admin = || async {
            db.query_one("SELECT admin FROM nabwarrend_human WHERE id = $1", &[&lea])
                .await?
                .try_get::<_, bool>(0)
        };
        assert!(!admin().await?);
        assert!(
            card.contains("Peut redémarrer et éteindre le lapin"),
            "{card}"
        );
        let id = lea.to_string();
        let tick = [
            ("action", "set_admin"),
            ("id", id.as_str()),
            ("admin", "on"),
        ];
        body_text(test.post_form(CARD, &tick).await?).await?;
        assert!(admin().await?);
        let untick = [("action", "set_admin"), ("id", id.as_str())];
        body_text(test.post_form(CARD, &untick).await?).await?;
        assert!(!admin().await?);
        // Her other box, the alerts (1.15): the same, and alone.
        let alerts = || async {
            db.query_one("SELECT alerts FROM nabwarrend_human WHERE id = $1", &[&lea])
                .await?
                .try_get::<_, bool>(0)
        };
        assert!(!alerts().await?);
        assert!(card.contains("Reçoit les alertes"), "{card}");
        let tick = [
            ("action", "set_alerts"),
            ("id", id.as_str()),
            ("alerts", "on"),
        ];
        body_text(test.post_form(CARD, &tick).await?).await?;
        assert!(alerts().await? && !admin().await?);
        let untick = [("action", "set_alerts"), ("id", id.as_str())];
        body_text(test.post_form(CARD, &untick).await?).await?;
        assert!(!alerts().await?);
        // The alerts ticked and the remote help off by default; the
        // settings saved change them all, the remote help shown once done.
        let boxes = || async {
            let row = db
                .query_one(
                    "SELECT alert_upgrade, alert_failure, alert_room, remote_help \
                     FROM nabwarrend_config",
                    &[],
                )
                .await?;
            Ok::<_, tokio_postgres::Error>([
                row.try_get::<_, bool>(0)?,
                row.try_get(1)?,
                row.try_get(2)?,
                row.try_get(3)?,
            ])
        };
        // The settings saved above, without these boxes (a browser sends
        // nothing for a box unticked): all off. Their defaults (alerts
        // ticked, remote help off) are those of migrate.rs.
        assert_eq!(boxes().await?, [false; 4]);
        assert!(!card.contains("Dernières aides"), "{card}");
        body_text(
            post(&[
                ("action", "settings"),
                ("enabled", "on"),
                ("name", "Lapin de Léa"),
                ("alert_room", "on"),
                ("remote_help", "on"),
            ])
            .await?,
        )
        .await?;
        assert_eq!(boxes().await?, [false, false, true, true]);
        db.batch_execute(
            "INSERT INTO nabwarrend_help (person, action) VALUES ('Tom', 'upgrade'), \
             ('Tom', 'nabd-rs')",
        )
        .await?;
        let card = body_text(post(&[("action", "cancel")]).await?).await?;
        let upgrade = card.find("Mise à jour lancée (Tom)");
        let restart = card.find("Lumières, oreilles et sons relancés (Tom)");
        assert!(
            restart.is_some() && upgrade.is_some() && restart < upgrade,
            "{card}"
        );
        // Removed, her messages not said yet go with her (her said ones
        // and the card's stay).
        let key: String = db
            .query_one(
                "SELECT public_key::text FROM nabwarrend_human WHERE id = $1",
                &[&lea],
            )
            .await?
            .try_get(0)?;
        let asked_by = format!("nostr:{key}");
        db.execute(
            "INSERT INTO nabmessagesd_scheduled (text, at, asked_by, said) VALUES \
             ('À dire', now() + interval '1 day', $1, false), ('Dit', now(), $1, true), \
             ('Carte', now() + interval '1 day', 'web', false)",
            &[&asked_by],
        )
        .await?;
        let remove = [("action", "remove_human"), ("id", id.as_str())];
        body_text(test.post_form(CARD, &remove).await?).await?;
        let left: Vec<String> = db
            .query(
                "SELECT text::text FROM nabmessagesd_scheduled ORDER BY id",
                &[],
            )
            .await?
            .iter()
            .map(|row| row.try_get(0))
            .collect::<Result<_, _>>()?;
        assert_eq!(left, ["Dit", "Carte"]);
        let card = body_text(
            post(&[
                ("action", "add_human"),
                ("name", "Eve"),
                ("key", "npub1nimporte"),
            ])
            .await?,
        )
        .await?;
        assert!(card.contains("npub1"), "{card}");
        let card =
            body_text(post(&[("action", "add_relay"), ("url", "wss://nos.lol")]).await?).await?;
        assert!(card.contains("Déjà dans la liste."), "{card}");
        let card =
            body_text(post(&[("action", "add_relay"), ("url", "https://x.org")]).await?).await?;
        assert!(card.contains("wss://"), "{card}");
        body_text(post(&[("action", "leave")]).await?).await?;
        let leave: bool = db
            .query_one("SELECT leave_requested FROM nabwarrend_config", &[])
            .await?
            .try_get(0)?;
        assert!(leave);
        Ok(())
    }
}
