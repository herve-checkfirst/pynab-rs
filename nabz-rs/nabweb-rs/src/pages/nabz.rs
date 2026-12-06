//! Tools of the nabz theme, used by `static/nabweb/nabz/nabz-outils.js`
//! (pynab: nabweb/nabz.py): speaker volume, sounds of the rabbit, and the
//! "shut down" NFC tag. Answers: `{"status": "ok", …}` or
//! `{"status": "error", "message": …}` with an HTTP error code.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::body::Bytes;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, Method, StatusCode};
use axum::response::Response;
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::app::{App, AppError, json_error, json_ok};
use crate::commands::VOLUME_TOOL;
use crate::nabd::NabdError;

const SOUND_EXTENSIONS: [&str; 3] = ["mp3", "wav", "ogg"];
/// nabd answers a command at the end of the sound: the answer is not
/// awaited longer, the sound is then considered as started.
const PLAY_WAIT: Duration = Duration::from_secs(2);
/// A sound not started within this delay (rabbit asleep…) is dropped.
const PLAY_EXPIRATION: Duration = Duration::from_secs(120);
const SHUTDOWN_WAIT: Duration = Duration::from_secs(30);
const SHUTDOWN_MODES: [&str; 2] = ["shutdown", "reboot"];
const LOCAL_ADDRESSES: [&str; 2] = ["127.0.0.1", "::1"];
/// Listing the folders reads every sound (seconds on a Pi Zero).
const FOLDERS_CACHE: Duration = Duration::from_secs(600);

/// Volume printed by nabz-volume (0-100).
pub fn parse_volume(output: &str) -> Option<u8> {
    let digits = output.trim();
    if digits.is_empty() || digits.len() > 3 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok().filter(|volume| *volume <= 100)
}

/// A sound or a folder of sounds as nabd names them (`app/…/file.mp3`),
/// never outside the sounds (no `..`).
pub fn valid_sound_path(value: &str) -> bool {
    let allowed = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let bytes = value.as_bytes();
    bytes.first().is_some_and(|&b| allowed(b))
        && bytes.len() <= 201
        && bytes.iter().all(|&b| allowed(b) || b"./-".contains(&b))
        && !value.split('/').any(|part| part == "..")
}

/// `fr_FR/…`: sounds of one language.
fn is_locale_dir(relative: &str) -> bool {
    let b = relative.as_bytes();
    b.len() >= 6
        && b[..2].iter().all(u8::is_ascii_lowercase)
        && b[2] == b'_'
        && b[3..5].iter().all(u8::is_ascii_uppercase)
        && b[5] == b'/'
}

fn is_sound(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| SOUND_EXTENSIONS.contains(&extension))
        && path.is_file()
}

/// `sounds/` directories of the applications.
fn sound_dirs(root: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    entries
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path().join("sounds"))
        .filter(|sounds| sounds.is_dir())
        .collect()
}

/// Files under `directory`, without following links to directories.
fn files_under(directory: &Path, files: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return;
    };
    for entry in entries.filter_map(|entry| entry.ok()) {
        match entry.file_type() {
            Ok(kind) if kind.is_dir() => files_under(&entry.path(), files),
            Ok(_) => files.push(entry.path()),
            Err(_) => {}
        }
    }
}

/// Playable sounds of every service (`app/…/file.mp3`), as nabd finds
/// them: in the rabbit's language, or common to all languages.
pub fn sound_resources(root: &Path, locale: &str) -> Vec<String> {
    let prefix = format!("{locale}/");
    let mut resources = BTreeSet::new();
    for sounds in sound_dirs(root) {
        let mut files = Vec::new();
        files_under(&sounds, &mut files);
        for path in files.iter().filter(|path| is_sound(path)) {
            let Some(relative) = path.strip_prefix(&sounds).ok().and_then(Path::to_str) else {
                continue;
            };
            if let Some(resource) = relative.strip_prefix(&prefix) {
                resources.insert(resource.to_owned());
            } else if !is_locale_dir(relative) {
                resources.insert(relative.to_owned());
            }
        }
    }
    resources.into_iter().collect()
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Folder {
    folder: String,
    count: usize,
}

/// Folders and their number of sounds.
pub fn folders(resources: &[String]) -> Vec<Folder> {
    let mut counts = BTreeMap::new();
    for resource in resources {
        let folder = resource.rsplit_once('/').map_or("", |(folder, _)| folder);
        *counts.entry(folder).or_insert(0) += 1;
    }
    counts
        .into_iter()
        .map(|(folder, count)| Folder {
            folder: folder.to_owned(),
            count,
        })
        .collect()
}

/// Sounds directly in a folder, in the rabbit's language or common to all.
pub fn folder_sounds(root: &Path, locale: &str, folder: &str) -> Vec<String> {
    let mut names = BTreeSet::new();
    for sounds in sound_dirs(root) {
        for directory in [sounds.join(locale).join(folder), sounds.join(folder)] {
            let Ok(entries) = std::fs::read_dir(&directory) else {
                continue;
            };
            for path in entries
                .filter_map(|entry| entry.ok())
                .map(|entry| entry.path())
            {
                if let (true, Some(name)) =
                    (is_sound(&path), path.file_name().and_then(|n| n.to_str()))
                {
                    names.insert(name.to_owned());
                }
            }
        }
    }
    names
        .into_iter()
        .map(|name| format!("{folder}/{name}"))
        .collect()
}

/// Folders of sounds by locale, kept a while.
#[derive(Default)]
pub struct SoundsCache(Mutex<HashMap<String, (Instant, Vec<Folder>)>>);

impl SoundsCache {
    async fn folders(&self, root: &Path, locale: &str) -> Result<Vec<Folder>, AppError> {
        if let Ok(cache) = self.0.lock()
            && let Some((time, folders)) = cache.get(locale)
            && time.elapsed() < FOLDERS_CACHE
        {
            return Ok(folders.clone());
        }
        let (root, owned_locale) = (root.to_owned(), locale.to_owned());
        let found =
            tokio::task::spawn_blocking(move || folders(&sound_resources(&root, &owned_locale)))
                .await?;
        if let Ok(mut cache) = self.0.lock() {
            cache.insert(locale.to_owned(), (Instant::now(), found.clone()));
        }
        Ok(found)
    }
}

async fn sounds_of(app: &App, locale: &str, folder: &str) -> Result<Vec<String>, AppError> {
    let (root, locale, folder) = (
        app.settings.data_dir.clone(),
        locale.to_owned(),
        folder.to_owned(),
    );
    Ok(tokio::task::spawn_blocking(move || folder_sounds(&root, &locale, &folder)).await?)
}

/// The JSON object of a request; anything else counts as empty.
fn json_body(body: &[u8]) -> Map<String, Value> {
    match serde_json::from_slice(body) {
        Ok(Value::Object(object)) => object,
        _ => Map::new(),
    }
}

/// Volume after running nabz-volume (with a value: set it, kept after a
/// reboot), or None if the tool is missing, stuck or fails.
async fn run_volume_tool(app: &App, value: Option<u8>) -> Option<u8> {
    let value = value.map(|value| value.to_string());
    let mut command = vec![VOLUME_TOOL];
    command.extend(value.as_deref());
    match app.privileged.run(&command, None).await {
        Ok(output) => parse_volume(&output),
        Err(error) => {
            tracing::warn!("volume: {error:#}");
            None
        }
    }
}

fn volume_answer(volume: Option<u8>) -> Response {
    match volume {
        Some(volume) => json_ok(json!({ "volume": volume })),
        None => json_error(StatusCode::SERVICE_UNAVAILABLE, "volume unavailable"),
    }
}

/// GET: speaker volume (0-100).
pub async fn volume(State(app): State<Arc<App>>) -> Response {
    volume_answer(run_volume_tool(&app, None).await)
}

/// POST `{"volume": N}`: set and keep it.
pub async fn set_volume(State(app): State<Arc<App>>, body: Bytes) -> Response {
    let volume = json_body(&body)
        .get("volume")
        .and_then(Value::as_u64)
        .and_then(|volume| u8::try_from(volume).ok())
        .filter(|volume| *volume <= 100);
    let Some(volume) = volume else {
        return json_error(StatusCode::BAD_REQUEST, "volume: 0-100");
    };
    volume_answer(run_volume_tool(&app, Some(volume)).await)
}

/// GET: sound folders; GET `?folder=…`: the sounds of a folder.
pub async fn sounds(
    State(app): State<Arc<App>>,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Response, AppError> {
    let locale = app.locale().await?;
    let Some(folder) = query.get("folder") else {
        let folders = app.sounds.folders(&app.settings.data_dir, &locale).await?;
        return Ok(json_ok(json!({ "folders": folders })));
    };
    if !valid_sound_path(folder) {
        return Ok(json_error(StatusCode::BAD_REQUEST, "invalid folder"));
    }
    let sounds = sounds_of(&app, &locale, folder).await?;
    Ok(json_ok(json!({ "sounds": sounds })))
}

/// POST `{"sound": "nabsurprised/a.mp3"}`: play this sound on the rabbit;
/// POST `{"folder": "nabsurprised"}`: one of its sounds at random.
pub async fn play(State(app): State<Arc<App>>, body: Bytes) -> Result<Response, AppError> {
    let locale = app.locale().await?;
    let body = json_body(&body);
    let sound = if let Some(folder) = body.get("folder") {
        let mut choices = match folder.as_str().filter(|folder| valid_sound_path(folder)) {
            Some(folder) => sounds_of(&app, &locale, folder).await?,
            None => Vec::new(),
        };
        if choices.is_empty() {
            return Ok(json_error(
                StatusCode::BAD_REQUEST,
                "invalid or empty folder",
            ));
        }
        choices.swap_remove(fastrand::usize(..choices.len()))
    } else {
        let sound = body
            .get("sound")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let folder = sound.rsplit_once('/').map_or("", |(folder, _)| folder);
        if !valid_sound_path(sound)
            || !sounds_of(&app, &locale, folder)
                .await?
                .iter()
                .any(|s| s == sound)
        {
            return Ok(json_error(StatusCode::BAD_REQUEST, "unknown sound"));
        }
        sound.to_owned()
    };
    let expiration = jiff::Timestamp::now() + PLAY_EXPIRATION;
    let packet = json!({
        "type": "command",
        "sequence": [{"audio": [sound]}],
        "expiration": expiration.to_string(),
    });
    let answer = match app.nabd.request(packet, PLAY_WAIT, false).await {
        Ok(answer) => answer,
        // Still playing.
        Err(NabdError::Timeout(_)) => json!({"status": "ok"}),
        Err(error) => return Ok(json_error(StatusCode::BAD_GATEWAY, &error.to_string())),
    };
    if answer["status"] != "ok" {
        let message = answer["message"].as_str().unwrap_or("nabd");
        return Ok(json_error(StatusCode::BAD_GATEWAY, message));
    }
    Ok(json_ok(json!({ "sound": sound })))
}

/// Address of the client: nginx proxies every request and appends the one
/// it saw to `X-Forwarded-For` (the last value).
fn client_address(headers: &HeaderMap) -> &str {
    headers
        .get("x-forwarded-for")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.rsplit(',').next())
        .map_or("", str::trim)
}

/// GET `?mode=shutdown|reboot`: shut down or reboot the rabbit. Webhook of
/// the "shut down" NFC tag, called by the rabbit itself
/// (`http://127.0.0.1/nabz/shutdown`), without login: refused from any
/// other address.
pub async fn shutdown(
    State(app): State<Arc<App>>,
    method: Method,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    // HEAD runs GET handlers: it must not shut the rabbit down.
    if method == Method::HEAD {
        return json_error(StatusCode::METHOD_NOT_ALLOWED, "GET only");
    }
    if !LOCAL_ADDRESSES.contains(&client_address(&headers)) {
        return json_error(StatusCode::FORBIDDEN, "only the rabbit itself (NFC tag)");
    }
    let mode = query.get("mode").map_or("shutdown", String::as_str);
    if !SHUTDOWN_MODES.contains(&mode) {
        return json_error(StatusCode::BAD_REQUEST, "mode: shutdown or reboot");
    }
    let packet = json!({"type": "shutdown", "mode": mode});
    match app.nabd.request(packet, SHUTDOWN_WAIT, false).await {
        Ok(_) => json_ok(json!({ "mode": mode })),
        Err(error) => json_error(StatusCode::BAD_GATEWAY, &error.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::{TestApp, body_json};
    use crate::nabd::tests::fake_nabd;
    use axum::body::Body;
    use axum::extract::Request;

    #[test]
    fn volumes() {
        assert_eq!(parse_volume("42\n"), Some(42));
        assert_eq!(parse_volume(" 100 "), Some(100));
        assert_eq!(parse_volume("101"), None);
        assert_eq!(parse_volume("0042"), None);
        assert_eq!(parse_volume("-1"), None);
        assert_eq!(parse_volume(""), None);
    }

    #[test]
    fn sound_paths() {
        assert!(valid_sound_path("nabsurprised/a.mp3"));
        assert!(valid_sound_path("nabclockd/hours"));
        assert!(!valid_sound_path(""));
        assert!(!valid_sound_path("/etc/passwd"));
        assert!(!valid_sound_path("nabclockd/../../etc"));
        assert!(!valid_sound_path(".hidden"));
        assert!(!valid_sound_path("a b"));
        assert!(!valid_sound_path(&"a".repeat(202)));
        assert!(valid_sound_path("a..b/c"));
    }

    /// Sounds of two services, French and common.
    fn sounds_tree(root: &Path) -> std::io::Result<()> {
        for file in [
            "nabclockd/sounds/fr_FR/hours/1.mp3",
            "nabclockd/sounds/fr_FR/hours/2.mp3",
            "nabclockd/sounds/en_US/hours/1.mp3",
            "nabclockd/sounds/en_US/only-english/1.mp3",
            "nabsurprised/sounds/nabsurprised/a.mp3",
            "nabsurprised/sounds/nabsurprised/b.wav",
            "nabsurprised/sounds/nabsurprised/notes.txt",
            "nabsurprised/sounds/nabsurprised/deeper/c.ogg",
            "nabsurprised/sounds/top.mp3",
        ] {
            let path = root.join(file);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(path, "")?;
        }
        Ok(())
    }

    #[test]
    fn sounds_as_nabd_finds_them() -> std::io::Result<()> {
        let directory = tempfile::tempdir()?;
        sounds_tree(directory.path())?;
        let resources = sound_resources(directory.path(), "fr_FR");
        assert_eq!(
            resources,
            [
                "hours/1.mp3",
                "hours/2.mp3",
                "nabsurprised/a.mp3",
                "nabsurprised/b.wav",
                "nabsurprised/deeper/c.ogg",
                "top.mp3",
            ]
        );
        assert_eq!(
            folders(&resources),
            [
                Folder {
                    folder: "".into(),
                    count: 1
                },
                Folder {
                    folder: "hours".into(),
                    count: 2
                },
                Folder {
                    folder: "nabsurprised".into(),
                    count: 2
                },
                Folder {
                    folder: "nabsurprised/deeper".into(),
                    count: 1
                },
            ]
        );
        assert_eq!(
            folder_sounds(directory.path(), "fr_FR", "nabsurprised"),
            ["nabsurprised/a.mp3", "nabsurprised/b.wav"]
        );
        assert_eq!(
            folder_sounds(directory.path(), "en_US", "hours"),
            ["hours/1.mp3"]
        );
        assert!(folder_sounds(directory.path(), "fr_FR", "missing").is_empty());
        Ok(())
    }

    /// A fake sudo for nabz-volume ($1): prints the volume given, or 35.
    fn fake_sudo(directory: &Path) -> std::io::Result<String> {
        use std::os::unix::fs::PermissionsExt;
        let script = directory.join("fake-sudo");
        std::fs::write(&script, "#!/bin/sh\necho \"${2:-35}\"\n")?;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755))?;
        Ok(script.to_string_lossy().into_owned())
    }

    #[tokio::test]
    async fn volume_views() -> anyhow::Result<()> {
        let scripts = tempfile::tempdir()?;
        let sudo = fake_sudo(scripts.path())?;
        let test = TestApp::new(|settings| settings.sudo = vec![sudo])?;
        let get = test.request("GET", "/nabz/volume")?.body(Body::empty())?;
        let response = test.send(get).await?;
        assert_eq!(
            body_json(response).await?,
            json!({"status": "ok", "volume": 35})
        );

        let set = |body: &str| -> anyhow::Result<Request> {
            Ok(test
                .request("POST", "/nabz/volume")?
                .body(Body::from(body.to_owned()))?)
        };
        let response = test.send(set(r#"{"volume": 60}"#)?).await?;
        assert_eq!(
            body_json(response).await?,
            json!({"status": "ok", "volume": 60})
        );
        for bad in [
            r#"{"volume": 101}"#,
            r#"{"volume": true}"#,
            r#"{"volume": 5.0}"#,
            "[]",
            "x",
        ] {
            let response = test.send(set(bad)?).await?;
            assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{bad}");
            assert_eq!(
                body_json(response).await?,
                json!({"status": "error", "message": "volume: 0-100"})
            );
        }

        let broken = TestApp::new(|_| {})?;
        let get = broken.request("GET", "/nabz/volume")?.body(Body::empty())?;
        let response = broken.send(get).await?;
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        Ok(())
    }

    #[tokio::test]
    async fn shutdown_tag() -> anyhow::Result<()> {
        let ok = json!({"type": "response", "status": "ok"});
        let (address, mut packets) = fake_nabd("idle", Some(ok)).await?;
        let test = TestApp::new(|settings| settings.nabd = address)?;
        // No login: the rabbit calls it through nginx.
        let call = |method: &str, uri: &str, client: &str| {
            Request::builder()
                .method(method)
                .uri(uri)
                .header("x-forwarded-for", client)
                .body(Body::empty())
        };
        let response = test
            .send(call(
                "GET",
                "/nabz/shutdown?mode=reboot",
                "192.0.2.2, 127.0.0.1",
            )?)
            .await?;
        assert_eq!(
            body_json(response).await?,
            json!({"status": "ok", "mode": "reboot"})
        );
        let sent = packets.recv().await;
        assert_eq!(
            sent,
            Some(json!({"type": "shutdown", "mode": "reboot", "request_id": "shutdown"}))
        );

        let refused = [
            (
                "GET",
                "/nabz/shutdown",
                "198.51.100.20",
                StatusCode::FORBIDDEN,
            ),
            (
                "GET",
                "/nabz/shutdown",
                "127.0.0.1, 198.51.100.20",
                StatusCode::FORBIDDEN,
            ),
            (
                "GET",
                "/nabz/shutdown?mode=halt",
                "127.0.0.1",
                StatusCode::BAD_REQUEST,
            ),
            (
                "HEAD",
                "/nabz/shutdown",
                "127.0.0.1",
                StatusCode::METHOD_NOT_ALLOWED,
            ),
            (
                "POST",
                "/nabz/shutdown",
                "127.0.0.1",
                StatusCode::METHOD_NOT_ALLOWED,
            ),
        ];
        for (method, uri, client, status) in refused {
            let response = test.send(call(method, uri, client)?).await?;
            assert_eq!(response.status(), status, "{method} {uri} {client}");
        }
        assert!(packets.try_recv().is_err(), "nothing else sent to nabd");

        let no_nabd = TestApp::new(|_| {})?;
        let response = no_nabd.send(call("GET", "/nabz/shutdown", "::1")?).await?;
        assert_eq!(response.status(), StatusCode::BAD_GATEWAY);
        assert_eq!(
            body_json(response).await?,
            json!({"status": "error", "message": "Nabd is not running."})
        );
        Ok(())
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn sounds_views() -> anyhow::Result<()> {
        let test = TestApp::with_database(|_| {}).await?;
        sounds_tree(test.directory.path())?;
        let response = test.get("/nabz/sounds").await?;
        let folders = body_json(response).await?;
        assert_eq!(folders["status"], "ok");
        assert_eq!(
            folders["folders"][1],
            json!({"folder": "hours", "count": 2})
        );
        let response = test.get("/nabz/sounds?folder=nabsurprised").await?;
        assert_eq!(
            body_json(response).await?,
            json!({"status": "ok", "sounds": ["nabsurprised/a.mp3", "nabsurprised/b.wav"]})
        );
        let response = test.get("/nabz/sounds?folder=../etc").await?;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert_eq!(
            body_json(response).await?,
            json!({"status": "error", "message": "invalid folder"})
        );
        Ok(())
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn play_views() -> anyhow::Result<()> {
        let ok = json!({"type": "response", "status": "ok"});
        let (address, mut packets) = fake_nabd("idle", Some(ok)).await?;
        let test = TestApp::with_database(|settings| settings.nabd = address).await?;
        sounds_tree(test.directory.path())?;
        let play = |body: &str| -> anyhow::Result<Request> {
            Ok(test
                .request("POST", "/nabz/sounds/play")?
                .body(Body::from(body.to_owned()))?)
        };
        let response = test.send(play(r#"{"sound": "hours/2.mp3"}"#)?).await?;
        assert_eq!(
            body_json(response).await?,
            json!({"status": "ok", "sound": "hours/2.mp3"})
        );
        let packet = packets.recv().await.unwrap_or_default();
        assert_eq!(packet["sequence"], json!([{"audio": ["hours/2.mp3"]}]));
        let expiration: jiff::Timestamp =
            packet["expiration"].as_str().unwrap_or_default().parse()?;
        assert!(expiration > jiff::Timestamp::now());

        let response = test.send(play(r#"{"folder": "nabsurprised"}"#)?).await?;
        let sound = body_json(response).await?["sound"].clone();
        assert!(
            sound == "nabsurprised/a.mp3" || sound == "nabsurprised/b.wav",
            "{sound}"
        );

        let refused = [
            (r#"{"sound": "hours/3.mp3"}"#, "unknown sound"),
            (r#"{"sound": "../hours/1.mp3"}"#, "unknown sound"),
            (r#"{}"#, "unknown sound"),
            (r#"{"folder": "missing"}"#, "invalid or empty folder"),
            (r#"{"folder": null}"#, "invalid or empty folder"),
            // As with Django: the sounds of no folder are listed as
            // "/top.mp3", and cannot be played.
            (r#"{"sound": "top.mp3"}"#, "unknown sound"),
        ];
        for (body, message) in refused {
            let response = test.send(play(body)?).await?;
            assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{body}");
            assert_eq!(body_json(response).await?["message"], message, "{body}");
        }

        // nabd plays without answering in time: the sound is playing.
        let (address, _packets) = fake_nabd("idle", None).await?;
        let silent = TestApp::with_database(|settings| settings.nabd = address).await?;
        sounds_tree(silent.directory.path())?;
        let request = silent.request("POST", "/nabz/sounds/play")?;
        let response = silent
            .send(request.body(Body::from(r#"{"sound": "hours/1.mp3"}"#))?)
            .await?;
        assert_eq!(
            body_json(response).await?,
            json!({"status": "ok", "sound": "hours/1.mp3"})
        );
        Ok(())
    }
}
