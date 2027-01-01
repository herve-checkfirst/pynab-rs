//! System page (pynab: `NabWebSytemInfoView`, `NabWebHardwareTestView`,
//! `NabWebShutdownView`, nabweb/views.py): the upgrade (pages/upgrade.rs),
//! the count of the rabbits (pages/census.rs), the system, nabd and the
//! hardware, tests of the LEDs and ears, SSH
//! (pages/ssh.rs), the password of the interface, the backup
//! (pages/backup.rs), reboot and shutdown, and the hand-over of the rabbit
//! to someone else (its Wi-Fi networks forgotten, then shutdown).
//! Packets for nabd are built as JSON, their values taken from fixed lists.
//!
//! The password of the interface: nabweb-rs cannot write its file
//! (`/etc/pynab`), so it makes the Argon2id hash of the new password and
//! hands it to the tool `nabweb-password` through sudo
//! (`commands::PASSWORD_TOOL`). The new hash ends every session.
//!
//! A refused form with a password (its change, the backup) sends the
//! browser back to the page (303, `?refus=<code>#<section>`): reloaded, it
//! asks again, never posts the password again; the code never carries the
//! password.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use askama::Template;
use axum::Extension;
use axum::extract::{Form, Path as UrlPath, Query, State};
use axum::http::StatusCode;
use axum::http::header::LOCATION;
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::app::{
    App, AppError, Page, html, json_error, json_ok, nabd_failure, page_lang, page_locale,
};
use crate::auth::{
    MAXIMUM_PASSWORD_CHARS, MINIMUM_PASSWORD_CHARS, Session, expired_session_cookie, hash_password,
};
use crate::commands::{ACCESS_POINT, HAND_OVER, PASSWORD_TOOL, output_of};
use crate::dates::duration;
use crate::i18n::{Html, Lang};
use crate::pages::system_update::{Check, SystemSection};
use crate::pages::upgrade::{Release, UpgradeSection, section};

/// Tests of nabd.
const TESTS: [&str; 2] = ["ears", "leds"];
/// Modes of nabd's shutdown.
pub const SHUTDOWN_MODES: [&str; 2] = ["shutdown", "reboot"];
const TEST_WAIT: Duration = Duration::from_secs(30);
const SHUTDOWN_WAIT: Duration = Duration::from_secs(30);
const COMMAND_WAIT: Duration = Duration::from_secs(10);

/// `{"status": "ok", "result": …}` or `{"status": "error", "message": …}`
/// (`query_gestalt`).
pub async fn gestalt(app: &App, lang: Lang) -> Value {
    match crate::pages::nabz::gestalt(app).await {
        Ok(result) => json!({"status": "ok", "result": result}),
        Err(error) => nabd_failure(lang, &error),
    }
}

/// What the page shows of the system (`get_os_info`).
pub struct Os {
    variant: &'static str,
    version: String,
    hostname: String,
    address: String,
    network: String,
    uptime: String,
}

/// `PRETTY_NAME` of the first line of os-release.
fn pretty_name(os_release: &str) -> Option<&str> {
    os_release
        .lines()
        .next()?
        .strip_prefix("PRETTY_NAME=\"")?
        .strip_suffix('"')
        .filter(|name| !name.is_empty())
}

/// `#N` at the start of the kernel version.
fn kernel_build(version: &str) -> &str {
    let digits = version.strip_prefix('#').map_or(0, |rest| {
        rest.bytes().take_while(u8::is_ascii_digit).count()
    });
    if digits > 0 {
        version.get(..=digits).unwrap_or(version)
    } else {
        version
    }
}

async fn os_info(lang: Lang) -> Os {
    let variant = if Path::new("/boot/dietpi").is_dir() {
        "DietPi"
    } else if Path::new("/etc/rpi-issue").is_file() {
        "Raspberry Pi"
    } else {
        ""
    };
    let release = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
    let name = pretty_name(&release).unwrap_or("(Unknown)");
    let uname = rustix::system::uname();
    let text = |value: &std::ffi::CStr| value.to_string_lossy().into_owned();
    let kernel_version = text(uname.version());
    let version = format!(
        "{name} - Kernel {} {} {}",
        text(uname.release()),
        kernel_build(&kernel_version),
        text(uname.machine())
    );
    let uptime = nabclient::system_uptime()
        .and_then(|uptime| i64::try_from(uptime.as_secs()).ok())
        .unwrap_or_default();
    Os {
        variant,
        version,
        hostname: output_of(&["hostname"], COMMAND_WAIT).await,
        address: output_of(&["hostname", "-I"], COMMAND_WAIT).await,
        network: output_of(&["iwgetid", "-r"], COMMAND_WAIT).await,
        uptime: duration(lang, uptime),
    }
}

/// The computer (`hardware.device_model`): the Raspberry Pi model, or the
/// system (Django: `platform.platform()`).
fn device_model() -> String {
    match std::fs::read_to_string("/proc/device-tree/model") {
        Ok(model) => model
            .lines()
            .next()
            .unwrap_or_default()
            .trim_end_matches('\0')
            .to_owned(),
        Err(_) => {
            let uname = rustix::system::uname();
            format!(
                "{}-{}-{}",
                uname.sysname().to_string_lossy(),
                uname.release().to_string_lossy(),
                uname.machine().to_string_lossy()
            )
        }
    }
}

/// nabd's part of the page.
pub struct Nabd {
    error: Option<String>,
    state: String,
    uptime: String,
    connections: String,
    model: String,
    sound_card: String,
    sound_input: bool,
    left_ear_status: String,
    right_ear_status: String,
    rfid: bool,
    /// A sensor of the temperature of the room (nabz 1.12, `hardware.climate`).
    climate: bool,
    /// The supply voltage, if nabd watches it (a Raspberry Pi with the
    /// `rpi_volt` sensor).
    supply: Option<StateLine>,
}

/// A state as the page shows it (the supply voltage, the rabbit's voice).
#[derive(Debug, PartialEq)]
pub struct StateLine {
    /// Its style: `ok`, `warn` (drops in the past, a voice not ready),
    /// `bad` (too low now).
    class: &'static str,
    /// What the page says, translated.
    text: String,
}

/// The line of the supply, from what nabd-rs knows of it (`None`: it does not
/// watch it, the page says nothing).
fn supply_view(lang: Lang, supply: Option<nabclient::supply::Supply>) -> Option<StateLine> {
    let supply = supply?;
    let seconds = |seconds: u64| duration(lang, i64::try_from(seconds).unwrap_or(i64::MAX));
    let line = match (supply.low_now, supply.drops, supply.last_drop_ago_s) {
        (true, _, _) => StateLine {
            class: "bad",
            text: lang
                .t("Voltage too low: power supply too weak, cable too long or bad contact")
                .to_owned(),
        },
        (false, 1.., Some(ago)) => StateLine {
            class: "warn",
            text: crate::i18n::interpolate(
                lang.ngettext(
                    "OK now, but %(count)s voltage drop in %(span)s, %(ago)s ago. Likely cause: power supply too weak, cable too long or bad contact",
                    "OK now, but %(count)s voltage drops in %(span)s (the last one %(ago)s ago). Likely cause: power supply too weak, cable too long or bad contact",
                    supply.drops,
                ),
                &[
                    ("count", &supply.drops.to_string()),
                    ("span", &seconds(supply.watched_for_s)),
                    ("ago", &seconds(ago)),
                ],
            ),
        },
        // No drop (nabclient keeps no count of drops without the age of the
        // last one).
        (false, _, _) => StateLine {
            class: "ok",
            text: lang.pt("supply", "OK").to_owned(),
        },
    };
    Some(line)
}

/// A JSON value of gestalt as the page shows it (as Django's `{{ value }}`,
/// but an absent value is a dash, not Python's "None").
fn shown(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Null => "—".to_owned(),
        Value::Bool(true) => "True".to_owned(),
        Value::Bool(false) => "False".to_owned(),
        other => other.to_string(),
    }
}

/// Python's truth of a JSON value.
fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(value) => *value,
        Value::Number(number) => number.as_f64().is_some_and(|number| number != 0.0),
        Value::String(text) => !text.is_empty(),
        Value::Array(items) => !items.is_empty(),
        Value::Object(fields) => !fields.is_empty(),
    }
}

fn nabd_view(lang: Lang, gestalt: &Value) -> Nabd {
    let result = &gestalt["result"];
    let hardware = &result["hardware"];
    Nabd {
        error: (gestalt["status"] == "error").then(|| shown(&gestalt["message"])),
        state: shown(&result["state"]),
        uptime: duration(
            lang,
            result["uptime"]
                .as_f64()
                .map_or(0, |seconds| seconds as i64),
        ),
        connections: shown(&result["connections"]),
        model: shown(&hardware["model"]),
        sound_card: shown(&hardware["sound_card"]),
        sound_input: truthy(&hardware["sound_input"]),
        left_ear_status: shown(&hardware["left_ear_status"]),
        right_ear_status: shown(&hardware["right_ear_status"]),
        rfid: truthy(&hardware["rfid"]),
        climate: hardware["climate"].is_object(),
        supply: supply_view(lang, nabclient::supply::Supply::of_gestalt(result)),
    }
}

#[derive(Template)]
#[template(path = "system-info.html")]
struct SystemInfo {
    page: Page,
    upgrade: UpgradeSection,
    /// The update of the rabbit's system (`system_update`).
    system: SystemSection,
    os: Os,
    computer: String,
    nabd: Nabd,
    /// Why the password was not changed.
    password_error: Option<Html>,
    /// A password protects the interface (else it is open: the form sets
    /// one, without a current password).
    password_set: bool,
    /// The public SSH keys of the accounts, and why the last change of the
    /// advanced access was refused, or that it was made.
    ssh_keys: crate::pages::ssh_access::Keys,
    ssh_error: Option<Html>,
    ssh_done: bool,
    /// Why the backup was not downloaded.
    backup_error: Option<Html>,
    /// The access point the rabbit opens at its new home (the hand-over),
    /// if nabz-wifi tells it.
    access_point: Option<AccessPoint>,
    /// Who prepares the voices (`messages::VoiceMaker`); None without
    /// the database.
    voice: Option<StateLine>,
}

/// The line « Rabbit's voice »: who prepares the voices, or why nobody can
/// yet; None (logged) without the database.
async fn voice_line(app: &App, lang: Lang) -> Option<StateLine> {
    let maker = async {
        let db = app.db.client().await?;
        crate::pages::messages::voice_maker(app, &db).await
    };
    match maker.await {
        Ok(maker) => {
            let (class, text) = maker.state(lang);
            Some(StateLine { class, text })
        }
        Err(error) => {
            tracing::debug!(?error, "rabbit's voice unknown");
            None
        }
    }
}

/// What `nabz-wifi access-point` tells of the access point.
#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct AccessPoint {
    name: String,
    /// It has a password (`ap_password`): to give with the rabbit.
    password: bool,
}

/// Shown in place of the name when nabz-wifi does not tell it (pynab's
/// comitup, a rabbit not yet started once…).
const UNKNOWN_ACCESS_POINT: &str = "Nabaztag-…";

/// The access point, from nabz-wifi; `None` (logged) if it cannot tell.
async fn access_point(app: &App) -> Option<AccessPoint> {
    let answer = app.privileged.run(&ACCESS_POINT, None).await;
    match answer.and_then(|json| Ok(serde_json::from_str(&json)?)) {
        Ok(access_point) => Some(access_point),
        Err(error) => {
            tracing::debug!("access point unknown: {error:#}");
            None
        }
    }
}

/// The note of the confirmation of the hand-over, `%(name)s` the access
/// point: plain text, escaped by the template (in an attribute).
const HAND_OVER_NOTE: &str = "This page will no longer answer, and the rabbit will not come back on your Wi-Fi: to put it back on it, it will have to be set up again, as on the first day. At the new home: plug it in, wait a minute (its nose turns red), then, with a phone, choose the network %(name)s in the list. Its family of the Warren goes with it: to leave the family, use the Warren row before. It will ask its new owner whether it may be counted among the nabz rabbits.";

impl SystemInfo {
    /// The name of the access point, as the page shows it.
    fn access_point_name(&self) -> &str {
        self.access_point
            .as_ref()
            .map_or(UNKNOWN_ACCESS_POINT, |access_point| &access_point.name)
    }

    /// [`HAND_OVER_NOTE`], translated, with the name of the access point.
    fn hand_over_note(&self) -> String {
        crate::i18n::interpolate(
            self.page.lang.t(HAND_OVER_NOTE),
            &[("name", self.access_point_name())],
        )
    }
}

/// The System page.
const PAGE: &str = "/system-info/";
/// The sections of the page whose form may be refused: their `id`.
const PASSWORD_SECTION: &str = "password";
pub const BACKUP_SECTION: &str = "backup";

/// A form of the page refused: its code in the address (`?refus=`, see
/// the top of this module), the section that says why, and why (a msgid,
/// `%(count)s` replaced by `count`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Refusal {
    pub code: &'static str,
    pub section: &'static str,
    pub msgid: &'static str,
    pub count: Option<usize>,
}

impl Refusal {
    /// The refusal named `code`, of any form of the page.
    fn of_code(code: &str) -> Option<Refusal> {
        PASSWORD_REFUSALS
            .iter()
            .chain(&crate::pages::backup::REFUSALS)
            .chain(&crate::pages::ssh_access::REFUSALS)
            .find(|refusal| refusal.code == code)
            .copied()
    }

    fn message(self, lang: Lang) -> Html {
        let count = self
            .count
            .map(|count| count.to_string())
            .unwrap_or_default();
        lang.blocktrans(self.msgid, [("count", count.as_str())])
    }
}

/// GET `/system-info/`. Even without the database (its language then the
/// default one): the backup may be wanted then.
pub async fn page(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Response, AppError> {
    let locale = page_locale(&app).await;
    let page = app.page(&locale, &session, PAGE);
    let lang = page.lang;
    // What refused a form of the page; given twice (an address typed by
    // hand), the last one: never a 400.
    let refusal = query.get("refus").and_then(|code| Refusal::of_code(code));
    let error_of = |section: &str| {
        refusal
            .filter(|refusal| refusal.section == section)
            .map(|refusal| refusal.message(lang))
    };
    let gestalt = gestalt(&app, lang).await;
    // Each asks a tool or the database: at the same time.
    let (upgrade, system, access_point, voice) = tokio::join!(
        section(&app, lang),
        crate::pages::system_update::section(&app),
        access_point(&app),
        voice_line(&app, lang)
    );
    let info = SystemInfo {
        upgrade,
        system,
        os: os_info(lang).await,
        computer: device_model(),
        nabd: nabd_view(lang, &gestalt),
        password_error: error_of(PASSWORD_SECTION),
        password_set: !app.auth.is_open(),
        ssh_keys: crate::pages::ssh_access::keys(&app).await,
        ssh_error: error_of(crate::pages::ssh_access::SECTION),
        ssh_done: query.get("ssh").is_some_and(|done| done == "ok"),
        backup_error: error_of(BACKUP_SECTION),
        access_point,
        voice,
        page,
    };
    html(&info, &locale)
}

/// Back to the page, its section saying why `refusal` refused.
pub fn refused(refusal: Refusal) -> Response {
    let location = format!("{PAGE}?refus={}#{}", refusal.code, refusal.section);
    (StatusCode::SEE_OTHER, [(LOCATION, location)]).into_response()
}

/// The fields of the password form. The new password and its
/// confirmation both empty: the password is kept.
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct PasswordFields {
    current_password: String,
    new_password: String,
    confirm_password: String,
    /// Remove the password (the interface opens again): the button
    /// « Remove the password » sends `remove=true`.
    remove: bool,
}

/// What became of the password.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PasswordChange {
    /// Nothing asked: the password stays.
    Kept,
    /// Changed: every session ends.
    Changed,
    /// Removed: the interface is open again.
    Removed,
}

/// Why the password was not changed.
const WRONG_CURRENT: Refusal = password_refusal("password-wrong", "The current password is wrong.");
const MISMATCH: Refusal = password_refusal(
    "password-mismatch",
    "The new password and its confirmation differ.",
);
const TOO_SHORT: Refusal = Refusal {
    count: Some(MINIMUM_PASSWORD_CHARS),
    ..password_refusal(
        "password-short",
        "The new password needs at least %(count)s characters.",
    )
};
const TOO_LONG: Refusal = Refusal {
    count: Some(MAXIMUM_PASSWORD_CHARS),
    ..password_refusal(
        "password-long",
        "The new password may have %(count)s characters at most.",
    )
};
/// The hash or its writing failed (logged).
const NOT_SAVED: Refusal = password_refusal(
    "password-not-saved",
    "The password could not be saved. Try again in a moment; if it happens again, restart the rabbit (below).",
);
const PASSWORD_REFUSALS: [Refusal; 5] = [WRONG_CURRENT, MISMATCH, TOO_SHORT, TOO_LONG, NOT_SAVED];

const fn password_refusal(code: &'static str, msgid: &'static str) -> Refusal {
    Refusal {
        code,
        section: PASSWORD_SECTION,
        msgid,
        count: None,
    }
}

/// The password fields: `Kept` if the new password and its confirmation are
/// empty (the browser may fill in the current one), else `Changed` or why
/// not. A wrong current password holds the next attempts a while
/// (`Auth::check_password`). The password itself never leaves this
/// process: the tool gets its hash, on its standard input.
async fn change(app: &App, fields: PasswordFields) -> Result<PasswordChange, Refusal> {
    let PasswordFields {
        current_password,
        new_password,
        confirm_password,
        remove,
    } = fields;
    if remove {
        return remove_password(app, current_password).await;
    }
    if new_password.is_empty() && confirm_password.is_empty() {
        return Ok(PasswordChange::Kept);
    }
    if new_password != confirm_password {
        return Err(MISMATCH);
    }
    let count = new_password.chars().count();
    if count < MINIMUM_PASSWORD_CHARS {
        return Err(TOO_SHORT);
    }
    if count > MAXIMUM_PASSWORD_CHARS {
        return Err(TOO_LONG);
    }
    // Until the new hash is written: a second change at the same time
    // checks its current password against the new one.
    let _change = app.auth.changes.lock().await;
    // As at the login: a longer one is not hashed (it would only cost time).
    if current_password.chars().count() > MAXIMUM_PASSWORD_CHARS
        || !app.auth.check_password(current_password).await
    {
        tracing::warn!("password not changed: wrong current password");
        return Err(WRONG_CURRENT);
    }
    let hashed = tokio::task::spawn_blocking(move || hash_password(&new_password)).await;
    let hash = match hashed.map_err(anyhow::Error::from).and_then(|hash| hash) {
        Ok(hash) => hash,
        Err(error) => {
            tracing::error!("password not changed: {error:#}");
            return Err(NOT_SAVED);
        }
    };
    let input = format!("{hash}\n");
    if let Err(error) = app.privileged.run(&[PASSWORD_TOOL], Some(&input)).await {
        tracing::error!("password not changed: {error:#}");
        return Err(NOT_SAVED);
    }
    tracing::info!("password changed: every session ends");
    Ok(PasswordChange::Changed)
}

/// The password removed (the current one given): the tool writes an empty
/// file, and the interface is open again.
async fn remove_password(app: &App, current_password: String) -> Result<PasswordChange, Refusal> {
    let _change = app.auth.changes.lock().await;
    if current_password.chars().count() > MAXIMUM_PASSWORD_CHARS
        || !app.auth.check_password(current_password).await
    {
        tracing::warn!("password not removed: wrong current password");
        return Err(WRONG_CURRENT);
    }
    if let Err(error) = app.privileged.run(&[PASSWORD_TOOL], Some("\n")).await {
        tracing::error!("password not removed: {error:#}");
        return Err(NOT_SAVED);
    }
    tracing::info!("password removed: the interface is open");
    Ok(PasswordChange::Removed)
}

/// POST `/system-info/password`: the form of the password of the
/// interface. Changed, every session ends: the login page says so.
pub async fn change_password(
    State(app): State<Arc<App>>,
    Form(fields): Form<PasswordFields>,
) -> Response {
    match change(&app, fields).await {
        Ok(PasswordChange::Changed) => {
            crate::pages::login::see_other("/login?changed=true", &expired_session_cookie())
        }
        // A new session of the open interface on the next page.
        Ok(PasswordChange::Removed) => {
            crate::pages::login::see_other(PAGE, &expired_session_cookie())
        }
        // Empty fields: nothing to change.
        Ok(PasswordChange::Kept) => (
            StatusCode::SEE_OTHER,
            [(LOCATION, format!("{PAGE}#{PASSWORD_SECTION}"))],
        )
            .into_response(),
        Err(refusal) => refused(refusal),
    }
}

/// The row of the address of the rabbit on the Internet (section State).
#[derive(Template)]
#[template(path = "internet-address.html")]
struct InternetAddress {
    lang: Lang,
    /// `None`: not found (no answer of the STUN server in time, or none it
    /// could read).
    address: Option<std::net::IpAddr>,
}

/// GET `/system-info/internet-address`: the row of the address of the
/// rabbit on the Internet, asked of the STUN server only now, when the page
/// opens (`nabhttp::stun`, kept [`nabhttp::stun::KEPT_FOR`]). The page does not
/// wait for it: this card is loaded once it is shown.
pub async fn internet_address(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
) -> Result<Response, AppError> {
    let card = app.card_without_database(&session).await;
    let address = app
        .internet_address
        .address(&app.settings.stun_server, nabhttp::stun::TIMEOUT)
        .await;
    html(
        &InternetAddress {
            lang: card.lang,
            address,
        },
        &card.locale,
    )
}

/// POST `/system-info/test/<test>`: a test of the hardware. A failed test
/// is still `"status": "ok"` (the page does not read the answer).
pub async fn hardware_test(
    State(app): State<Arc<App>>,
    UrlPath(test): UrlPath<String>,
) -> Response {
    if !TESTS.contains(&test.as_str()) {
        return json_error(StatusCode::BAD_REQUEST, "test: ears or leds");
    }
    let packet = json!({"type": "test", "test": test});
    let body = match app.nabd.request(packet, TEST_WAIT, false).await {
        Ok(result) => json!({"status": "ok", "result": result}),
        Err(error) => nabd_failure(page_lang(&app).await, &error),
    };
    axum::Json(body).into_response()
}

/// Asks nabd to shut down or reboot the rabbit (`os_shutdown`).
pub async fn os_shutdown(app: &App, mode: &str) -> Value {
    let packet = json!({"type": "shutdown", "mode": mode});
    match app.nabd.request(packet, SHUTDOWN_WAIT, false).await {
        Ok(result) => json!({"status": "ok", "result": result}),
        Err(error) => nabd_failure(page_lang(app).await, &error),
    }
}

// ---- NFC tags of the application nabshutdown (new in nabweb-rs).

#[derive(Template)]
#[template(path = "nabshutdown/rfid-data.html")]
struct ShutdownTag {
    lang: Lang,
    /// shutdown or reboot.
    mode: &'static str,
}

/// GET `/nabshutdown/rfid-data?data=`: the action of a tag, in the NFC
/// page (the tag's text is the mode; anything else reads as shutdown).
pub async fn rfid_data(
    State(app): State<Arc<App>>,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Response, AppError> {
    let locale = page_locale(&app).await;
    let mode = nabtags::shutdown_mode(query.get("data").map(String::as_str));
    let form = ShutdownTag {
        lang: Lang::of_locale(&locale),
        mode,
    };
    html(&form, &locale)
}

/// POST `nabshutdown_mode`: the text written on the tag.
pub async fn rfid_serialize(Form(form): Form<HashMap<String, String>>) -> Response {
    match form.get("nabshutdown_mode").map(String::as_str) {
        Some(mode) if SHUTDOWN_MODES.contains(&mode) => {
            axum::Json(json!({ "data": mode })).into_response()
        }
        _ => json_error(
            StatusCode::BAD_REQUEST,
            "nabshutdown_mode: shutdown or reboot",
        ),
    }
}

/// Said when the hand-over could not start (logged).
const HAND_OVER_FAILED: &str = "Nothing was forgotten and the rabbit stays on: the operation could not start. Try again in a moment.";

/// Said when the hand-over refuses: an upgrade, an update of the system, a
/// restore or a backup started from the page.
const HAND_OVER_BUSY: &str = "An upgrade, an update of the system, a restore or a backup is in progress: nothing was forgotten. Try again once it is over.";
/// Said while DietPi installs itself.
const HAND_OVER_INSTALLING: &str =
    "Handing the rabbit over is possible once it has finished its installation.";

/// Something started from the page holds, or is about to hold, the lock of
/// the upgrades: the hand-over would find it taken and do nothing, so the
/// page says it at once.
async fn busy(app: &App) -> bool {
    app.backups.available_permits() == 0
        || crate::pages::upgrade::running(app).await
        || crate::pages::system_update::running(app).await
        || crate::pages::restore::running(app).await
}

/// POST `/system-info/hand-over`: hands the rabbit over to someone else
/// (section Power). nabweb-hand-over.service, as root, forgets every Wi-Fi
/// network then powers the rabbit off; it pauses 3 s first, so this answer
/// reaches the browser before the Wi-Fi goes. Nothing comes from the
/// request: the unit takes no argument. Refused at once while something
/// started from the page runs ([`busy`]); the unit checks the lock again
/// (an upgrade started over SSH, for instance) and then leaves the rabbit
/// on. Once the unit started, the answer to the count of the rabbits is
/// forgotten (during its pause): the new owner is asked again.
pub async fn hand_over(State(app): State<Arc<App>>) -> Response {
    if app.installing() {
        let lang = page_lang(&app).await;
        return json_error(StatusCode::CONFLICT, lang.t(HAND_OVER_INSTALLING));
    }
    if busy(&app).await {
        let lang = page_lang(&app).await;
        return json_error(StatusCode::CONFLICT, lang.t(HAND_OVER_BUSY));
    }
    match app.privileged.run(&HAND_OVER, None).await {
        Ok(_) => {
            tracing::info!("hand-over started: the Wi-Fi networks are forgotten, then power-off");
            if let Err(error) = crate::pages::census::forget(&app).await {
                tracing::error!("hand-over: the answer to the count not forgotten: {error:#}");
            }
            json_ok(json!({}))
        }
        Err(error) => {
            tracing::error!("hand-over not started: {error:#}");
            let lang = page_lang(&app).await;
            json_error(StatusCode::INTERNAL_SERVER_ERROR, lang.t(HAND_OVER_FAILED))
        }
    }
}

/// POST `/system-info/shutdown/<mode>`.
pub async fn shutdown(State(app): State<Arc<App>>, UrlPath(mode): UrlPath<String>) -> Response {
    if !SHUTDOWN_MODES.contains(&mode.as_str()) {
        return json_error(StatusCode::BAD_REQUEST, "mode: shutdown or reboot");
    }
    axum::Json(os_shutdown(&app, &mode).await).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::{TestApp, body_json, body_text};
    use crate::auth::MAXIMUM_PASSWORD_CHARS;
    use crate::auth::tests::PASSWORD;
    use crate::nabd::tests::fake_nabd;
    use axum::body::Body;

    #[test]
    fn the_supply_as_the_page_says_it() {
        use nabclient::supply::Supply;
        let view = |low_now, drops, last_drop_ago_s| {
            supply_view(
                Lang::French,
                Some(Supply {
                    low_now,
                    drops,
                    last_drop_ago_s,
                    watched_for_s: 5 * 3600,
                }),
            )
            .map(|line| (line.class, line.text))
        };
        assert_eq!(supply_view(Lang::French, None), None);
        assert_eq!(view(false, 0, None), Some(("ok", "OK".to_owned())));
        assert_eq!(
            view(true, 1, Some(10)),
            Some((
                "bad",
                "Tension trop basse : bloc secteur trop faible, câble trop long ou mauvais contact"
                    .to_owned()
            ))
        );
        assert_eq!(
            view(false, 3, Some(2 * 3600)),
            Some((
                "warn",
                "OK maintenant, mais 3 baisses de tension en 5 heures (la dernière il y a 2 heures). Cause probable : bloc secteur trop faible, câble trop long ou mauvais contact"
                    .to_owned()
            ))
        );
        assert_eq!(
            view(false, 1, Some(0)),
            Some((
                "warn",
                "OK maintenant, mais 1 baisse de tension en 5 heures, il y a moins d'une minute. Cause probable : bloc secteur trop faible, câble trop long ou mauvais contact"
                    .to_owned()
            ))
        );
    }

    const NEW: &str = "radis-roses-789";

    fn fields(current: &str, new: &str, confirm: &str) -> PasswordFields {
        PasswordFields {
            current_password: current.to_owned(),
            new_password: new.to_owned(),
            confirm_password: confirm.to_owned(),
            remove: false,
        }
    }

    /// The application with a fake tool that writes the hash it reads
    /// where nabweb-rs reads the password.
    fn with_fake_tool() -> anyhow::Result<TestApp> {
        TestApp::new(|settings| {
            let file = settings.password_file.clone();
            settings.sudo = vec![
                "sh".to_owned(),
                "-c".to_owned(),
                // Only the password tool (the page also lists the SSH keys).
                format!(
                    "[ \"$1\" = {PASSWORD_TOOL} ] || exit 0; cat > '{}'",
                    file.display()
                ),
                "sh".to_owned(),
            ];
        })
    }

    #[tokio::test]
    async fn password_refusals() -> anyhow::Result<()> {
        let test = with_fake_tool()?;
        let app = &test.app;
        assert_eq!(
            change(app, fields("", "", "")).await,
            Ok(PasswordChange::Kept)
        );
        assert_eq!(
            change(app, fields(PASSWORD, NEW, "radis-roses-780")).await,
            Err(MISMATCH)
        );
        assert_eq!(
            change(app, fields(PASSWORD, "radis", "radis")).await,
            Err(TOO_SHORT)
        );
        assert_eq!(
            change(app, fields("navets-456", NEW, NEW)).await,
            Err(WRONG_CURRENT)
        );
        let long = "r".repeat(MAXIMUM_PASSWORD_CHARS + 1);
        assert_eq!(
            change(app, fields(PASSWORD, &long, &long)).await,
            Err(TOO_LONG)
        );
        // Only the current one (filled in by the browser): the password
        // stays, without a refusal.
        assert_eq!(
            change(app, fields(PASSWORD, "", "")).await,
            Ok(PasswordChange::Kept)
        );
        assert_eq!(
            change(app, fields("navets-456", "", "")).await,
            Ok(PasswordChange::Kept)
        );
        assert_eq!(change(app, fields(PASSWORD, "", NEW)).await, Err(MISMATCH));
        // Nothing changed: the session still holds.
        assert!(test.login().is_ok());
        // A failing tool: not saved, the password stays.
        let broken = TestApp::new(|_| {})?;
        assert_eq!(
            change(&broken.app, fields(PASSWORD, NEW, NEW)).await,
            Err(NOT_SAVED)
        );
        assert!(broken.app.auth.check_password(PASSWORD.into()).await);
        Ok(())
    }

    #[tokio::test]
    async fn password_changed_through_the_tool() -> anyhow::Result<()> {
        let test = with_fake_tool()?;
        assert_eq!(
            change(&test.app, fields(PASSWORD, NEW, NEW)).await,
            Ok(PasswordChange::Changed)
        );
        let hash = std::fs::read_to_string(&test.app.settings.password_file)?;
        assert!(
            hash.starts_with("$argon2id$") && hash.ends_with('\n'),
            "{hash}"
        );
        assert!(!hash.contains(NEW));
        assert!(test.app.auth.check_password(NEW.into()).await);
        assert!(!test.app.auth.check_password(PASSWORD.into()).await);
        // The session of the old password is over.
        assert!(test.login().is_err());
        Ok(())
    }

    #[tokio::test]
    async fn two_changes_at_once() -> anyhow::Result<()> {
        let test = with_fake_tool()?;
        let other = "navets-verts-456";
        let (first, second) = tokio::join!(
            change(&test.app, fields(PASSWORD, NEW, NEW)),
            change(&test.app, fields(PASSWORD, other, other)),
        );
        // The second one checks its current password against the new one.
        assert_eq!(first, Ok(PasswordChange::Changed));
        assert_eq!(second, Err(WRONG_CURRENT));
        assert!(test.app.auth.check_password(NEW.into()).await);
        Ok(())
    }

    #[tokio::test]
    async fn password_form_needs_the_csrf_token() -> anyhow::Result<()> {
        let test = with_fake_tool()?;
        let (cookie, _) = test.login()?;
        let forged = axum::extract::Request::post("/system-info/password")
            .header("host", "lapin.local")
            .header("cookie", cookie)
            .header("content-type", "application/x-www-form-urlencoded")
            .body(axum::body::Body::from(format!(
                "current_password={PASSWORD}&new_password={NEW}&confirm_password={NEW}"
            )))?;
        assert_eq!(test.send(forged).await?.status(), StatusCode::FORBIDDEN);
        assert!(test.app.auth.check_password(PASSWORD.into()).await);
        Ok(())
    }

    /// The form: a refusal sends back to the page, which says why (its code
    /// in the address, never a password); a change ends the session.
    #[tokio::test]
    async fn password_form() -> anyhow::Result<()> {
        let test = with_fake_tool()?;
        let page = body_text(test.get("/system-info/").await?).await?;
        assert!(page.contains("action=\"/system-info/password\""), "{page}");
        assert!(page.contains("name=\"new_password\""), "{page}");
        let form = |current: &'static str, new: &'static str, confirm: &'static str| {
            [
                ("current_password", current),
                ("new_password", new),
                ("confirm_password", confirm),
            ]
        };
        let refused = test
            .post_form(
                "/system-info/password",
                &form(PASSWORD, NEW, "autre-chose-1"),
            )
            .await?;
        assert_eq!(refused.status(), StatusCode::SEE_OTHER);
        let location = refused.headers()[LOCATION].to_str()?.to_owned();
        assert_eq!(location, "/system-info/?refus=password-mismatch#password");
        let page = body_text(test.get(&location).await?).await?;
        assert!(
            page.contains("<p class=\"alert bad\" role=\"alert\" data-refusal>Le nouveau mot de passe et sa confirmation diffèrent.</p>"),
            "{page}"
        );
        let wrong = test
            .post_form("/system-info/password", &form("navets-456", NEW, NEW))
            .await?;
        assert_eq!(
            wrong.headers()[LOCATION],
            "/system-info/?refus=password-wrong#password"
        );
        let page = body_text(test.get("/system-info/?refus=password-wrong").await?).await?;
        assert!(page.contains("Le mot de passe actuel est faux."), "{page}");
        // An unknown code says nothing.
        let page = body_text(test.get("/system-info/?refus=%3Cb%3E").await?).await?;
        assert!(!page.contains("alert bad"), "{page}");
        let changed = test
            .post_form("/system-info/password", &form(PASSWORD, NEW, NEW))
            .await?;
        assert_eq!(changed.status(), StatusCode::SEE_OTHER);
        assert_eq!(changed.headers()[LOCATION], "/login?changed=true");
        assert!(test.app.auth.check_password(NEW.into()).await);
        Ok(())
    }

    /// The row of the address on the Internet: the page shows it loading
    /// and asks nothing itself; its card shows the address the STUN server
    /// sees, with its note, then the one kept; it says so when none is
    /// found (a port where no server answers).
    #[tokio::test]
    async fn internet_address_card() -> anyhow::Result<()> {
        use nabhttp::stun::fake::{Fake, FakeServer};
        let server = FakeServer::start(Fake::Answers).await?;
        let address = server.address.clone();
        let test = TestApp::new(|settings| settings.stun_server = address)?;
        let page = body_text(test.get("/system-info/").await?).await?;
        assert!(
            page.contains("<div data-card=\"/system-info/internet-address\" data-pending><dt>Adresse internet</dt><dd class=\"text summary-text\">Chargement…</dd></div>"),
            "{page}"
        );
        assert_eq!(server.requests(), 0, "the page does not wait for it");
        for _ in 0..2 {
            let card = body_text(test.get("/system-info/internet-address").await?).await?;
            assert!(card.contains("<dd>192.0.2.1<p class=\"note\">L&#39;adresse de votre box sur Internet. Pour la connaître, le lapin la demande à Cloudflare"), "{card}");
        }
        assert_eq!(server.requests(), 1, "kept");
        let closed = std::net::UdpSocket::bind("127.0.0.1:0")?
            .local_addr()?
            .to_string();
        let test = TestApp::new(|settings| settings.stun_server = closed)?;
        let card = body_text(test.get("/system-info/internet-address").await?).await?;
        assert!(
            card.contains(
                "<dd class=\"text\">Adresse internet introuvable pour l&#39;instant : rechargez la page plus tard.</dd>"
            ),
            "{card}"
        );
        Ok(())
    }

    /// Advice under the backup, given only while a password protects the
    /// interface.
    const CHANGE_IT: &str = "ce qui ferme toutes les sessions";

    /// The button « Remove the password » of the page: the interface opens
    /// again.
    #[tokio::test]
    async fn remove_button_opens_the_interface() -> anyhow::Result<()> {
        let test = with_fake_tool()?;
        let page = body_text(test.get("/system-info/").await?).await?;
        assert!(page.contains("name=\"remove\" value=\"true\""), "{page}");
        assert!(page.contains(CHANGE_IT), "{page}");
        let removed = test
            .post_form(
                "/system-info/password",
                &[("current_password", PASSWORD), ("remove", "true")],
            )
            .await?;
        assert_eq!(removed.status(), StatusCode::SEE_OTHER);
        assert!(test.app.auth.is_open());
        // Without a password, the backup advice no longer asks to change it,
        // and the row keeps its name. (Open interface: no session needed.)
        let open = axum::extract::Request::get("/system-info/").body(Body::empty())?;
        let page = body_text(test.send(open).await?).await?;
        assert!(!page.contains(CHANGE_IT), "{page}");
        assert!(page.contains(">Mot de passe de l"), "{page}");
        Ok(())
    }

    /// `refus` given twice (an address typed or kept): the page, never a
    /// 400; the last code says why.
    #[tokio::test]
    async fn refusal_flag_given_twice() -> anyhow::Result<()> {
        let test = with_fake_tool()?;
        let page = test
            .get("/system-info/?refus=password-mismatch&refus=password-wrong")
            .await?;
        assert_eq!(page.status(), StatusCode::OK);
        let page = body_text(page).await?;
        assert!(page.contains("Le mot de passe actuel est faux."), "{page}");
        assert!(page.contains("data-refusal"), "{page}");
        Ok(())
    }

    /// A current password longer than any accepted one is wrong, without
    /// its hash (as at the login).
    #[tokio::test]
    async fn current_password_too_long() -> anyhow::Result<()> {
        let test = with_fake_tool()?;
        let long = "r".repeat(MAXIMUM_PASSWORD_CHARS + 1);
        assert_eq!(
            change(&test.app, fields(&long, NEW, NEW)).await,
            Err(WRONG_CURRENT)
        );
        assert!(test.app.auth.check_password(PASSWORD.into()).await);
        Ok(())
    }

    /// The tool refuses anything but an Argon2id hash in PHC form, with the
    /// parameters of `hash_password` (those of `argon2::Params::default()`).
    #[test]
    fn the_tool_checks_the_hash() -> anyhow::Result<()> {
        use std::io::Write;
        let tool = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("nabweb-password");
        let check = |input: &str| -> anyhow::Result<bool> {
            let mut child = std::process::Command::new("sh")
                .arg(&tool)
                .arg("--verifier")
                .stdin(std::process::Stdio::piped())
                .stderr(std::process::Stdio::null())
                .spawn()?;
            if let Some(mut stdin) = child.stdin.take() {
                stdin.write_all(input.as_bytes())?;
            }
            Ok(child.wait()?.success())
        };
        let real = crate::auth::hash_password(NEW)?;
        assert!(check(&format!("{real}\n"))?, "{real}");
        // The parameters of the script are those of nabweb-rs.
        let params = argon2::Params::default();
        let prefix = format!(
            "$argon2id$v=19$m={},t={},p={}$",
            params.m_cost(),
            params.t_cost(),
            params.p_cost()
        );
        assert!(real.starts_with(&prefix), "{real}");
        let script = std::fs::read_to_string(&tool)?;
        assert!(
            script.contains(&format!("\nPARAMETRES='{prefix}'\n")),
            "{prefix}"
        );
        let long = format!("$argon2id$v=19$m=19456,t=2,p=1$c2Fs${}", "A".repeat(240));
        // Empty: the password removed (the interface open).
        assert!(check("")? && check("\n")?);
        for bad in [
            " \n",
            "radis-roses-789\n",
            "$argon2i$v=19$m=19456,t=2,p=1$c2Fs$aGFzaA\n",
            "$argon2id$v=19$m=19456,t=2,p=1$c2Fs$aGFz aA\n",
            "$argon2id$v=19$m=19456,t=2,p=1$c2Fs$aGFzaA\nsecond line\n",
            "$argon2id$v=19$m=19456,t=2,p=1$$\n",
            "$argon2id$v=19$m=1;reboot,t=2,p=1$c2Fs$aGFzaA\n",
            // Other parameters: 4 GiB of memory for each login.
            "$argon2id$v=19$m=4194303,t=2,p=1$c2Fs$aGFzaA\n",
            "$argon2id$v=19$m=19456,t=2,p=1$c2Fs$aGFzaA$aGFzaA\n",
            "$argon2id$v=19$m=19456,t=2,p=1$c2Fs$\n",
            long.as_str(),
        ] {
            assert!(!check(bad)?, "{bad:?}");
        }
        Ok(())
    }

    /// The tag of the application nabshutdown: its form shows the mode
    /// written on it, and only shutdown or reboot are written.
    #[tokio::test]
    async fn shutdown_tags() -> anyhow::Result<()> {
        let test = TestApp::new(|_| {})?;
        let form = |data: &str| {
            test.request("GET", &format!("/nabshutdown/rfid-data?data={data}"))
                .and_then(|request| Ok(request.body(Body::empty())?))
        };
        let reboot = body_text(test.send(form("reboot")?).await?).await?;
        assert!(
            reboot.contains("<option value=\"reboot\" selected>"),
            "{reboot}"
        );
        let damaged = body_text(test.send(form("x")?).await?).await?;
        assert!(
            damaged.contains("<option value=\"shutdown\" selected>"),
            "{damaged}"
        );
        let write = |mode: &str| {
            test.request("POST", "/nabshutdown/rfid-data")
                .and_then(|request| {
                    Ok(request
                        .header("content-type", "application/x-www-form-urlencoded")
                        .body(Body::from(format!("nabshutdown_mode={mode}")))?)
                })
        };
        let written = test.send(write("reboot")?).await?;
        assert_eq!(body_json(written).await?, json!({"data": "reboot"}));
        for refused in ["halt", "", "reboot%0A"] {
            let response = test.send(write(refused)?).await?;
            assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{refused}");
        }
        Ok(())
    }

    #[test]
    fn os_details() {
        assert_eq!(
            pretty_name("PRETTY_NAME=\"Debian GNU/Linux 11 (bullseye)\"\nNAME=x"),
            Some("Debian GNU/Linux 11 (bullseye)")
        );
        assert_eq!(pretty_name("NAME=x\nPRETTY_NAME=\"y\""), None);
        assert_eq!(kernel_build("#1 SMP PREEMPT Debian"), "#1");
        assert_eq!(kernel_build("#1797 Fri"), "#1797");
        assert_eq!(kernel_build("SMP"), "SMP");
    }

    #[test]
    fn values_as_python_shows_them() {
        assert_eq!(shown(&json!(true)), "True");
        assert_eq!(shown(&json!(null)), "—");
        assert_eq!(shown(&json!(3)), "3");
        assert!(!truthy(&json!("")) && truthy(&json!(1)) && !truthy(&json!(null)));
    }

    #[tokio::test]
    async fn tests_and_shutdown() -> anyhow::Result<()> {
        let ok = json!({"type": "response", "status": "ok"});
        let (address, mut packets) = fake_nabd("idle", Some(ok)).await?;
        let test = TestApp::new(|settings| settings.nabd = address)?;
        let post = |uri: &str| -> anyhow::Result<axum::extract::Request> {
            Ok(test.request("POST", uri)?.body(Body::empty())?)
        };
        let answer = body_json(test.send(post("/system-info/test/leds")?).await?).await?;
        assert_eq!(answer["status"], "ok");
        assert_eq!(answer["result"]["request_id"], "test");
        assert_eq!(
            packets.recv().await,
            Some(json!({"type": "test", "test": "leds", "request_id": "test"}))
        );

        let refused = test.send(post("/system-info/test/sound")?).await?;
        assert_eq!(refused.status(), StatusCode::BAD_REQUEST);
        let refused = test.send(post("/system-info/shutdown/halt")?).await?;
        assert_eq!(
            body_json(refused).await?["message"],
            "mode: shutdown or reboot"
        );

        let answer = body_json(test.send(post("/system-info/shutdown/reboot")?).await?).await?;
        assert_eq!(answer["status"], "ok");
        assert_eq!(
            packets.recv().await,
            Some(json!({"type": "shutdown", "mode": "reboot", "request_id": "shutdown"}))
        );
        assert!(packets.try_recv().is_err(), "nothing else sent to nabd");

        let no_nabd = TestApp::new(|_| {})?;
        let answer = body_json(
            no_nabd
                .send(
                    no_nabd
                        .request("POST", "/system-info/test/ears")?
                        .body(Body::empty())?,
                )
                .await?,
        )
        .await?;
        assert_eq!(
            answer,
            json!({
                "status": "error", "class": "NabdError", "state": null,
                "message": Lang::French.t(crate::app::NOT_RUNNING),
            })
        );
        Ok(())
    }

    /// An application whose sudo writes each command it is given, one per
    /// line, to `started`.
    fn with_recording_sudo(started: &Path) -> anyhow::Result<TestApp> {
        let written = started.to_owned();
        TestApp::new(move |settings| {
            settings.sudo = vec![
                "sh".into(),
                "-c".into(),
                format!("echo \"$@\" >> '{}'", written.display()),
                "sudo".into(),
            ];
        })
    }

    /// The hand-over starts its unit with the words of the sudo rule,
    /// nothing from the browser. Asked twice (a double click), the same
    /// command twice: systemd runs the unit once.
    #[tokio::test]
    async fn hand_over_starts_its_unit() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let started = directory.path().join("started");
        let test = with_recording_sudo(&started)?;
        for _ in 0..2 {
            let answer = test
                .send(
                    test.request("POST", "/system-info/hand-over")?
                        .body(Body::from("unit=../../x"))?,
                )
                .await?;
            assert_eq!(answer.status(), StatusCode::OK);
            assert_eq!(body_json(answer).await?, json!({"status": "ok"}));
        }
        let command = "/bin/systemctl start --no-block nabweb-hand-over.service";
        assert_eq!(
            std::fs::read_to_string(&started)?,
            format!("{command}\n{command}\n")
        );
        Ok(())
    }

    /// Handed over, the rabbit forgets the yes of its owner to the count:
    /// the Rabbit page asks its new owner again, and the confirmation says
    /// so.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn hand_over_forgets_the_count() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let started = directory.path().join("started");
        let written = started.clone();
        let test = TestApp::with_database(move |settings| {
            settings.sudo = vec![
                "sh".into(),
                "-c".into(),
                format!("echo \"$@\" >> '{}'", written.display()),
                "sudo".into(),
            ];
        })
        .await?;
        let db = test.app.db.client().await?;
        crate::db::set_locale(&db, "fr_FR").await?;
        db.execute("UPDATE nabz_census SET answer = true WHERE id = 1", &[])
            .await?;
        let home = body_text(test.get("/").await?).await?;
        assert!(!home.contains("id=\"census-question\""), "{home}");
        let page = body_text(test.get("/system-info/").await?).await?;
        assert!(page.contains("compté parmi les lapins nabz"), "{page}");
        let answer = test
            .send(
                test.request("POST", "/system-info/hand-over")?
                    .body(Body::empty())?,
            )
            .await?;
        assert_eq!(answer.status(), StatusCode::OK);
        assert!(started.exists());
        let row = db
            .query_one("SELECT answer FROM nabz_census WHERE id = 1", &[])
            .await?;
        assert_eq!(row.try_get::<_, Option<bool>>(0)?, None);
        let home = body_text(test.get("/").await?).await?;
        assert!(home.contains("id=\"census-question\""), "{home}");
        Ok(())
    }

    /// Refused while an upgrade of nabz, or of the system, started from the
    /// page: nothing started.
    #[tokio::test]
    async fn hand_over_refused_during_an_upgrade() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let started = directory.path().join("started");
        let queued: [fn(&App); 2] = [
            |app| app.upgrade_start.queued_for_tests(),
            |app| app.system_start.queued_for_tests(),
        ];
        for queue in queued {
            let test = with_recording_sudo(&started)?;
            queue(&test.app);
            let refused = test
                .send(
                    test.request("POST", "/system-info/hand-over")?
                        .body(Body::empty())?,
                )
                .await?;
            assert_eq!(refused.status(), StatusCode::CONFLICT);
            assert_eq!(
                body_json(refused).await?["message"],
                Lang::French.t(HAND_OVER_BUSY)
            );
        }
        assert!(!started.exists());
        Ok(())
    }

    /// A unit that cannot start says so, in the language of the page; a
    /// request without the CSRF token starts nothing, nor one made while a
    /// backup, a restore or the installation runs (said at once).
    #[tokio::test]
    async fn hand_over_refused_or_failed() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let started = directory.path().join("started");
        let test = with_recording_sudo(&started)?;
        let (cookie, _) = test.login()?;
        let forged = axum::extract::Request::post("/system-info/hand-over")
            .header("host", "lapin.local")
            .header("cookie", cookie)
            .body(Body::empty())?;
        assert_eq!(test.send(forged).await?.status(), StatusCode::FORBIDDEN);
        assert!(!started.exists());

        let post = || -> anyhow::Result<axum::extract::Request> {
            Ok(test
                .request("POST", "/system-info/hand-over")?
                .body(Body::empty())?)
        };
        let backup = Arc::clone(&test.app.backups).try_acquire_owned()?;
        let refused = test.send(post()?).await?;
        assert_eq!(refused.status(), StatusCode::CONFLICT);
        assert_eq!(
            body_json(refused).await?["message"],
            Lang::French.t(HAND_OVER_BUSY)
        );
        drop(backup);
        let receiving = test.app.restores.try_lock()?;
        let refused = test.send(post()?).await?;
        assert_eq!(refused.status(), StatusCode::CONFLICT);
        drop(receiving);
        std::fs::write(&test.app.settings.install_stage, "1")?;
        let refused = test.send(post()?).await?;
        assert_eq!(refused.status(), StatusCode::CONFLICT);
        assert_eq!(
            body_json(refused).await?["message"],
            Lang::French.t(HAND_OVER_INSTALLING)
        );
        assert!(!started.exists(), "nothing started while busy");
        std::fs::write(&test.app.settings.install_stage, "2")?;
        assert_eq!(test.send(post()?).await?.status(), StatusCode::OK);
        assert!(started.exists());

        let failing = TestApp::new(|_| {})?;
        let answer = failing
            .send(
                failing
                    .request("POST", "/system-info/hand-over")?
                    .body(Body::empty())?,
            )
            .await?;
        assert_eq!(answer.status(), StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(
            body_json(answer).await?["message"],
            Lang::French.t(HAND_OVER_FAILED)
        );
        Ok(())
    }
}
