//! System page (pynab: `NabWebSytemInfoView`, `NabWebHardwareTestView`,
//! `NabWebShutdownView`, nabweb/views.py): the system, nabd and the
//! hardware, tests of the LEDs and ears, reboot and shutdown. Packets for
//! nabd are built as JSON, their values taken from fixed lists.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use askama::Template;
use axum::Extension;
use axum::extract::{Form, Path as UrlPath, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde_json::{Value, json};

use crate::app::{App, AppError, Page, html, json_error, page_locale};
use crate::auth::Session;
use crate::commands::output_of;
use crate::dates::duration;
use crate::i18n::{Html, Lang};

/// Tests of nabd.
const TESTS: [&str; 2] = ["ears", "leds"];
/// Modes of nabd's shutdown.
pub const SHUTDOWN_MODES: [&str; 2] = ["shutdown", "reboot"];
const GESTALT_WAIT: Duration = Duration::from_secs(1);
const TEST_WAIT: Duration = Duration::from_secs(30);
const SHUTDOWN_WAIT: Duration = Duration::from_secs(30);
const COMMAND_WAIT: Duration = Duration::from_secs(10);

/// `{"status": "ok", "result": …}` or `{"status": "error", "message": …}`
/// (`query_gestalt`).
pub async fn gestalt(app: &App) -> Value {
    match app
        .nabd
        .request(json!({"type": "gestalt"}), GESTALT_WAIT, false)
        .await
    {
        Ok(result) => json!({"status": "ok", "result": result}),
        Err(error) => json!({"status": "error", "message": error.to_string()}),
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
    ssh: String,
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
    let uptime = std::fs::read_to_string("/proc/uptime")
        .ok()
        .and_then(|uptime| uptime.split_whitespace().next()?.parse::<f64>().ok())
        .map_or(0, |seconds| seconds as i64);
    let mut ssh = output_of(&["/bin/systemctl", "is-active", "dropbear"], COMMAND_WAIT).await;
    if ssh == "inactive" {
        ssh = output_of(&["/bin/systemctl", "is-active", "ssh"], COMMAND_WAIT).await;
    }
    if ssh == "active" && Path::new("/run/sshwarn").is_file() {
        ssh = "sshwarn".to_owned();
    }
    Os {
        variant,
        version,
        hostname: output_of(&["hostname"], COMMAND_WAIT).await,
        address: output_of(&["hostname", "-I"], COMMAND_WAIT).await,
        network: output_of(&["iwgetid", "-r"], COMMAND_WAIT).await,
        uptime: duration(lang, uptime),
        ssh,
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
}

/// Django's `{{ value }}` of a JSON value.
fn shown(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Null => "None".to_owned(),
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
    }
}

#[derive(Template)]
#[template(path = "system-info.html")]
struct SystemInfo {
    page: Page,
    os: Os,
    os_title: Html,
    computer: String,
    nabd: Nabd,
}

pub async fn page(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
) -> Result<Response, AppError> {
    let locale = app.locale().await?;
    let page = app.page(&locale, &session, "/system-info/");
    let lang = page.lang;
    let gestalt = gestalt(&app).await;
    let os = os_info(lang).await;
    let info = SystemInfo {
        os_title: lang.blocktrans("%(variant)s OS", [("variant", os.variant)]),
        os,
        computer: device_model(),
        nabd: nabd_view(lang, &gestalt),
        page,
    };
    html(&info, &locale)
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
        Err(error) => json!({"status": "error", "message": error.to_string()}),
    };
    axum::Json(body).into_response()
}

/// Asks nabd to shut down or reboot the rabbit (`os_shutdown`).
pub async fn os_shutdown(app: &App, mode: &str) -> Value {
    let packet = json!({"type": "shutdown", "mode": mode});
    match app.nabd.request(packet, SHUTDOWN_WAIT, false).await {
        Ok(result) => json!({"status": "ok", "result": result}),
        Err(error) => json!({"status": "error", "message": error.to_string()}),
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
    use crate::nabd::tests::fake_nabd;
    use axum::body::Body;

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
        assert_eq!(shown(&json!(null)), "None");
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
            json!({"status": "error", "message": "Nabd is not running."})
        );
        Ok(())
    }
}
