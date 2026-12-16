//! Microphone page (new in nabweb-rs): a step-by-step check of the
//! rabbit's microphone, then the search for its best setting. nabweb-rs
//! has access neither to the sound card nor to the mixer: nabd-rs records
//! and measures each take (`mic_test`), keeps a setting (`mic_apply`) or
//! goes back to the one before (`mic_restore`, PROTOCOL.md). The takes
//! are judged here by the analysis of the kws crate (`kws::micro`).
//!
//! The page's script keeps the measures between its requests: the levels
//! of the silence come back with the speech, the takes of the sweep with
//! the request for the best setting. They are only numbers, judged and
//! shown back to the same browser.

use std::sync::Arc;
use std::time::Duration;

use askama::Template;
use axum::Extension;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use kws::micro::{self, BOOST_MAX, CAPTURE_MAX, Fault, Levels, Report, Verdict};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::app::{
    App, AppError, BUSY, INVALID, JsonBody, NabdRefusal, Page, REFUSED, html, json_error, page_lang,
};
use crate::auth::Session;
use crate::commands::error_tail;
use crate::i18n::{Html, Lang};
use crate::nabd::NabdError;

/// Settings tried by the sweep, (capture, boost), by total gain (+25 to
/// +41 dB): the boost alone is too coarse (+13, +20, +29 dB).
pub const TRIALS: [(u8, u8); 9] = [
    (39, 1),
    (31, 2),
    (23, 3),
    (47, 1),
    (39, 2),
    (31, 3),
    (55, 1),
    (47, 2),
    (39, 3),
];
/// Longest wait for a take: nabd-rs answers within `TAKE_LIMIT` (12 s)
/// plus `SIGNAL_LIMIT` (3 s) of nabd-rs/src/micro.rs; a margin for the
/// connection and the idle lock.
const TAKE_WAIT: Duration = Duration::from_secs(20);
const SETTING_WAIT: Duration = Duration::from_secs(10);
/// Channels of a measure: the card records two.
const MAX_CHANNELS: usize = 2;

/// Gain of a setting, dB: capture from -17.25 dB by 0.75 dB, boost 0, 13,
/// 20 or 29 dB (WM8960).
pub fn gain_db(capture: u8, boost: u8) -> f32 {
    let boost_db = [0.0, 13.0, 20.0, 29.0];
    -17.25 + 0.75 * f32::from(capture) + boost_db.get(usize::from(boost)).copied().unwrap_or(0.0)
}

#[derive(Template)]
#[template(path = "micro.html")]
struct MicroPage {
    page: Page,
    /// `TRIALS` for the script, as JSON.
    trials: String,
}

pub async fn page(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
) -> Result<Response, AppError> {
    let locale = app.locale().await?;
    let page = MicroPage {
        page: app.page(&locale, &session, "/micro/"),
        trials: trials_json(),
    };
    html(&page, &locale)
}

fn trials_json() -> String {
    let trials: Vec<Value> = TRIALS
        .iter()
        .map(|(capture, boost)| json!({"capture": capture, "boost": boost}))
        .collect();
    Value::from(trials).to_string()
}

/// Name of a channel, as the page shows it.
fn channel_name(lang: Lang, channel: usize) -> String {
    match channel {
        0 => lang.t("left (0)").to_owned(),
        1 => lang.t("right (1)").to_owned(),
        other => other.to_string(),
    }
}

/// A verdict as the page shows it: class of its colour (nabz.css), label,
/// explanation.
struct VerdictView {
    colour: &'static str,
    label: &'static str,
    explanation: &'static str,
}

fn verdict_view(verdict: Verdict) -> VerdictView {
    let (colour, label, explanation) = match verdict {
        Verdict::Clear => (
            "ok",
            // Not "Good": translated "Bonne" by the air quality.
            "Clear",
            "The voice is clear, well above the background noise.",
        ),
        Verdict::TooFaint => (
            "warn",
            "Too faint",
            "The voice is too faint, or too close to the background noise: speak closer, or look for the best setting.",
        ),
        Verdict::Saturated => (
            "warn",
            "Saturated",
            "The voice is too loud and gets distorted: look for the best setting.",
        ),
        Verdict::Unusable(Fault::Clipped) => (
            "bad",
            "Unusable",
            "This channel is saturated even in silence: it cannot be used.",
        ),
        Verdict::Unusable(Fault::Offset) => (
            "bad",
            "Unusable",
            "This channel has a large constant offset: it cannot be used.",
        ),
        Verdict::Unusable(Fault::Mute) => ("bad", "Unusable", "This channel records nothing."),
    };
    VerdictView {
        colour,
        label,
        explanation,
    }
}

fn decibels(value: f32) -> String {
    if value <= micro::FLOOR_DBFS {
        "–".to_owned()
    } else {
        format!("{value:.0}")
    }
}

fn percent(share: f32) -> String {
    format!("{:.1} %", share * 100.0)
}

/// One channel in the table of a check.
struct ChannelView {
    name: String,
    noise: String,
    hum: String,
    offset: String,
    silence_clipped: String,
    voice: String,
    peak: String,
    speech_clipped: String,
    snr: String,
    verdict: VerdictView,
}

fn channel_view(lang: Lang, channel: usize, report: &Report) -> ChannelView {
    ChannelView {
        name: channel_name(lang, channel),
        noise: decibels(report.silence.rms_dbfs),
        hum: percent(report.silence.hum),
        offset: percent(report.silence.offset),
        silence_clipped: percent(report.silence.clipped),
        voice: decibels(report.speech.loudest_dbfs),
        peak: decibels(report.speech.peak_dbfs),
        speech_clipped: percent(report.speech.clipped),
        snr: format!("{:.0}", report.snr_db),
        verdict: verdict_view(report.verdict),
    }
}

#[derive(Template)]
#[template(path = "micro-report.html")]
struct ReportTable {
    lang: Lang,
    channels: Vec<ChannelView>,
    /// What to do, in one sentence or two.
    advice: Vec<Html>,
}

/// The table of a check and its advice: the best channel, against the
/// one of the voice commands.
fn report_html(
    lang: Lang,
    reports: &[Report],
    current: usize,
    channel_fixed: bool,
) -> Result<String, askama::Error> {
    let name = |channel| channel_name(lang, channel);
    let mut advice = Vec::new();
    match micro::best_channel(reports) {
        None => advice.push(Html(
            lang.t("No channel is usable: check the microphone, or look for the best setting.")
                .to_owned(),
        )),
        Some(best) if best == current => advice.push(lang.blocktrans(
            "The voice commands use the best channel, %(channel)s.",
            [("channel", name(best).as_str())],
        )),
        Some(best) => advice.push(lang.blocktrans(
            "The best channel is %(best)s, but the voice commands use %(current)s: look for the best setting, then apply it.",
            [("best", name(best).as_str()), ("current", name(current).as_str())],
        )),
    }
    if channel_fixed {
        advice.push(Html(
            lang.t("The channel is fixed by a setting of the rabbit's system (NABD_KWS_CHANNEL): what this page applies does not change it.")
                .to_owned(),
        ));
    }
    ReportTable {
        lang,
        channels: reports
            .iter()
            .enumerate()
            .map(|(channel, report)| channel_view(lang, channel, report))
            .collect(),
        advice,
    }
    .render()
}

/// A take of the check.
#[derive(Debug, Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Step {
    Silence,
    Speech,
}

/// A take asked by the page.
#[derive(Deserialize)]
pub struct Take {
    step: Step,
    capture: Option<u8>,
    boost: Option<u8>,
    /// With the speech of a check: the levels of its silence.
    silence: Option<Vec<Levels>>,
}

/// What the page asks nabd: the message of a `MicrophoneError` depends on
/// it.
#[derive(Debug, Clone, Copy)]
enum Asked {
    Take,
    Setting,
}

/// Why nabd did not do what the page asked: the class for the script, a
/// message for the user (the details go to the journal).
#[derive(Debug, PartialEq)]
struct Refusal {
    /// `StateError` (the rabbit is busy: the page waits and tries again),
    /// `MicrophoneError`, or another class.
    class: String,
    /// With `StateError`: the state of the rabbit (`asleep`…).
    state: Option<String>,
    /// The message shown, translated.
    msgid: &'static str,
}

impl Refusal {
    fn of_answer(answer: &Value, asked: Asked) -> Refusal {
        let class = answer["class"].as_str().unwrap_or("NabdError");
        let msgid = match (class, asked) {
            ("StateError", _) => BUSY,
            ("MicrophoneError", Asked::Take) => {
                "The microphone could not record. Try again; if it happens again, restart the rabbit (System page)."
            }
            ("MicrophoneError", Asked::Setting) => {
                "The setting of the microphone could not be changed. Try again; if it happens again, restart the rabbit (System page)."
            }
            _ => REFUSED,
        };
        Refusal {
            class: class.to_owned(),
            state: answer["state"].as_str().map(str::to_owned),
            msgid,
        }
    }

    fn of_error(error: &NabdError) -> Refusal {
        let NabdRefusal {
            class,
            state,
            msgid,
        } = NabdRefusal::logged(error);
        Refusal {
            class: class.to_owned(),
            state,
            msgid,
        }
    }

    fn into_response(self, lang: Lang) -> Response {
        axum::Json(json!({
            "status": "error", "class": self.class, "state": self.state,
            "message": lang.t(self.msgid),
        }))
        .into_response()
    }
}

/// The answer of nabd to a packet; a refusal, logged.
async fn ask_nabd(
    app: &App,
    packet: Value,
    wait: Duration,
    asked: Asked,
) -> Result<Value, Refusal> {
    let kind = packet["type"].as_str().unwrap_or_default().to_owned();
    match app.nabd.request(packet, wait, true).await {
        Ok(answer) if answer["status"] == "ok" => Ok(answer),
        Ok(answer) => {
            let refusal = Refusal::of_answer(&answer, asked);
            let message = answer["message"].as_str().unwrap_or_default();
            tracing::warn!(
                packet = kind.as_str(),
                class = refusal.class.as_str(),
                message = error_tail(message.as_bytes()),
                "refused by nabd"
            );
            Err(refusal)
        }
        Err(error) => {
            tracing::warn!(packet = kind.as_str(), %error, "no answer of nabd");
            Err(Refusal::of_error(&error))
        }
    }
}

fn error_answer(message: &str) -> Response {
    axum::Json(json!({"status": "error", "message": message})).into_response()
}

/// POST (JSON) `step`, `capture` and `boost` (both or none), `silence`:
/// a take, its levels; with `silence`, the table of the check.
pub async fn take(State(app): State<Arc<App>>, JsonBody(take): JsonBody<Take>) -> Response {
    let gains = match (take.capture, take.boost) {
        (Some(capture), Some(boost)) if capture <= CAPTURE_MAX && boost <= BOOST_MAX => {
            Some((capture, boost))
        }
        (None, None) => None,
        _ => {
            let expected = format!("capture (0-{CAPTURE_MAX}) and boost (0-{BOOST_MAX})");
            return json_error(StatusCode::BAD_REQUEST, &expected);
        }
    };
    if take
        .silence
        .as_ref()
        .is_some_and(|silence| silence.len() > MAX_CHANNELS)
    {
        return json_error(StatusCode::BAD_REQUEST, "silence: too many channels");
    }
    let mut packet = json!({"type": "mic_test", "step": take.step});
    if let Some((capture, boost)) = gains {
        packet["capture"] = json!(capture);
        packet["boost"] = json!(boost);
    }
    let answer = match ask_nabd(&app, packet, TAKE_WAIT, Asked::Take).await {
        Ok(answer) => answer,
        Err(refusal) => return refusal.into_response(page_lang(&app).await),
    };
    let levels = match serde_json::from_value::<Vec<Levels>>(answer["levels"]["channels"].clone()) {
        Ok(levels) if !levels.is_empty() => levels,
        _ => {
            tracing::warn!(%answer, "invalid levels from nabd");
            return error_answer(page_lang(&app).await.t(INVALID));
        }
    };
    let channels: Vec<Value> = levels.iter().map(Levels::to_json).collect();
    let mut body = json!({"status": "ok", "levels": channels});
    if let Some(silence) = take.silence {
        let current = answer["channel"]
            .as_u64()
            .and_then(|channel| usize::try_from(channel).ok())
            .unwrap_or(1);
        let channel_fixed = answer["channel_fixed"] == true;
        let reports = micro::reports(&silence, &levels);
        let lang = match app.locale().await {
            Ok(locale) => Lang::of_locale(&locale),
            Err(error) => return error.into_response(),
        };
        match report_html(lang, &reports, current, channel_fixed) {
            Ok(table) => body["html"] = json!(table),
            Err(error) => return AppError::from(error).into_response(),
        }
    }
    axum::Json(body).into_response()
}

/// A trial of the sweep, as the page sends it back.
#[derive(Deserialize)]
pub struct Trial {
    capture: u8,
    boost: u8,
    silence: Vec<Levels>,
    speech: Vec<Levels>,
}

#[derive(Deserialize)]
pub struct Sweep {
    trials: Vec<Trial>,
}

/// One trial in the table of a sweep.
struct TrialView {
    capture: u8,
    boost: u8,
    gain: String,
    channels: Vec<TrialChannel>,
    /// The proposed setting.
    chosen: bool,
}

/// One channel of a trial.
struct TrialChannel {
    /// Peak of the voice, dBFS.
    peak: String,
    snr: String,
    verdict: VerdictView,
    /// The proposed channel of the proposed setting.
    chosen: bool,
}

#[derive(Template)]
#[template(path = "micro-sweep.html")]
struct SweepTable {
    lang: Lang,
    /// A column per channel.
    headers: Vec<Html>,
    trials: Vec<TrialView>,
    proposal: Html,
}

/// POST (JSON) `trials`: the best setting of a sweep, and its table.
pub async fn choose(State(app): State<Arc<App>>, JsonBody(sweep): JsonBody<Sweep>) -> Response {
    if sweep.trials.len() > TRIALS.len() {
        return json_error(StatusCode::BAD_REQUEST, "trials: too many");
    }
    let mut judged = Vec::with_capacity(sweep.trials.len());
    for trial in &sweep.trials {
        if trial.silence.len() > MAX_CHANNELS || trial.speech.len() > MAX_CHANNELS {
            return json_error(StatusCode::BAD_REQUEST, "trials: too many channels");
        }
        judged.push(micro::reports(&trial.silence, &trial.speech));
    }
    let lang = match app.locale().await {
        Ok(locale) => Lang::of_locale(&locale),
        Err(error) => return error.into_response(),
    };
    let choice = micro::choose(&judged);
    let rendered = sweep_html(lang, &sweep.trials, &judged, choice);
    // `choose` gives the index of a trial.
    let choice = choice.map(|(trial, channel)| {
        let trial = &sweep.trials[trial];
        json!({"capture": trial.capture, "boost": trial.boost, "channel": channel})
    });
    match rendered {
        Ok(table) => {
            axum::Json(json!({"status": "ok", "html": table, "choice": choice})).into_response()
        }
        Err(error) => AppError::from(error).into_response(),
    }
}

fn sweep_html(
    lang: Lang,
    trials: &[Trial],
    judged: &[Vec<Report>],
    choice: Option<(usize, usize)>,
) -> Result<String, askama::Error> {
    let channels = judged.iter().map(Vec::len).max().unwrap_or(0);
    let proposal = match choice.map(|(trial, channel)| (&trials[trial], channel)) {
        Some((trial, channel)) => lang.blocktrans(
            "Proposed setting: capture %(capture)s, boost %(boost)s (%(gain)s dB), channel %(channel)s.",
            [
                ("capture", trial.capture.to_string().as_str()),
                ("boost", trial.boost.to_string().as_str()),
                ("gain", format!("{:+.0}", gain_db(trial.capture, trial.boost)).as_str()),
                ("channel", channel_name(lang, channel).as_str()),
            ],
        ),
        None => Html(
            lang.t("No setting gives a clear voice without saturation: speak a little louder or closer, then try again.")
                .to_owned(),
        ),
    };
    SweepTable {
        lang,
        headers: (0..channels)
            .map(|channel| {
                lang.blocktrans(
                    "%(channel)s: peak (dBFS), voice above the noise (dB)",
                    [("channel", channel_name(lang, channel).as_str())],
                )
            })
            .collect(),
        trials: trials
            .iter()
            .zip(judged)
            .enumerate()
            .map(|(index, (trial, reports))| TrialView {
                capture: trial.capture,
                boost: trial.boost,
                gain: format!("{:+.0}", gain_db(trial.capture, trial.boost)),
                channels: reports
                    .iter()
                    .enumerate()
                    .map(|(channel, report)| TrialChannel {
                        peak: decibels(report.speech.peak_dbfs),
                        snr: format!("{:.0}", report.snr_db),
                        verdict: verdict_view(report.verdict),
                        chosen: choice == Some((index, channel)),
                    })
                    .collect(),
                chosen: choice.is_some_and(|(trial, _)| trial == index),
            })
            .collect(),
        proposal,
    }
    .render()
}

/// The setting to keep.
#[derive(Deserialize)]
pub struct Setting {
    capture: u8,
    boost: u8,
    channel: u8,
}

/// POST (JSON) `capture`, `boost`, `channel`: nabd keeps the setting;
/// `channel_fixed` when NABD_KWS_CHANNEL decides the channel anyway.
pub async fn apply(State(app): State<Arc<App>>, JsonBody(setting): JsonBody<Setting>) -> Response {
    if setting.capture > CAPTURE_MAX || setting.boost > BOOST_MAX || setting.channel > 1 {
        let expected = format!("capture (0-{CAPTURE_MAX}), boost (0-{BOOST_MAX}), channel (0-1)");
        return json_error(StatusCode::BAD_REQUEST, &expected);
    }
    let packet = json!({
        "type": "mic_apply", "capture": setting.capture, "boost": setting.boost, "channel": setting.channel,
    });
    match ask_nabd(&app, packet, SETTING_WAIT, Asked::Setting).await {
        Ok(answer) => {
            let channel_fixed = answer["channel_fixed"] == true;
            axum::Json(json!({"status": "ok", "channel_fixed": channel_fixed})).into_response()
        }
        Err(refusal) => refusal.into_response(page_lang(&app).await),
    }
}

/// POST: back to the previous setting, before the first one applied here;
/// `restored` false when there was nothing to restore.
pub async fn restore(State(app): State<Arc<App>>) -> Response {
    let packet = json!({"type": "mic_restore"});
    match ask_nabd(&app, packet, SETTING_WAIT, Asked::Setting).await {
        Ok(answer) => axum::Json(
            json!({"status": "ok", "restored": answer["restored"].as_bool().unwrap_or(false)}),
        )
        .into_response(),
        Err(refusal) => refusal.into_response(page_lang(&app).await),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::{TestApp, body_json, body_text};
    use crate::nabd::tests::{fake_nabd, scripted_nabd};
    use axum::body::Body;

    /// Levels of a channel as nabd answers them.
    fn channel(rms_dbfs: f32, peak_dbfs: f32, loudest_dbfs: f32, clipped: f32) -> Value {
        json!({"offset": 0.0, "rms_dbfs": rms_dbfs, "hum": 0.1, "peak_dbfs": peak_dbfs,
               "clipped": clipped, "loudest_dbfs": loudest_dbfs})
    }

    fn silence() -> Value {
        json!([
            channel(-40.0, -1.0, -40.0, 0.5),
            channel(-60.0, -50.0, -60.0, 0.0)
        ])
    }

    fn speech() -> Value {
        json!([
            channel(-30.0, -0.1, -20.0, 0.5),
            channel(-35.0, -8.0, -25.0, 0.0)
        ])
    }

    fn report(lang: Lang, current: usize, fixed: bool) -> anyhow::Result<String> {
        let silence: Vec<Levels> = serde_json::from_value(silence())?;
        let speech: Vec<Levels> = serde_json::from_value(speech())?;
        Ok(report_html(
            lang,
            &micro::reports(&silence, &speech),
            current,
            fixed,
        )?)
    }

    #[test]
    fn the_table_of_a_check() -> anyhow::Result<()> {
        let table = report(Lang::French, 1, false)?;
        assert!(table.contains("Inutilisable"), "{table}");
        assert!(table.contains("tag bad"), "{table}");
        assert!(table.contains("tag ok"), "{table}");
        // Right: 35 dB of signal over the noise.
        assert!(table.contains(">35<"), "{table}");
        assert!(table.contains("le meilleur canal, droit (1)"), "{table}");
        let table = report(Lang::English, 0, true)?;
        assert!(
            table.contains("The best channel is right (1), but the voice commands use left (0)"),
            "{table}"
        );
        assert!(table.contains("NABD_KWS_CHANNEL"), "{table}");
        Ok(())
    }

    #[test]
    fn gains() {
        assert_eq!(gain_db(39, 3), 41.0);
        assert_eq!(gain_db(23, 3), 29.0);
        assert_eq!(gain_db(39, 1), 25.0);
        // By total gain.
        let gains: Vec<f32> = TRIALS.iter().map(|(c, b)| gain_db(*c, *b)).collect();
        assert!(gains.windows(2).all(|pair| pair[0] < pair[1]), "{gains:?}");
        assert!(TRIALS.len() <= 10);
    }

    #[tokio::test]
    async fn a_take_through_nabd() -> anyhow::Result<()> {
        let (address, mut packets) = scripted_nabd("idle", |packet| match packet["type"].as_str() {
            Some("mic_test") => vec![json!({
                "type": "response", "request_id": "mic_test", "status": "ok",
                "levels": {"seconds": 3.0, "channels": silence()},
                "gains": {"capture": [39, 39], "boost": [3, 3]}, "channel": 1, "channel_fixed": false,
            })],
            _ => Vec::new(),
        })
        .await?;
        let test = TestApp::new(|settings| settings.nabd = address)?;
        let post = |body: Value| -> anyhow::Result<axum::extract::Request> {
            Ok(test
                .request("POST", "/micro/take")?
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))?)
        };
        let answer = body_json(
            test.send(post(json!({"step": "silence", "capture": 31, "boost": 2}))?)
                .await?,
        )
        .await?;
        assert_eq!(answer["status"], "ok", "{answer}");
        // Only what the script reads.
        assert_eq!(answer, json!({"status": "ok", "levels": silence()}));
        assert_eq!(
            packets.recv().await,
            Some(
                json!({"type": "mic_test", "step": "silence", "capture": 31, "boost": 2, "request_id": "mic_test"})
            )
        );
        // Refused before nabd, in JSON (even when axum cannot read the
        // body: the page reads every answer as JSON).
        for bad in [
            json!({"step": "shout"}),
            json!({"step": "speech", "capture": 31}),
            json!({"step": "speech", "capture": 64, "boost": 2}),
            json!({"step": "speech", "capture": 300, "boost": 2}),
            json!({"step": "speech", "capture": 300}),
            json!({"step": "speech", "silence": [{"offset": 0}]}),
            json!({"step": "speech", "silence": vec![channel(-60.0, -50.0, -60.0, 0.0); 3]}),
            json!(["speech"]),
        ] {
            let response = test.send(post(bad.clone())?).await?;
            assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{bad}");
            let answer = body_json(response).await?;
            assert_eq!(answer["status"], "error", "{bad}");
            assert!(answer["message"].is_string(), "{bad}");
        }
        assert!(packets.try_recv().is_err(), "nothing else sent to nabd");

        // A busy rabbit, an error of nabd.
        let (asleep, _packets) = fake_nabd("asleep", None).await?;
        let busy = TestApp::new(|settings| settings.nabd = asleep)?;
        let request = busy
            .request("POST", "/micro/take")?
            .header("content-type", "application/json")
            .body(Body::from(r#"{"step": "silence"}"#))?;
        assert_eq!(
            body_json(busy.send(request).await?).await?,
            json!({"status": "error", "class": "StateError", "state": "asleep",
                   "message": "Le lapin dort : réveillez-le, puis réessayez."})
        );
        let failure = json!({"type": "response", "status": "error", "class": "MicrophoneError", "message": "the microphone is busy"});
        let (failing, _packets) = fake_nabd("idle", Some(failure)).await?;
        let failing = TestApp::new(|settings| settings.nabd = failing)?;
        let request = failing
            .request("POST", "/micro/take")?
            .header("content-type", "application/json")
            .body(Body::from(r#"{"step": "speech"}"#))?;
        // The message of nabd goes to the journal; the page has its own.
        assert_eq!(
            body_json(failing.send(request).await?).await?["message"],
            "Le micro n'a pas pu enregistrer. Réessayez ; si cela recommence, redémarrez le lapin (page Système)."
        );
        // Busy after its take (packets waiting): the class and the state go
        // to the page, which tries again.
        let waiting = json!({"type": "response", "status": "error", "class": "StateError",
                             "state": "idle", "message": "Nabaztag is busy (packets waiting)"});
        let (waiting, _packets) = fake_nabd("idle", Some(waiting)).await?;
        let waiting = TestApp::new(|settings| settings.nabd = waiting)?;
        let request = waiting
            .request("POST", "/micro/take")?
            .header("content-type", "application/json")
            .body(Body::from(r#"{"step": "speech"}"#))?;
        let answer = body_json(waiting.send(request).await?).await?;
        assert_eq!(answer["class"], "StateError", "{answer}");
        assert_eq!(answer["state"], "idle", "{answer}");
        Ok(())
    }

    #[tokio::test]
    async fn apply_and_restore() -> anyhow::Result<()> {
        let (address, mut packets) = scripted_nabd("idle", |packet| match packet["type"].as_str() {
            Some("mic_apply") => vec![json!({"type": "response", "request_id": "mic_apply", "status": "ok", "channel_fixed": false})],
            Some("mic_restore") => vec![json!({"type": "response", "request_id": "mic_restore", "status": "ok", "restored": true})],
            _ => Vec::new(),
        })
        .await?;
        let test = TestApp::new(|settings| settings.nabd = address)?;
        let post = |uri: &str, body: &str| -> anyhow::Result<axum::extract::Request> {
            Ok(test
                .request("POST", uri)?
                .header("content-type", "application/json")
                .body(Body::from(body.to_owned()))?)
        };
        let answer = body_json(
            test.send(post(
                "/micro/apply",
                r#"{"capture": 31, "boost": 2, "channel": 0}"#,
            )?)
            .await?,
        )
        .await?;
        assert_eq!(answer, json!({"status": "ok", "channel_fixed": false}));
        assert_eq!(
            packets.recv().await,
            Some(
                json!({"type": "mic_apply", "capture": 31, "boost": 2, "channel": 0, "request_id": "mic_apply"})
            )
        );
        let refused = test
            .send(post(
                "/micro/apply",
                r#"{"capture": 31, "boost": 2, "channel": 2}"#,
            )?)
            .await?;
        assert_eq!(refused.status(), StatusCode::BAD_REQUEST);
        let answer = body_json(test.send(post("/micro/restore", "")?).await?).await?;
        assert_eq!(answer, json!({"status": "ok", "restored": true}));
        // Logged in, but without the CSRF token: refused.
        let (cookie, _) = test.login()?;
        let forged = axum::extract::Request::post("/micro/restore")
            .header("host", "lapin.local")
            .header("cookie", cookie)
            .body(Body::empty())?;
        assert_eq!(test.send(forged).await?.status(), StatusCode::FORBIDDEN);
        // No nabd: a message for the user, in the language of the page.
        let absent = TestApp::new(|settings| settings.nabd = "127.0.0.1:1".to_owned())?;
        let request = absent
            .request("POST", "/micro/restore")?
            .header("content-type", "application/json")
            .body(Body::from("{}"))?;
        let answer = body_json(absent.send(request).await?).await?;
        assert_eq!(
            answer["message"],
            Lang::French.t(crate::app::NOT_RUNNING),
            "{answer}"
        );
        assert_eq!(answer["class"], "NabdError", "{answer}");
        Ok(())
    }

    /// The page and the tables, in French (`test-web.sh`: with the
    /// database, for the locale).
    #[tokio::test]
    #[ignore = "needs the test database (test-web.sh)"]
    async fn the_page_and_the_tables() -> anyhow::Result<()> {
        let (address, _packets) = scripted_nabd("idle", |packet| match packet["type"].as_str() {
            Some("mic_test") => vec![json!({
                "type": "response", "request_id": "mic_test", "status": "ok",
                "levels": {"seconds": 4.0, "channels": speech()},
                "gains": {"capture": [39, 39], "boost": [3, 3]}, "channel": 0, "channel_fixed": false,
            })],
            _ => Vec::new(),
        })
        .await?;
        let test = TestApp::with_database(|settings| settings.nabd = address).await?;
        let page = body_text(test.get("/micro/").await?).await?;
        assert!(page.contains("micro-trials"), "{page}");
        assert!(page.contains(r#"{"boost":1,"capture":39}"#), "{page}");
        let request = test
            .request("POST", "/micro/take")?
            .header("content-type", "application/json")
            .body(Body::from(
                json!({"step": "speech", "silence": silence()}).to_string(),
            ))?;
        let answer = body_json(test.send(request).await?).await?;
        let table = answer["html"].as_str().unwrap_or_default();
        assert!(table.contains("Inutilisable"), "{table}");
        assert!(
            table.contains("Le meilleur canal est le droit (1)"),
            "{table}"
        );

        let trial = |capture: u8, boost: u8| json!({"capture": capture, "boost": boost, "silence": silence(), "speech": speech()});
        let request = test
            .request("POST", "/micro/choose")?
            .header("content-type", "application/json")
            .body(Body::from(
                json!({"trials": [trial(39, 1), trial(31, 2)]}).to_string(),
            ))?;
        let answer = body_json(test.send(request).await?).await?;
        assert_eq!(
            answer["choice"],
            json!({"capture": 39, "boost": 1, "channel": 1})
        );
        let table = answer["html"].as_str().unwrap_or_default();
        assert!(
            table.contains("capture 39, boost 1 (+25 dB), canal droit (1)"),
            "{table}"
        );
        Ok(())
    }

    #[tokio::test]
    async fn a_sweep_is_bounded() -> anyhow::Result<()> {
        let test = TestApp::new(|_| {})?;
        let trial = json!({"capture": 39, "boost": 1, "silence": silence(), "speech": speech()});
        let three = json!({"capture": 39, "boost": 1, "silence": silence(),
                           "speech": vec![channel(-35.0, -8.0, -25.0, 0.0); 3]});
        for body in [
            json!({"trials": vec![trial; TRIALS.len() + 1]}),
            json!({"trials": [three]}),
        ] {
            let request = test
                .request("POST", "/micro/choose")?
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))?;
            let response = test.send(request).await?;
            assert_eq!(response.status(), StatusCode::BAD_REQUEST);
            assert_eq!(body_json(response).await?["status"], "error");
        }
        Ok(())
    }

    #[test]
    fn the_table_of_a_sweep() -> anyhow::Result<()> {
        let silence: Vec<Levels> = serde_json::from_value(silence())?;
        let speech: Vec<Levels> = serde_json::from_value(speech())?;
        let trials = vec![
            Trial {
                capture: 39,
                boost: 1,
                silence: Vec::new(),
                speech: Vec::new(),
            },
            Trial {
                capture: 31,
                boost: 2,
                silence: Vec::new(),
                speech: Vec::new(),
            },
        ];
        let judged = vec![micro::reports(&silence, &speech); 2];
        let choice = micro::choose(&judged);
        assert_eq!(choice, Some((0, 1)));
        let table = sweep_html(Lang::French, &trials, &judged, choice)?;
        assert!(
            table.contains("capture 39, boost 1 (+25 dB), canal droit (1)"),
            "{table}"
        );
        assert!(table.contains("<tr class=\"chosen\">"), "{table}");
        let table = sweep_html(Lang::English, &trials, &judged, None)?;
        assert!(table.contains("No setting gives a clear voice"), "{table}");
        Ok(())
    }
}
