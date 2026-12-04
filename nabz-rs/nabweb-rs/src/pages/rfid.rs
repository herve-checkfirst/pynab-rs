//! NFC tags page (`NabWebRfidView`, `NabWebRfidReadView`,
//! `NabWebRfidWriteView` of `nabweb/views.py`): reading a tag through
//! nabd's interactive mode, then writing it. The answers keep Django's
//! form, read by the page's script: always 200, `status` ok, timeout or
//! error.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use askama::Template;
use axum::Extension;
use axum::extract::{Form, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde_json::{Value, json};

use crate::app::{App, AppError, Page, html, json_error};
use crate::auth::Session;
use crate::nabd::NabdError;
use crate::pages::system::gestalt;
use crate::services::rfid_applications;

const READ_WAIT: Duration = Duration::from_secs(30);
const WRITE_WAIT: Duration = Duration::from_secs(30);
const NO_TAG: &str = "No RFID tag was detected.";

#[derive(Template)]
#[template(path = "rfid.html")]
struct Rfid {
    page: Page,
    /// nabd did not answer.
    rfid_error: Option<String>,
    rfid_available: bool,
    rfid_services: Vec<(&'static str, &'static str)>,
}

pub async fn page(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
) -> Result<Response, AppError> {
    let locale = app.locale().await?;
    let gestalt = gestalt(&app).await;
    let rfid_error = (gestalt["status"] == "error")
        .then(|| gestalt["message"].as_str().unwrap_or_default().to_owned());
    let rfid = Rfid {
        page: app.page(&locale, &session, "/rfid/"),
        rfid_available: rfid_error.is_none() && gestalt["result"]["hardware"]["rfid"] == true,
        rfid_error,
        rfid_services: rfid_applications(),
    };
    html(&rfid, &locale)
}

/// POST: the next tag put on the rabbit's nose.
pub async fn read(State(app): State<Arc<App>>) -> Response {
    let body = match app.nabd.read_tag(READ_WAIT).await {
        Ok(Some(event)) => json!({"status": "ok", "event": event}),
        Ok(None) => json!({"status": "timeout", "message": NO_TAG}),
        Err(error) => json!({"status": "error", "message": error.to_string()}),
    };
    axum::Json(body).into_response()
}

/// POST `tech`, `uid`, `picture`, `app`, `data`: writes the tag.
pub async fn write(
    State(app): State<Arc<App>>,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    let field = |name: &str| form.get(name).cloned();
    let (Some(tech), Some(uid), Some(picture), Some(application)) =
        (field("tech"), field("uid"), field("picture"), field("app"))
    else {
        return json_error(StatusCode::BAD_REQUEST, "Missing arguments.");
    };
    let data = field("data").unwrap_or_default();
    let Ok(number) = picture.trim().parse::<i64>() else {
        return json_error(StatusCode::BAD_REQUEST, "picture: a number");
    };
    let packet = json!({
        "type": "rfid_write", "tech": tech, "uid": uid, "picture": number, "app": application, "data": data,
    });
    let rfid =
        json!({"tech": tech, "uid": uid, "picture": picture, "app": application, "data": data});
    let body = match app.nabd.request(packet, WRITE_WAIT, true).await {
        Ok(answer) => {
            let mut body = json!({"status": answer["status"].clone(), "rfid": rfid});
            if let (Some(object), Some(message)) = (body.as_object_mut(), answer.get("message")) {
                object.insert("message".into(), message.clone());
            }
            body
        }
        Err(NabdError::Timeout(_)) => json!({"status": "timeout", "message": NO_TAG}),
        Err(error) => json!({"status": "error", "message": error.to_string()}),
    };
    axum::Json::<Value>(body).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::{TestApp, body_json};
    use crate::nabd::tests::{fake_nabd, scripted_nabd};
    use axum::body::Body;

    #[tokio::test]
    async fn read_and_write() -> anyhow::Result<()> {
        let (address, _packets) = scripted_nabd("idle", |packet| match packet["type"].as_str() {
            Some("mode") => vec![json!({"type": "response", "request_id": "mode", "status": "ok"})],
            Some("command") => vec![json!({"type": "rfid_event", "event": "detected", "uid": "d0:02", "support": "empty"})],
            Some("rfid_write") => vec![json!({"type": "response", "request_id": "rfid_write", "status": "error", "message": "MalformedPacket"})],
            _ => Vec::new(),
        })
        .await?;
        let test = TestApp::new(|settings| settings.nabd = address)?;
        let read = test.request("POST", "/rfid/read")?.body(Body::empty())?;
        let answer = body_json(test.send(read).await?).await?;
        assert_eq!(answer["status"], "ok");
        assert_eq!(answer["event"]["uid"], "d0:02");

        let form = |body: &'static str| -> anyhow::Result<axum::extract::Request> {
            Ok(test
                .request("POST", "/rfid/write")?
                .header("content-type", "application/x-www-form-urlencoded")
                .body(Body::from(body))?)
        };
        let answer = body_json(
            test.send(form(
                "tech=st25tb&uid=d0%3A02&picture=007&app=nabclockd&data=%01",
            )?)
            .await?,
        )
        .await?;
        assert_eq!(
            answer,
            json!({"status": "error", "message": "MalformedPacket",
                   "rfid": {"tech": "st25tb", "uid": "d0:02", "picture": "007", "app": "nabclockd", "data": "\u{1}"}})
        );
        let missing = test.send(form("tech=st25tb&uid=1")?).await?;
        assert_eq!(missing.status(), StatusCode::BAD_REQUEST);
        assert_eq!(body_json(missing).await?["message"], "Missing arguments.");
        let not_number = test.send(form("tech=a&uid=1&picture=x&app=255")?).await?;
        assert_eq!(body_json(not_number).await?["message"], "picture: a number");

        let (asleep, _packets) = fake_nabd("asleep", None).await?;
        let busy = TestApp::new(|settings| settings.nabd = asleep)?;
        let read = busy.request("POST", "/rfid/read")?.body(Body::empty())?;
        assert_eq!(
            body_json(busy.send(read).await?).await?,
            json!({"status": "error", "message": "Nabaztag is busy (asleep)"})
        );
        Ok(())
    }
}
