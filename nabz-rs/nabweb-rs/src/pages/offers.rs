//! Sharing a tag in the warren (new in 1.16), on the NFC tags page.
//!
//! Received: what the members of the family offer (a radio, a podcast, an
//! audio book, a choreography), kept by nabz in `nabwarrend_offer` after
//! its checks, shown in the section « Received from the family »: put on a
//! tag of this rabbit (remembered by it, never written), or only added to
//! its lists when it has no NFC reader, or declined. What is offered is
//! checked again here: an address that leads to the house is never kept.
//!
//! Sent: the button « Share with the family » of a tag just read writes
//! the request in `nabwarrend_config.share_request`, then tells nabz
//! (SIGUSR1), which sends it and notes what became of it in `share_state`,
//! read back by the page.

use std::collections::HashMap;
use std::sync::Arc;

use axum::extract::{Form, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use nabpresence::warren::Offer;
use nabweb_settings::address::leads_home;
use serde_json::{Value, json};
use tokio_postgres::Client;

use crate::app::{App, AppError, form_id, json_error, json_ok, page_lang, page_locale};
use crate::i18n::{Lang, interpolate};
use crate::pages::radios::{Origin, Refusal};
use crate::pages::tags::IN_LOCAL_DB;
use crate::pages::{choreographies, librivox, podcasts, radios, rfid, tags};

/// The members of the family, other than this rabbit, still in it.
const OTHERS: &str = "SELECT m.name, m.public_key FROM nabwarrend_member m, nabwarrend_config c \
     WHERE c.id = 1 AND c.enabled AND m.present AND m.public_key <> c.public_key \
     ORDER BY m.name, m.public_key";

/// An offer waiting, as the page shows it.
pub struct Pending {
    pub id: i32,
    /// What it is, and its title (« The radio “FIP” »).
    pub what: String,
    /// Who sent it, and when (« Sent by Léo on 28 December »).
    pub from: String,
    /// Where a radio or a podcast leads (« Address: radio.example.org »).
    pub address: Option<String>,
    /// The list it goes in without an NFC reader (« Add to my radios »).
    pub add: String,
    /// The question of « Decline » (« Decline the radio “FIP”? »).
    pub decline: String,
    /// The question of a tag that already starts something else.
    pub in_use: String,
    /// What the page says once it is on a tag, and once it is added
    /// without a tag.
    pub done: String,
    pub added: String,
}

/// A rabbit of the family, as the page names it.
fn rabbit_name(lang: Lang, name: &str) -> String {
    if name.is_empty() {
        lang.t("A rabbit without a name").to_owned()
    } else {
        name.to_owned()
    }
}

/// What an item of this kind (`Offer::kind`) is, in words.
fn what(lang: Lang, kind: &str, title: &str) -> String {
    let msgid = match kind {
        "radio" => "The radio “%(title)s”",
        "podcast" => "The podcast “%(title)s”",
        "book" => "The audio book “%(title)s”",
        _ => "The choreography “%(title)s”",
    };
    interpolate(lang.t(msgid), &[("title", title)])
}

/// The same, within a sentence (« Decline the radio “FIP”? »).
fn what_within(lang: Lang, kind: &str, title: &str) -> String {
    let msgid = match kind {
        "radio" => "the radio “%(title)s”",
        "podcast" => "the podcast “%(title)s”",
        "book" => "the audio book “%(title)s”",
        _ => "the choreography “%(title)s”",
    };
    interpolate(lang.t(msgid), &[("title", title)])
}

/// Where an item added without a tag is found.
fn added_text(lang: Lang, offer: &Offer) -> &'static str {
    lang.t(match offer {
        Offer::Radio { .. } => {
            "Added to your radios: find it in the Radio row of the Services page."
        }
        Offer::Podcast { .. } => {
            "Added to your podcasts: find it in the Podcasts row of the Services page."
        }
        Offer::Book { .. } => {
            "Added to your audio books: find it in the Audio books row of the Services page."
        }
        Offer::Choreography { .. } => {
            "Added to your choreographies: find it on the Choreographies page."
        }
    })
}

/// The button that adds it without a tag.
fn add_label(lang: Lang, offer: &Offer) -> &'static str {
    lang.t(match offer {
        Offer::Radio { .. } => "Add to my radios",
        Offer::Podcast { .. } => "Add to my podcasts",
        Offer::Book { .. } => "Add to my audio books",
        Offer::Choreography { .. } => "Add to my choreographies",
    })
}

/// An offer kept: its id, the offer, who sent it and when.
struct Kept {
    id: i32,
    offer: Offer,
    from: String,
    received: jiff::Timestamp,
}

/// The offers of the members still in the family, the oldest first, and
/// who sent each; an offer no longer readable is left out (nabz checked
/// it: a newer nabz may write more).
async fn offers(db: &Client) -> Result<Vec<Kept>, AppError> {
    let rows = db
        .query(
            "SELECT o.id, o.payload, m.name, o.received_at FROM nabwarrend_offer o \
             JOIN nabwarrend_member m ON m.public_key = o.sender AND m.present \
             ORDER BY o.id",
            &[],
        )
        .await?;
    let mut offers = Vec::with_capacity(rows.len());
    for row in rows {
        let payload: String = row.try_get(1)?;
        if let Ok(offer) = serde_json::from_str::<Offer>(&payload) {
            offers.push(Kept {
                id: row.try_get(0)?,
                offer,
                from: row.try_get(2)?,
                received: row.try_get(3)?,
            });
        }
    }
    Ok(offers)
}

/// The title shown of an offer: a book's as the catalogue of this rabbit
/// names it, which is the book added (the sender's title only waits for
/// the copy of the catalogue); the others as sent.
async fn shown_title(db: &Client, offer: &Offer) -> Result<String, AppError> {
    if let Offer::Book { id, .. } = offer
        && let Some(title) =
            named(db, "SELECT title FROM nablibrivox_book WHERE id = $1", *id).await
    {
        return Ok(title);
    }
    Ok(offer.title().to_owned())
}

/// The offers waiting, for the NFC tags page (dates in `zone`, the
/// rabbit's).
pub async fn pending(
    db: &Client,
    lang: Lang,
    zone: &jiff::tz::TimeZone,
) -> Result<Vec<Pending>, AppError> {
    let mut pending = Vec::new();
    for Kept {
        id,
        offer,
        from,
        received,
    } in offers(db).await?
    {
        let (kind, title) = (offer.kind(), shown_title(db, &offer).await?);
        let within = what_within(lang, kind, &title);
        let date = crate::dates::format(lang, received.to_zoned(zone.clone()).datetime(), "j F");
        pending.push(Pending {
            id,
            what: what(lang, kind, &title),
            from: interpolate(
                lang.t("Sent by %(rabbit)s on %(date)s"),
                &[("rabbit", &rabbit_name(lang, &from)), ("date", &date)],
            ),
            address: offer
                .url()
                .and_then(|url| reqwest::Url::parse(url).ok())
                .and_then(|url| url.host_str().map(str::to_owned))
                .map(|host| interpolate(lang.t("Address: %(host)s"), &[("host", &host)])),
            add: add_label(lang, &offer).to_owned(),
            decline: interpolate(lang.t("Decline %(what)s?"), &[("what", &within)]),
            in_use: interpolate(
                lang.t("This tag already starts something else. It will start this instead: %(what)s."),
                &[("what", &within)],
            ),
            done: interpolate(
                lang.t("Done: this tag now starts %(what)s, which is in your lists too. Put it on the rabbit's nose to try it."),
                &[("what", &within)],
            ),
            added: added_text(lang, &offer).to_owned(),
        });
    }
    Ok(pending)
}

/// Whether an offer waits (the banner of the Rabbit page); unreadable
/// (a database not migrated yet): none.
pub async fn waiting(db: &Client) -> bool {
    match offers(db).await {
        Ok(offers) => !offers.is_empty(),
        Err(_) => false,
    }
}

/// The other rabbits of the family: (key, name), to choose whom to share
/// with; unreadable: none (the button does not show).
pub async fn family(db: &Client, lang: Lang) -> Vec<(String, String)> {
    let Ok(rows) = db.query(OTHERS, &[]).await else {
        return Vec::new();
    };
    rows.iter()
        .filter_map(|row| {
            let name: String = row.try_get(0).ok()?;
            Some((row.try_get(1).ok()?, rabbit_name(lang, &name)))
        })
        .collect()
}

// ---- Received.

/// Why an offer was not taken: said by the page.
#[derive(Debug)]
enum NotTaken {
    /// The name is taken in the list by another item: the page proposes
    /// this one (« FIP (Léo) »).
    Taken(String),
    /// Said as it is (translated already).
    Said(String),
}

/// The name proposed when the name of an offer is taken: the rabbit that
/// sent it after it (as the page names it, [`rabbit_name`]), cut to the
/// longest name of the list.
fn other_name(name: &str, from: &str, max: usize) -> String {
    let suffix = format!(" ({from})");
    let kept = max.saturating_sub(suffix.chars().count());
    let mut other: String = name.chars().take(kept).collect();
    other.push_str(&suffix);
    other.chars().take(max).collect()
}

/// The id of a row whose `url` is this one, in `table`.
async fn by_url(db: &Client, table: &str, url: &str) -> Result<Option<i32>, AppError> {
    let row = db
        .query_opt(&format!("SELECT id FROM {table} WHERE url = $1"), &[&url])
        .await?;
    Ok(match row {
        Some(row) => Some(row.try_get(0)?),
        None => None,
    })
}

/// Puts the offer in the lists of this rabbit (what is there already is
/// taken again: a second try after a tag refused adds nothing), and, with
/// `uid`, has that tag play it: the application and the text of the tag
/// to remember. `name`: the name chosen when the offered one is taken.
async fn take(
    app: &App,
    lang: Lang,
    offer: &Offer,
    from: &str,
    name: Option<&str>,
    uid: Option<&str>,
) -> Result<Result<(&'static str, String), NotTaken>, AppError> {
    let db = app.db.client().await?;
    match offer {
        Offer::Radio { name: offered, url } => {
            let id = match by_url(&db, "nabradio_station", url).await? {
                Some(id) => id,
                None => {
                    let chosen = name.unwrap_or(offered.as_str());
                    // A name taken: the person chooses another one
                    // (« FIP (Léo) »). A name taken meanwhile is numbered
                    // by radios::add (« FIP 2 »), or refused if taken at
                    // the very insertion.
                    let listed = radios::radios(&db).await?;
                    if listed.iter().any(|radio| radio.name == chosen) {
                        return Ok(Err(NotTaken::Taken(other_name(
                            chosen,
                            &rabbit_name(lang, from),
                            radios::MAX_NAME,
                        ))));
                    }
                    match radios::add(&db, chosen, url, Origin::Elsewhere).await? {
                        Ok(radio) => radio.id,
                        // Added meanwhile: taken again.
                        Err(Refusal::Listed) => by_url(&db, "nabradio_station", url)
                            .await?
                            .ok_or_else(|| anyhow::anyhow!("radio listed, then gone"))?,
                        // Not « try another one » of the directory: this
                        // one waits here.
                        Err(Refusal::Unreachable) => {
                            let later = "The radio does not answer right now: try again later, or decline it.";
                            return Ok(Err(NotTaken::Said(lang.t(later).to_owned())));
                        }
                        Err(refusal) => {
                            return Ok(Err(NotTaken::Said(refusal.message_from_elsewhere(lang))));
                        }
                    }
                }
            };
            if let Some(uid) = uid
                && !tags::set_radio_tag(&db, uid, id).await?
            {
                let gone = lang.t("This radio is no longer in the list: reload the page.");
                return Ok(Err(NotTaken::Said(gone.to_owned())));
            }
            Ok(Ok(("nabradio", IN_LOCAL_DB.to_owned())))
        }
        Offer::Podcast { name: offered, url } => {
            let id = match by_url(&db, "nabpodcastd_feed", url).await? {
                Some(id) => id,
                None => {
                    let chosen = name.unwrap_or(offered.as_str());
                    match podcasts::add_feed(&db, chosen, url, true).await? {
                        Ok(()) => app.privileged.reload("nabpodcastd").await,
                        // The name taken, or the address added meanwhile
                        // (another tab): told apart below.
                        Err(podcasts::Refusal::Taken) => {}
                        Err(refusal) => return Ok(Err(NotTaken::Said(refusal.message(lang)))),
                    }
                    match by_url(&db, "nabpodcastd_feed", url).await? {
                        Some(id) => id,
                        None => {
                            return Ok(Err(NotTaken::Taken(other_name(
                                chosen,
                                &rabbit_name(lang, from),
                                nabtags::MAX_PODCAST_NAME,
                            ))));
                        }
                    }
                }
            };
            Ok(Ok(("nabpodcastd", id.to_string())))
        }
        Offer::Book { id, language, .. } => {
            let locale = page_locale(app).await;
            let (enabled, kept) = librivox::kept(&db, lang, &locale).await?;
            let waits = lang.t("The offer waits here meanwhile.");
            let said = |text: String| Ok(Err(NotTaken::Said(format!("{text} {waits}"))));
            if !enabled {
                return said(
                    lang.t("Turn on the audio books first, in the Audio books row of the Services page.")
                        .to_owned(),
                );
            }
            if !kept.contains(&language.as_str()) {
                return said(interpolate(
                    lang.t("This book is in %(language)s: add this language to the Languages of the books, in the Audio books row of the Services page, wait for the catalogue to be copied, then try again."),
                    &[("language", &librivox::language_name(lang, language))],
                ));
            }
            match librivox::add_book(&db, *id).await? {
                Ok(()) => app.privileged.reload("nablibrivox").await,
                Err(librivox::NotAdded::Full) => return said(librivox::full_text(lang)),
                Err(librivox::NotAdded::NotCatalogued) => {
                    return said(
                        lang.t("This book is not in the catalogue of this rabbit yet: wait for the copy of the catalogue (Audio books row of the Services page), then try again.")
                            .to_owned(),
                    );
                }
            }
            Ok(Ok(("nablibrivox", id.to_string())))
        }
        Offer::Choreography {
            title,
            choreography,
        } => {
            let offered = nabchor::Saved {
                title: title.clone(),
                choreography: choreography.clone(),
            };
            Ok(
                match choreographies::keep_offered(app, offered, uid).await {
                    Ok(()) => Ok(("nabchor", IN_LOCAL_DB.to_owned())),
                    Err(msgid) => Err(NotTaken::Said(lang.t(msgid).to_owned())),
                },
            )
        }
    }
}

/// The offer `id`, as sent, and who sent it; None if it is gone (taken,
/// declined, its rabbit out of the family).
async fn offer(db: &Client, id: i32) -> Result<Option<(Offer, String)>, AppError> {
    Ok(offers(db)
        .await?
        .into_iter()
        .find(|kept| kept.id == id)
        .map(|kept| (kept.offer, kept.from)))
}

async fn forget_offer(db: &Client, id: i32) -> Result<(), AppError> {
    db.execute("DELETE FROM nabwarrend_offer WHERE id = $1", &[&id])
        .await?;
    Ok(())
}

/// The offer of a form (`id`), or the answer that says it is gone.
async fn offer_of(
    app: &App,
    lang: Lang,
    form: &HashMap<String, String>,
) -> Result<Result<(i32, Offer, String), Response>, AppError> {
    let Some(id) = form_id(form) else {
        return Ok(Err(json_error(
            StatusCode::BAD_REQUEST,
            "id: the number of an offer",
        )));
    };
    let db = app.db.client().await?;
    Ok(match offer(&db, id).await? {
        Some((offer, from)) => Ok((id, offer, from)),
        None => Err(json_error(
            StatusCode::NOT_FOUND,
            lang.t("This offer is no longer here: reload the page."),
        )),
    })
}

/// POST `/rfid/offers/accept` (`id`; `uid` and `picture`, the tag read on
/// the nose: absent, only added to the lists; `name`, the name chosen when
/// the offered one is taken): the offer goes on the tag, remembered by the
/// rabbit, then is forgotten. `status`: ok, `taken` (with the `name`
/// proposed) or error (`message`); a refusal keeps the offer.
pub async fn accept(
    State(app): State<Arc<App>>,
    Form(form): Form<HashMap<String, String>>,
) -> Result<Response, AppError> {
    let lang = page_lang(&app).await;
    let (id, offer, from) = match offer_of(&app, lang, &form).await? {
        Ok(found) => found,
        Err(answer) => return Ok(answer),
    };
    let field = |name: &str| form.get(name).map(|value| value.trim());
    let uid = field("uid").filter(|uid| !uid.is_empty());
    if uid.is_some_and(|uid| !nabtags::valid_uid(uid)) {
        return Ok(json_error(StatusCode::BAD_REQUEST, "uid: invalid"));
    }
    let picture = match field("picture").unwrap_or("255").parse::<u8>() {
        Ok(picture) => picture,
        Err(_) => return Ok(json_error(StatusCode::BAD_REQUEST, "picture: 0 to 255")),
    };
    let name = field("name").filter(|name| !name.is_empty());
    let db = app.db.client().await?;
    // Checked by nabz already; again, as the lists of this rabbit take it.
    let refused = if offer.url().is_some_and(leads_home) {
        Some("This offer cannot be taken: it leads to the home network. It was removed.")
    } else if !offer.valid() {
        Some("This offer cannot be taken: this rabbit does not accept it. It was removed.")
    } else {
        None
    };
    if let Some(refused) = refused {
        tracing::warn!(kind = offer.kind(), "offer of the family refused");
        forget_offer(&db, id).await?;
        return Ok(json_error(StatusCode::BAD_REQUEST, lang.t(refused)));
    }
    // The tag refused (its file unreadable, 200 tags): refused before
    // anything is added to the lists.
    if let Some(uid) = uid
        && let Err(msgid) = rfid::can_remember(&app, uid).await
    {
        return Ok(json_error(StatusCode::CONFLICT, lang.t(msgid)));
    }
    let (application, data) = match take(&app, lang, &offer, &from, name, uid).await? {
        Ok(tag) => tag,
        Err(NotTaken::Taken(proposed)) => {
            // The button pressed again: the same, with a tag or without.
            let button = match uid {
                Some(_) => lang.t("Put on a tag"),
                None => add_label(lang, &offer),
            };
            let msgid = match offer {
                Offer::Podcast { .. } => {
                    "You already have a podcast with this name. Keep the name proposed or change it, then press %(button)s again."
                }
                _ => {
                    "You already have a radio with this name. Keep the name proposed or change it, then press %(button)s again."
                }
            };
            let message = interpolate(lang.t(msgid), &[("button", button)]);
            return Ok(axum::Json(
                json!({"status": "taken", "name": proposed, "message": message}),
            )
            .into_response());
        }
        Err(NotTaken::Said(message)) => {
            return Ok(json_error(StatusCode::CONFLICT, &message));
        }
    };
    if let Some(uid) = uid {
        let tag = nabtags::Tag {
            app: application.to_owned(),
            picture,
            data,
        };
        if let Err(msgid) = rfid::remember_tag(&app, uid.to_owned(), tag, None).await {
            return Ok(json_error(StatusCode::CONFLICT, lang.t(msgid)));
        }
    }
    forget_offer(&db, id).await?;
    tracing::info!(
        kind = offer.kind(),
        tag = uid.is_some(),
        "offer of the family taken"
    );
    Ok(json_ok(json!({})))
}

/// POST `/rfid/offers/decline` (`id`): the offer is forgotten.
pub async fn decline(
    State(app): State<Arc<App>>,
    Form(form): Form<HashMap<String, String>>,
) -> Result<Response, AppError> {
    let lang = page_lang(&app).await;
    let id = match offer_of(&app, lang, &form).await? {
        Ok((id, _, _)) => id,
        // Gone already: what was asked is done.
        Err(_) => return Ok(json_ok(json!({}))),
    };
    forget_offer(&*app.db.client().await?, id).await?;
    Ok(json_ok(json!({})))
}

// ---- Sent.

/// What the tag of `event` (a tag just read) plays that may be shared:
/// `{type, ref}` (the request nabz reads) and `what` (« The radio “FIP” »);
/// without a family, `{alone: true}` (the page says how to have one); None
/// for the others.
pub async fn shareable(app: &App, event: &Value) -> Option<Value> {
    let (uid, application) = (event["uid"].as_str()?, event["app"].as_str()?);
    if !["nabradio", "nabpodcastd", "nablibrivox", "nabchor"].contains(&application) {
        return None;
    }
    let data = event["data"].as_str().unwrap_or_default();
    let db = app.db.client().await.ok()?;
    if db.query(OTHERS, &[]).await.ok()?.is_empty() {
        return Some(json!({"alone": true}));
    }
    let (kind, reference, title) = match application {
        "nabradio" => {
            let id = tags::radio_of_tag(&db, uid).await.ok()??;
            let title = named(&db, "SELECT name FROM nabradio_station WHERE id = $1", id).await?;
            ("radio", id.to_string(), title)
        }
        "nabpodcastd" => {
            let id = data.trim().parse::<i32>().ok()?;
            let title = named(&db, "SELECT name FROM nabpodcastd_feed WHERE id = $1", id).await?;
            ("podcast", id.to_string(), title)
        }
        "nablibrivox" => {
            let id = nabtags::librivox_book(Some(data))?;
            let title = named(
                &db,
                "SELECT title FROM nablibrivox_library WHERE id = $1",
                id,
            )
            .await?;
            ("book", id.to_string(), title)
        }
        "nabchor" => {
            let (name, title) = choreographies::of_tag(app, uid).await?;
            ("choreography", name, title)
        }
        _ => return None,
    };
    let lang = page_lang(app).await;
    Some(json!({"type": kind, "ref": reference, "what": what(lang, kind, &title)}))
}

/// The text of the row `id` of a statement (a name, a title), if it is there.
async fn named(db: &Client, statement: &str, id: i32) -> Option<String> {
    db.query_opt(statement, &[&id]).await.ok()??.try_get(0).ok()
}

/// What became of a request to `rabbit` (as the page names it), as the
/// page says it (`share_state`, written by nabz); `waiting`: not read by
/// nabz yet.
fn share_text(lang: Lang, state: &str, rabbit: &str) -> String {
    if state == "sent" {
        return interpolate(
            lang.t("Sent to %(rabbit)s. On the NFC tags page of their rabbit, it can be put on a tag. A rabbit that is off, without Internet or not up to date yet (1.16) will not receive it."),
            &[("rabbit", rabbit)],
        );
    }
    lang.t(match state {
        "waiting" => "Sending…",
        "wait" => "You just sent something to this rabbit: wait a minute, or it would not take it.",
        "stranger" => "This rabbit is no longer in the family: reload the page.",
        "missing" => "This is no longer in the lists of the rabbit.",
        "local" => "This is on the network of your home: another rabbit could not reach it.",
        "secret" => "This podcast has a password in its address: it is not shared.",
        "too_long" => "This choreography is too long to be shared: a few dozen steps at most.",
        "invalid" => "Its name is not accepted by the other rabbits: rename it first.",
        _ => "The rabbit could not send it: check that the Warren row is on, then try again.",
    })
    .to_owned()
}

/// The rabbit a request goes `to` (a member, or `all`), as the page names
/// it.
async fn recipient(db: &Client, lang: Lang, to: &str) -> String {
    if to == "all" {
        return lang.t("the whole family").to_owned();
    }
    family(db, lang)
        .await
        .into_iter()
        .find(|(key, _)| key == to)
        .map_or_else(|| rabbit_name(lang, ""), |(_, name)| name)
}

/// POST `/rfid/share` (`type`, `ref`: what [`shareable`] gave; `to`: a
/// member, or `all`): asks nabz to share it, then the page asks
/// [`share_state`] what became of it.
pub async fn share(
    State(app): State<Arc<App>>,
    Form(form): Form<HashMap<String, String>>,
) -> Result<Response, AppError> {
    let lang = page_lang(&app).await;
    let field = |name: &str| form.get(name).map_or("", |value| value.trim());
    let (kind, reference, to) = (field("type"), field("ref"), field("to"));
    let refused = || json_error(StatusCode::BAD_REQUEST, "type, ref, to: missing or wrong");
    if !Offer::KINDS.contains(&kind)
        || reference.is_empty()
        || reference.len() > nabchor::MAX_NAME
        || !reference
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
    {
        return Ok(refused());
    }
    let db = app.db.client().await?;
    let family = family(&db, lang).await;
    if to != "all" && !family.iter().any(|(key, _)| key == to) {
        return Ok(json_error(
            StatusCode::CONFLICT,
            &share_text(lang, "stranger", ""),
        ));
    }
    let request = json!({"type": kind, "ref": reference, "to": to}).to_string();
    db.execute(
        "UPDATE nabwarrend_config SET share_request = $1, share_asked = now(), \
         share_state = 'waiting' WHERE id = 1",
        &[&request],
    )
    .await?;
    app.privileged.reload("nabwarrend").await;
    Ok(json_ok(json!({"message": share_text(lang, "waiting", "")})))
}

/// GET `/rfid/share` (`to`: the rabbit chosen, to name it): what became of
/// the last request, `{state, message}`.
pub async fn share_state(
    State(app): State<Arc<App>>,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Response, AppError> {
    let lang = page_lang(&app).await;
    let db = app.db.client().await?;
    let state: String = db
        .query_one(
            "SELECT share_state FROM nabwarrend_config WHERE id = 1",
            &[],
        )
        .await?
        .try_get(0)?;
    let rabbit = recipient(&db, lang, query.get("to").map_or("", String::as_str)).await;
    Ok(json_ok(
        json!({"state": state, "message": share_text(lang, &state, &rabbit)}),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The section « Received from the family », then each way an offer
    /// goes: a radio already in the list taken again, a podcast whose name
    /// is taken, a book that waits, an address of the house refused, a
    /// choreography saved once; and the button that shares a tag.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn offres_de_la_famille_postgres() -> anyhow::Result<()> {
        use crate::app::tests::{TestApp, body_json, body_text};
        use axum::body::Body;
        let base = std::env::var("NABWEB_TEST_DATABASE")?;
        let mut db = crate::migrate::tests::scratch_database("nabz_offres").await?;
        crate::migrate::migrate(&mut db).await?;
        let (me, leo, gone) = ("a".repeat(64), "b".repeat(64), "c".repeat(64));
        db.execute(
            "UPDATE nabwarrend_config SET enabled = true, public_key = $1 WHERE id = 1",
            &[&me],
        )
        .await?;
        let mamie = "d".repeat(64);
        for (key, name, present) in [
            (&me, "Moi", true),
            (&leo, "Léo", true),
            (&mamie, "Mamie", true),
            (&gone, "Parti", false),
        ] {
            db.execute(
                "INSERT INTO nabwarrend_member VALUES ($1, $2, $3, 1)",
                &[key, &name, &present],
            )
            .await?;
        }
        db.batch_execute(
            "INSERT INTO nabradio_station (name, url) VALUES ('Ma FIP', 'https://radio.example.org/fip.mp3'); \
             INSERT INTO nabpodcastd_feed (name, url) VALUES ('Pompon', 'https://podcast.example.org/autre'); \
             INSERT INTO nablibrivox_book (id, title, authors, language, seconds, chapters, genres, \
             url, words, title_words, copied_at) VALUES (47, 'Les Misérables', 'Victor Hugo', \
             'French', 3600, 12, '{}', '', 'les miserables victor hugo', 'les miserables', now())",
        )
        .await?;
        let offers = [
            (
                &leo,
                r#"{"type":"radio","name":"FIP","url":"https://radio.example.org/fip.mp3"}"#,
            ),
            (
                &leo,
                r#"{"type":"podcast","name":"Pompon","url":"https://podcast.example.org/rss"}"#,
            ),
            (
                &gone,
                r#"{"type":"radio","name":"Partie","url":"https://radio.example.org/x.mp3"}"#,
            ),
            (
                &leo,
                r#"{"type":"radio","name":"Maison","url":"http://2130706433/flux"}"#,
            ),
            (
                &leo,
                r#"{"type":"book","id":47,"title":"Le Petit Prince","language":"French"}"#,
            ),
            (
                &leo,
                r#"{"type":"choreography","title":"Fête","choreography":{"tempo_ms":100,"steps":[{"ticks":1}]}}"#,
            ),
        ];
        let mut ids = Vec::new();
        for (sender, payload) in offers {
            let row = db
                .query_one(
                    "INSERT INTO nabwarrend_offer (sender, payload) VALUES ($1, $2) RETURNING id",
                    &[sender, &payload],
                )
                .await?;
            ids.push(row.try_get::<_, i32>(0)?);
        }
        let test = TestApp::new(|settings| {
            settings.database = format!("{base} dbname=nabz_offres");
        })?;
        // The folder of the remembered tags, as on the rabbit.
        std::fs::create_dir_all(
            test.directory
                .path()
                .join(nabtags::FILE)
                .parent()
                .ok_or_else(|| anyhow::anyhow!("folder"))?,
        )?;
        let post = |uri: &str, body: String| -> anyhow::Result<axum::extract::Request> {
            Ok(test
                .request("POST", uri)?
                .header("content-type", "application/x-www-form-urlencoded")
                .body(Body::from(body))?)
        };
        let page = body_text(test.get("/rfid/").await?).await?;
        assert!(
            page.contains("Reçu de la famille")
                && page.contains("La radio « FIP »")
                && page.contains("Envoyé par Léo le ")
                && page.contains("Adresse : radio.example.org")
                && page.contains("Refuser la radio « FIP » ?")
                && !page.contains("Partie"),
            "{page}"
        );
        // A book is shown as the catalogue of this rabbit names it: the
        // book added, whatever title the sender gave.
        assert!(
            page.contains("Le livre audio « Les Misérables »") && !page.contains("Petit Prince"),
            "{page}"
        );
        // The rabbit chosen first is a member, never the whole family.
        let members_at = page.find(&format!("value=\"{leo}\"")).unwrap_or(usize::MAX);
        let all_at = page.find("value=\"all\"").unwrap_or(0);
        assert!(members_at < all_at, "{page}");
        let home = body_text(test.get("/").await?).await?;
        assert!(home.contains("/rfid/#offers"), "{home}");
        // The radio: its address is in the list already, taken again.
        let taken = body_json(
            test.send(post("/rfid/offers/accept", format!("id={}", ids[0]))?)
                .await?,
        )
        .await?;
        assert_eq!(taken["status"], "ok", "{taken}");
        let radios: i64 = db
            .query_one("SELECT count(*) FROM nabradio_station", &[])
            .await?
            .try_get(0)?;
        assert_eq!(radios, 1);
        // The podcast: its name is taken, another proposed, then chosen;
        // on a tag, remembered by the rabbit.
        let body = format!("id={}&uid=d0%3A02&picture=7", ids[1]);
        let proposed = body_json(
            test.send(post("/rfid/offers/accept", body.clone())?)
                .await?,
        )
        .await?;
        assert_eq!(proposed["status"], "taken", "{proposed}");
        assert_eq!(proposed["name"], "Pompon (Léo)");
        assert!(
            proposed["message"]
                .as_str()
                .unwrap_or_default()
                .contains("Vous avez déjà un podcast de ce nom. Gardez le nom proposé ou changez-le, puis appuyez de nouveau sur Mettre sur un tag."),
            "{proposed}"
        );
        let chosen = body_json(
            test.send(post(
                "/rfid/offers/accept",
                format!("{body}&name=Pompon+de+L%C3%A9o"),
            )?)
            .await?,
        )
        .await?;
        assert_eq!(chosen["status"], "ok", "{chosen}");
        let row = db
            .query_one(
                "SELECT id, elsewhere FROM nabpodcastd_feed WHERE name = 'Pompon de Léo'",
                &[],
            )
            .await?;
        let feed: i32 = row.try_get(0)?;
        // From the family: its feed read by the Internet only (nabz); the
        // one of the card, not.
        assert!(row.try_get::<_, bool>(1)?);
        let elsewhere: bool = db
            .query_one(
                "SELECT elsewhere FROM nabpodcastd_feed WHERE name = 'Pompon'",
                &[],
            )
            .await?
            .try_get(0)?;
        assert!(!elsewhere);
        let remembered = std::fs::read_to_string(test.directory.path().join(nabtags::FILE))?;
        let remembered =
            nabtags::Remembered::parse(&remembered).ok_or_else(|| anyhow::anyhow!("tags"))?;
        let tag = &remembered.tags["d0:02"];
        assert_eq!(
            (tag.app.as_str(), tag.picture, tag.data.as_str()),
            ("nabpodcastd", 7, feed.to_string().as_str())
        );
        // A member gone: its offer is not there; an address of the house:
        // refused, and forgotten.
        let gone_offer = test
            .send(post("/rfid/offers/accept", format!("id={}", ids[2]))?)
            .await?;
        assert_eq!(gone_offer.status(), StatusCode::NOT_FOUND);
        let home_address = test
            .send(post("/rfid/offers/accept", format!("id={}", ids[3]))?)
            .await?;
        assert_eq!(home_address.status(), StatusCode::BAD_REQUEST);
        let said = body_json(home_address).await?;
        assert!(
            said["message"]
                .as_str()
                .unwrap_or_default()
                .contains("il mène au réseau de la maison. Il a été retiré."),
            "{said}"
        );
        // The book: the audio books are off; the offer waits.
        let book = test
            .send(post("/rfid/offers/accept", format!("id={}", ids[4]))?)
            .await?;
        assert_eq!(book.status(), StatusCode::CONFLICT);
        let said = body_json(book).await?;
        assert!(
            said["message"]
                .as_str()
                .unwrap_or_default()
                .contains("Activez d'abord les livres audio"),
            "{said}"
        );
        // The choreography: saved under a name made of its title.
        let dance = body_json(
            test.send(post("/rfid/offers/accept", format!("id={}", ids[5]))?)
                .await?,
        )
        .await?;
        assert_eq!(dance["status"], "ok", "{dance}");
        assert!(
            test.directory
                .path()
                .join(nabchor::LIBRARY)
                .join("fete.json")
                .exists()
        );
        let left: Vec<i32> = db
            .query("SELECT id FROM nabwarrend_offer ORDER BY id", &[])
            .await?
            .iter()
            .map(|row| row.try_get(0))
            .collect::<Result<_, _>>()?;
        assert_eq!(left, [ids[2], ids[4]]);
        // Declined: forgotten; declined again: nothing to say.
        for _ in 0..2 {
            let declined = test
                .send(post("/rfid/offers/decline", format!("id={}", ids[4]))?)
                .await?;
            assert_eq!(declined.status(), StatusCode::OK);
        }
        // Shared: the request for nabz, then what became of it.
        let shared = test
            .send(post("/rfid/share", format!("type=radio&ref=1&to={leo}"))?)
            .await?;
        assert_eq!(shared.status(), StatusCode::OK);
        let row = db
            .query_one(
                "SELECT share_request, share_asked IS NOT NULL, share_state FROM nabwarrend_config",
                &[],
            )
            .await?;
        let request: serde_json::Value = serde_json::from_str(&row.try_get::<_, String>(0)?)?;
        assert_eq!(request, json!({"type": "radio", "ref": "1", "to": leo}));
        assert!(row.try_get::<_, bool>(1)?);
        assert_eq!(row.try_get::<_, String>(2)?, "waiting");
        let state = body_json(test.get("/rfid/share").await?).await?;
        assert_eq!(
            (state["state"].as_str(), state["message"].as_str()),
            (Some("waiting"), Some("Envoi…"))
        );
        // Sent: what the page says names the rabbit.
        db.execute("UPDATE nabwarrend_config SET share_state = 'sent'", &[])
            .await?;
        for (to, named) in [(leo.as_str(), "à Léo."), ("all", "à toute la famille.")] {
            let state = body_json(test.get(&format!("/rfid/share?to={to}")).await?).await?;
            assert!(
                state["message"]
                    .as_str()
                    .unwrap_or_default()
                    .starts_with(&format!("C'est envoyé {named}")),
                "{state}"
            );
        }
        for (body, status) in [
            (format!("type=radio&ref=1&to={gone}"), StatusCode::CONFLICT),
            (
                format!("type=webhook&ref=1&to={leo}"),
                StatusCode::BAD_REQUEST,
            ),
            (
                format!("type=choreography&ref=..%2Fetc&to={leo}"),
                StatusCode::BAD_REQUEST,
            ),
            ("type=radio&ref=1&to=all".to_owned(), StatusCode::OK),
        ] {
            assert_eq!(
                test.send(post("/rfid/share", body.clone())?)
                    .await?
                    .status(),
                status,
                "{body}"
            );
        }
        Ok(())
    }

    #[test]
    fn names_proposed() {
        assert_eq!(other_name("FIP", "Léo", 60), "FIP (Léo)");
        let long = "a".repeat(60);
        let proposed = other_name(&long, "Mamie", 60);
        assert_eq!(proposed.chars().count(), 60);
        assert!(proposed.ends_with(" (Mamie)"));
        // A rabbit of a long name: still within the list's limit.
        assert_eq!(other_name("FIP", &"b".repeat(80), 60).chars().count(), 60);
        // A rabbit without a name, as the page names it.
        assert_eq!(
            other_name("FIP", &rabbit_name(Lang::French, ""), 60),
            "FIP (Un lapin sans nom)"
        );
    }

    /// A radio of the family is tried by the Internet only, from the
    /// acceptance to the list: an address of the house (`fetch::TEST_HOME`),
    /// by its name or by a redirection, is refused and the offer waits; one
    /// of the Internet is added, and a second « FIP » elsewhere is proposed
    /// another name, then added under it. Two offers of the same podcast
    /// accepted at once make one podcast, and neither is told « taken ».
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn radio_de_la_famille_par_internet_seulement_postgres() -> anyhow::Result<()> {
        use crate::app::tests::{TestApp, body_json};
        use axum::body::Body;
        let base = std::env::var("NABWEB_TEST_DATABASE")?;
        let mut db = crate::migrate::tests::scratch_database("nabz_offres_internet").await?;
        crate::migrate::migrate(&mut db).await?;
        let (me, leo) = ("a".repeat(64), "b".repeat(64));
        db.execute(
            "UPDATE nabwarrend_config SET enabled = true, public_key = $1 WHERE id = 1",
            &[&me],
        )
        .await?;
        for (key, name) in [(&me, "Moi"), (&leo, "Léo")] {
            db.execute(
                "INSERT INTO nabwarrend_member VALUES ($1, $2, true, 1)",
                &[key, &name],
            )
            .await?;
        }
        let sound = || async { ([("content-type", "audio/mpeg")], vec![0xFFu8, 0xFB]) };
        let house = crate::http::tests::serve_at(
            crate::fetch::TEST_HOME,
            axum::Router::new().fallback(sound),
        )
        .await?;
        let port_of = |address: &str| address.rsplit(':').next().unwrap_or_default().to_owned();
        let house_port = port_of(&house);
        let to_house = format!("http://radio.maison.test:{house_port}/fip.mp3");
        let internet = crate::http::tests::serve(
            axum::Router::new()
                .route(
                    "/maison",
                    axum::routing::get(move || async move {
                        axum::response::Redirect::temporary(&to_house)
                    }),
                )
                .fallback(sound),
        )
        .await?;
        let internet_port = port_of(&internet);
        let radio = |name: &str, url: String| {
            json!({"type": "radio", "name": name, "url": url}).to_string()
        };
        let podcast = |name: &str| {
            json!({"type": "podcast", "name": name, "url": "https://podcast.example.org/rss"})
                .to_string()
        };
        let offers = [
            radio(
                "Maison",
                format!("http://radio.maison.test:{house_port}/fip.mp3"),
            ),
            radio(
                "Redirigée",
                format!("http://radio.internet.test:{internet_port}/maison"),
            ),
            radio(
                "FIP",
                format!("http://radio.internet.test:{internet_port}/fip.mp3"),
            ),
            radio(
                "FIP",
                format!("http://radio.internet.test:{internet_port}/autre.mp3"),
            ),
            podcast("Pompon"),
            podcast("Pompon bis"),
        ];
        let mut ids = Vec::new();
        for payload in &offers {
            let row = db
                .query_one(
                    "INSERT INTO nabwarrend_offer (sender, payload) VALUES ($1, $2) RETURNING id",
                    &[&leo, payload],
                )
                .await?;
            ids.push(row.try_get::<_, i32>(0)?);
        }
        let test = TestApp::new(|settings| {
            settings.database = format!("{base} dbname=nabz_offres_internet");
        })?;
        let post = |body: String| -> anyhow::Result<axum::extract::Request> {
            Ok(test
                .request("POST", "/rfid/offers/accept")?
                .header("content-type", "application/x-www-form-urlencoded")
                .body(Body::from(body))?)
        };
        for id in &ids[..2] {
            let refused = test.send(post(format!("id={id}"))?).await?;
            assert_eq!(refused.status(), StatusCode::CONFLICT);
            let said = body_json(refused).await?;
            assert!(
                said["message"]
                    .as_str()
                    .unwrap_or_default()
                    .starts_with("La radio ne répond pas en ce moment"),
                "{said}"
            );
        }
        let count = |table: &'static str| {
            let db = &db;
            async move {
                db.query_one(&format!("SELECT count(*) FROM {table}"), &[])
                    .await?
                    .try_get::<_, i64>(0)
                    .map_err(anyhow::Error::from)
            }
        };
        assert_eq!(count("nabradio_station").await?, 0);
        assert_eq!(count("nabwarrend_offer").await?, 6);
        let fip = body_json(test.send(post(format!("id={}", ids[2]))?).await?).await?;
        assert_eq!(fip["status"], "ok", "{fip}");
        let other = body_json(test.send(post(format!("id={}", ids[3]))?).await?).await?;
        assert_eq!(
            (other["status"].as_str(), other["name"].as_str()),
            (Some("taken"), Some("FIP (Léo)"))
        );
        let named = body_json(
            test.send(post(format!("id={}&name=FIP+(L%C3%A9o)", ids[3]))?)
                .await?,
        )
        .await?;
        assert_eq!(named["status"], "ok", "{named}");
        let names: Vec<String> = db
            .query("SELECT name FROM nabradio_station ORDER BY id", &[])
            .await?
            .iter()
            .map(|row| row.try_get(0))
            .collect::<Result<_, _>>()?;
        assert_eq!(names, ["FIP", "FIP (Léo)"]);
        // Two tabs at once, the same podcast offered twice.
        let (first, second) = tokio::join!(
            test.send(post(format!("id={}", ids[4]))?),
            test.send(post(format!("id={}", ids[5]))?)
        );
        for answer in [first?, second?] {
            let answer = body_json(answer).await?;
            assert_eq!(answer["status"], "ok", "{answer}");
        }
        assert_eq!(count("nabpodcastd_feed").await?, 1);
        Ok(())
    }

    #[test]
    fn texts_of_the_offers() {
        let radio = Offer::Radio {
            name: "FIP".to_owned(),
            url: "https://radio.example.org/fip.mp3".to_owned(),
        };
        assert_eq!(
            what(Lang::English, radio.kind(), radio.title()),
            "The radio “FIP”"
        );
        assert_eq!(
            what(Lang::French, "book", "Les Misérables"),
            "Le livre audio « Les Misérables »"
        );
        assert_eq!(add_label(Lang::French, &radio), "Ajouter à mes radios");
        assert_eq!(rabbit_name(Lang::French, ""), "Un lapin sans nom");
        for state in [
            "waiting", "sent", "wait", "stranger", "missing", "local", "secret", "too_long",
            "invalid", "none",
        ] {
            assert_ne!(
                share_text(Lang::French, state, "Léo"),
                share_text(Lang::English, state, "Léo"),
                "{state}"
            );
        }
    }
}
