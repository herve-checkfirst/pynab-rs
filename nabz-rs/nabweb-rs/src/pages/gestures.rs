//! The card of the gestures, a section of the Rabbit page (new in nabz
//! 1.12): what each gesture of the accelerometer does, one list per
//! gesture, "Nothing" at first. Kept in `nabd_gesture` (migration 0013),
//! one row per gesture that does something; nabd-rs reads it again at the
//! `config-update` sent after each save, and does the action (PROTOCOL.md,
//! `gesture_event`). The page shows the gesture recognised live
//! (`/nabz/live`, nabz.js).
//!
//! Below the lists (new in nabz 1.14), how the gestures are recognised: a
//! sensitivity for the tilts, one for the taps, left and right swapped, and
//! back to the default setting. Kept in `nabd_gesture_tuning` (migration
//! 0016), read again by nabd-rs at the `config-update` of its slot.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use askama::Template;
use axum::Extension;
use axum::extract::{Form, State};
use axum::http::StatusCode;
use axum::response::Response;
use nabclient::gestures::{Sensitivity, Tuning};
use tokio_postgres::Client;

use crate::app::{App, AppError, html, json_error};
use crate::auth::Session;
use crate::i18n::Lang;

/// A gesture as the page shows it.
pub struct Shown {
    /// Its name in `gesture_event` (`nabclient::gestures::GESTURES`).
    pub name: &'static str,
    /// What the person does, facing the rabbit (msgid).
    pub label: &'static str,
    /// How, when the label does not say it all (msgid).
    pub note: Option<&'static str>,
    /// Its pictogram (`gestures.html`).
    pub picture: &'static str,
}

/// The gestures, in the order of the page, named from the point of view of
/// the person facing the rabbit: its right is your left, so `tilt_right`
/// (nabd-rs names them as the chip sees them, `x` negative for `tilt_left`)
/// is "Tilt it to your left". The one table to change if, on a real rabbit,
/// tilting it to your left shows "Tilt it to your right" on most rabbits:
/// swap the names `tilt_left` and `tilt_right` here (for one rabbit, the
/// box "Swap left and right" of the page does it).
pub const SHOWN: [Shown; 6] = [
    Shown {
        name: "tilt_right",
        label: "Tilt it to your left",
        note: None,
        picture: "left",
    },
    Shown {
        name: "tilt_left",
        label: "Tilt it to your right",
        note: None,
        picture: "right",
    },
    Shown {
        name: "tilt_forward",
        label: "Tilt it towards you",
        note: None,
        picture: "towards",
    },
    Shown {
        name: "tilt_back",
        label: "Tilt it away from you",
        note: None,
        picture: "away",
    },
    Shown {
        name: "tap",
        label: "Tap once",
        note: Some("A small tap on its head or its back, the rabbit standing still."),
        picture: "tap",
    },
    Shown {
        name: "double_tap",
        label: "Tap twice",
        note: Some("Two quick small taps."),
        picture: "double",
    },
];

/// What each action does, as the lists say it (msgid), in the order of
/// `nabclient::gestures::ACTIONS`.
pub const ACTION_LABELS: [(&str, &str); 11] = [
    ("heure", "Tell the time"),
    ("meteo", "Tell today's weather"),
    ("meteo_demain", "Tell tomorrow's weather"),
    ("pollution", "Tell the air quality"),
    (
        "radio",
        "Play the radio (the first favourite, otherwise the first of the list)",
    ),
    ("surprise", "Play a mood"),
    ("taichi", "Do the tai chi"),
    ("dodo", "Go to sleep"),
    ("dis_moi", "Answer like the Magic 8 Ball"),
    ("climate", "Tell the temperature of the room"),
    ("ears_home", "Recalibrate the ears (a full turn each)"),
];

/// The levels of the tilts, as their list says them (msgid), in the order
/// of [`Sensitivity::ALL`].
const TILT_LEVELS: [&str; 3] = [
    "Low: tilt it further",
    "Normal (recommended)",
    "High: a small tilt is enough",
];

/// The levels of the taps, the same way.
const TAP_LEVELS: [&str; 3] = [
    "Low: tap a little harder",
    "Normal (recommended)",
    "High: a light tap is enough",
];

/// How the gestures are recognised, as saved (no row: the default).
pub async fn tuning(db: &Client) -> Result<Tuning, tokio_postgres::Error> {
    let rows = db
        .query(
            "SELECT tilt, tap, swap_sides FROM nabd_gesture_tuning WHERE id = 1",
            &[],
        )
        .await?;
    Ok(match rows.first() {
        Some(row) => Tuning::of_columns(row.try_get(0)?, row.try_get(1)?, row.try_get(2)?),
        None => Tuning::default(),
    })
}

/// The action chosen for each gesture that does something: (gesture,
/// action), as saved (an action of a newer version included).
pub async fn chosen(db: &Client) -> Result<BTreeMap<String, String>, tokio_postgres::Error> {
    let rows = db
        .query("SELECT gesture, action FROM nabd_gesture", &[])
        .await?;
    rows.iter()
        .map(|row| Ok((row.try_get(0)?, row.try_get(1)?)))
        .collect()
}

/// A choice of a list.
struct Choice {
    value: &'static str,
    label: &'static str,
    selected: bool,
}

/// A row of the card: a gesture and its list.
struct Row {
    name: &'static str,
    label: &'static str,
    note: Option<&'static str>,
    picture: &'static str,
    choices: Vec<Choice>,
}

/// The choices of a list of levels, `current` selected.
fn levels(lang: Lang, labels: [&'static str; 3], current: Sensitivity) -> Vec<Choice> {
    Sensitivity::ALL
        .into_iter()
        .zip(labels)
        .map(|(level, label)| Choice {
            value: level.name(),
            label: lang.t(label),
            selected: level == current,
        })
        .collect()
}

#[derive(Template)]
#[template(path = "nabd/gestures.html")]
struct Card {
    lang: Lang,
    csrf_token: String,
    rows: Vec<Row>,
    /// Put to sleep by a gesture: the card says how to wake it up.
    sleep_chosen: bool,
    tilt_levels: Vec<Choice>,
    tap_levels: Vec<Choice>,
    swap_sides: bool,
    /// The tuning is the default one: nothing to reset.
    default_tuning: bool,
}

fn rows(lang: Lang, chosen: &BTreeMap<String, String>) -> Vec<Row> {
    SHOWN
        .iter()
        .map(|shown| {
            let current = chosen.get(shown.name).map_or("", String::as_str);
            // An action unknown here (a newer version): "Nothing", as nabd-rs.
            let nothing = Choice {
                value: "",
                label: lang.t("Nothing"),
                selected: nabclient::gestures::action(current).is_none(),
            };
            let actions = ACTION_LABELS.iter().map(|&(value, label)| Choice {
                value,
                label: lang.t(label),
                selected: value == current,
            });
            Row {
                name: shown.name,
                label: lang.t(shown.label),
                note: shown.note.map(|note| lang.t(note)),
                picture: shown.picture,
                choices: std::iter::once(nothing).chain(actions).collect(),
            }
        })
        .collect()
}

async fn render(app: &App, session: &Session, db: &Client) -> Result<Response, AppError> {
    let chosen = chosen(db).await?;
    let tuning = tuning(db).await?;
    let card = app.card(session).await?;
    let lang = card.lang;
    let settings = Card {
        lang,
        rows: rows(lang, &chosen),
        csrf_token: card.csrf_token,
        sleep_chosen: chosen.values().any(|action| action == "dodo"),
        tilt_levels: levels(lang, TILT_LEVELS, tuning.tilt),
        tap_levels: levels(lang, TAP_LEVELS, tuning.tap),
        swap_sides: tuning.swap_sides,
        default_tuning: tuning == Tuning::default(),
    };
    html(&settings, &card.locale)
}

/// GET: the card.
pub async fn settings(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
) -> Result<Response, AppError> {
    render(&app, &session, &*app.db.client().await?).await
}

/// The actions of a form: a field per gesture, its action or "" for
/// nothing; a gesture left out keeps its action. An error, saying why, for
/// a gesture or an action that is not one.
fn read_form(form: &HashMap<String, String>) -> Result<Vec<(&'static str, &str)>, String> {
    let mut actions = Vec::new();
    for (field, action) in form {
        if field == "csrfmiddlewaretoken" {
            continue;
        }
        let Some(gesture) = nabclient::gestures::gesture(field) else {
            return Err(format!("{field}: not a gesture"));
        };
        if !action.is_empty() && nabclient::gestures::action(action).is_none() {
            return Err(format!("{field}: not an action"));
        }
        actions.push((gesture, action.as_str()));
    }
    Ok(actions)
}

/// The tuning of a form (`action=tuning`): `tilt` and `tap`, a level each,
/// and `swap_sides`, `true` or `false` (left out: `false`). An error, saying
/// why, for a value that is not one.
fn read_tuning(form: &HashMap<String, String>) -> Result<Tuning, String> {
    let level = |field: &str| {
        form.get(field)
            .and_then(|name| Sensitivity::parse(name))
            .ok_or_else(|| format!("{field}: not a level"))
    };
    let swap_sides = match form.get("swap_sides").map(String::as_str) {
        None | Some("false") => false,
        Some("true") => true,
        Some(_) => return Err("swap_sides: neither true nor false".to_owned()),
    };
    Ok(Tuning {
        tilt: level("tilt")?,
        tap: level("tap")?,
        swap_sides,
    })
}

/// POST: the actions of the gestures of the form, then nabd-rs reads them
/// again. Each list sends the whole form (`data-autosave`). With
/// `action=tuning`, how they are recognised ([`read_tuning`]);
/// `action=reset`, the default tuning.
pub async fn save(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
    Form(mut form): Form<HashMap<String, String>>,
) -> Result<Response, AppError> {
    let tuned = match form.remove("action").as_deref() {
        None => None,
        Some("tuning") => match read_tuning(&form) {
            Ok(tuning) => Some(tuning),
            Err(refusal) => return Ok(json_error(StatusCode::BAD_REQUEST, &refusal)),
        },
        Some("reset") => Some(Tuning::default()),
        Some(other) => {
            return Ok(json_error(
                StatusCode::BAD_REQUEST,
                &format!("{other}: not an action of this card"),
            ));
        }
    };
    let db = app.db.client().await?;
    if let Some(tuning) = tuned {
        db.execute(
            "INSERT INTO nabd_gesture_tuning (id, tilt, tap, swap_sides) VALUES (1, $1, $2, $3) \
             ON CONFLICT (id) DO UPDATE SET tilt = EXCLUDED.tilt, tap = EXCLUDED.tap, \
             swap_sides = EXCLUDED.swap_sides",
            &[&tuning.tilt.name(), &tuning.tap.name(), &tuning.swap_sides],
        )
        .await?;
        app.nabd.config_update("gesture_tuning").await;
        return render(&app, &session, &db).await;
    }
    let actions = match read_form(&form) {
        Ok(actions) => actions,
        Err(refusal) => return Ok(json_error(StatusCode::BAD_REQUEST, &refusal)),
    };
    for (gesture, action) in actions {
        if action.is_empty() {
            db.execute("DELETE FROM nabd_gesture WHERE gesture = $1", &[&gesture])
                .await?;
        } else {
            db.execute(
                "INSERT INTO nabd_gesture (gesture, action) VALUES ($1, $2) \
                 ON CONFLICT (gesture) DO UPDATE SET action = EXCLUDED.action",
                &[&gesture, &action],
            )
            .await?;
        }
    }
    app.nabd.config_update("gestures").await;
    render(&app, &session, &db).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::{TestApp, body_text};
    use nabclient::gestures::{ACTIONS, GESTURES};

    /// Every gesture sent by nabd-rs is on the page, once; every action has
    /// its label, in the same order; every text has its French.
    #[test]
    fn every_gesture_and_action_shown() {
        let mut names: Vec<&str> = SHOWN.iter().map(|shown| shown.name).collect();
        names.sort_unstable();
        let mut expected = GESTURES.to_vec();
        expected.sort_unstable();
        assert_eq!(names, expected);
        assert_eq!(ACTION_LABELS.map(|(action, _)| action), ACTIONS);
        let texts = SHOWN
            .iter()
            .flat_map(|shown| [Some(shown.label), shown.note])
            .flatten()
            .chain(ACTION_LABELS.iter().map(|(_, label)| *label))
            .chain(TILT_LEVELS)
            .chain(TAP_LEVELS)
            .chain(["Nothing"]);
        for text in texts {
            assert_ne!(Lang::French.t(text), text, "{text}");
        }
    }

    #[test]
    fn forms() {
        let form = |pairs: &[(&str, &str)]| -> HashMap<String, String> {
            pairs
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect()
        };
        let fields = form(&[
            ("csrfmiddlewaretoken", "x"),
            ("tap", "heure"),
            ("tilt_back", ""),
        ]);
        let mut read = read_form(&fields).unwrap_or_default();
        read.sort_unstable();
        assert_eq!(read, [("tap", "heure"), ("tilt_back", "")]);
        assert!(read_form(&form(&[("shake", "heure")])).is_err());
        assert!(read_form(&form(&[("tap", "autre")])).is_err());
        assert!(read_form(&form(&[("tap", "HEURE")])).is_err());
        assert_eq!(read_form(&form(&[])), Ok(vec![]));
    }

    #[test]
    fn tuning_forms() {
        let form = |pairs: &[(&str, &str)]| -> HashMap<String, String> {
            pairs
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect()
        };
        assert_eq!(
            read_tuning(&form(&[
                ("tilt", "low"),
                ("tap", "high"),
                ("swap_sides", "true")
            ])),
            Ok(Tuning {
                tilt: Sensitivity::Low,
                tap: Sensitivity::High,
                swap_sides: true
            })
        );
        assert_eq!(
            read_tuning(&form(&[("tilt", "normal"), ("tap", "normal")])),
            Ok(Tuning::default())
        );
        for refused in [
            form(&[("tap", "normal")]),
            form(&[("tilt", "normal")]),
            form(&[("tilt", "extreme"), ("tap", "normal")]),
            form(&[("tilt", "Normal"), ("tap", "normal")]),
            form(&[("tilt", "normal"), ("tap", "normal"), ("swap_sides", "on")]),
        ] {
            assert!(read_tuning(&refused).is_err(), "{refused:?}");
        }
    }

    /// The lists of levels: one selected, the current one, in their order.
    #[test]
    fn levels_selected() {
        let choices = levels(Lang::English, TAP_LEVELS, Sensitivity::High);
        assert_eq!(
            choices.iter().map(|c| c.value).collect::<Vec<_>>(),
            ["low", "normal", "high"]
        );
        assert_eq!(
            choices.iter().map(|c| c.selected).collect::<Vec<_>>(),
            [false, false, true]
        );
    }

    /// An action unknown here (saved by a newer version) shows "Nothing".
    #[test]
    fn unknown_action_shows_nothing() {
        let chosen = BTreeMap::from([
            ("tap".to_owned(), "temperature".to_owned()),
            ("tilt_back".to_owned(), "radio".to_owned()),
        ]);
        let rows = rows(Lang::English, &chosen);
        let selected = |name: &str| {
            rows.iter()
                .find(|row| row.name == name)
                .and_then(|row| row.choices.iter().find(|choice| choice.selected))
                .map(|choice| choice.value)
        };
        assert_eq!(selected("tap"), Some(""));
        assert_eq!(selected("tilt_back"), Some("radio"));
        assert_eq!(selected("double_tap"), Some(""));
        for row in &rows {
            assert_eq!(row.choices.iter().filter(|c| c.selected).count(), 1);
        }
    }

    /// Nothing at first; a list saved, then cleared with "Nothing"; a
    /// gesture or an action that is not one refused, nothing saved.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn card_postgres() -> anyhow::Result<()> {
        let test = TestApp::with_database(|_| {}).await?;
        let card = body_text(test.get("/nabd/gestures").await?).await?;
        assert_eq!(
            card.matches("<option value=\"\" selected>").count(),
            6,
            "{card}"
        );
        let card = body_text(
            test.post_form("/nabd/gestures", &[("tap", "heure"), ("tilt_back", "dodo")])
                .await?,
        )
        .await?;
        assert!(card.contains("<option value=\"heure\" selected>"), "{card}");
        assert!(card.contains("<option value=\"dodo\" selected>"), "{card}");
        assert!(card.contains("data-sleep-note"), "{card}");
        let db = test.app.db.client().await?;
        assert_eq!(
            chosen(&db).await?,
            BTreeMap::from([
                ("tap".to_owned(), "heure".to_owned()),
                ("tilt_back".to_owned(), "dodo".to_owned()),
            ])
        );
        test.post_form("/nabd/gestures", &[("tilt_back", "")])
            .await?;
        assert_eq!(
            chosen(&db).await?,
            BTreeMap::from([("tap".to_owned(), "heure".to_owned())])
        );
        for refused in [[("shake", "heure")], [("tap", "temperature")]] {
            let response = test.post_form("/nabd/gestures", &refused).await?;
            assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        }
        assert_eq!(chosen(&db).await?.len(), 1);
        Ok(())
    }

    /// The tuning: the default at first (nothing to reset), then saved,
    /// then back to the default; a level that is not one refused, nothing
    /// saved; the actions of the gestures untouched.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn tuning_postgres() -> anyhow::Result<()> {
        let test = TestApp::with_database(|_| {}).await?;
        test.post_form("/nabd/gestures", &[("tap", "heure")])
            .await?;
        let card = body_text(test.get("/nabd/gestures").await?).await?;
        assert!(
            card.contains("<option value=\"normal\" selected>"),
            "{card}"
        );
        assert!(card.contains("data-action=\"reset\""), "{card}");
        assert!(card.contains(" disabled>"), "reset disabled: {card}");
        let tuned = [
            ("action", "tuning"),
            ("tilt", "high"),
            ("tap", "low"),
            ("swap_sides", "true"),
        ];
        let card = body_text(test.post_form("/nabd/gestures", &tuned).await?).await?;
        assert!(card.contains("<option value=\"high\" selected>"), "{card}");
        assert!(card.contains("<option value=\"low\" selected>"), "{card}");
        assert!(card.contains(" checked"), "{card}");
        let db = test.app.db.client().await?;
        let saved = Tuning {
            tilt: Sensitivity::High,
            tap: Sensitivity::Low,
            swap_sides: true,
        };
        assert_eq!(tuning(&db).await?, saved);
        for refused in [
            [("action", "tuning"), ("tilt", "extreme"), ("tap", "low")],
            [("action", "other"), ("tilt", "low"), ("tap", "low")],
        ] {
            let response = test.post_form("/nabd/gestures", &refused).await?;
            assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        }
        assert_eq!(tuning(&db).await?, saved);
        test.post_form("/nabd/gestures", &[("action", "reset")])
            .await?;
        assert_eq!(tuning(&db).await?, Tuning::default());
        // The row gone (by hand): the default, and saved again.
        db.execute("DELETE FROM nabd_gesture_tuning", &[]).await?;
        assert_eq!(tuning(&db).await?, Tuning::default());
        test.post_form("/nabd/gestures", &tuned).await?;
        assert_eq!(tuning(&db).await?, saved);
        assert_eq!(
            chosen(&db).await?,
            BTreeMap::from([("tap".to_owned(), "heure".to_owned())])
        );
        Ok(())
    }
}
