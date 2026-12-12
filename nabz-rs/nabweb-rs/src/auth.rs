//! Password, sessions and CSRF tokens.
//!
//! - The password: its Argon2id hash (PHC string) in a file readable by root
//!   and nabweb only, set on the System page or by `nabweb-rs password`.
//!   Optional, as in pynab: without it (no file, or an empty one), the
//!   interface is open and every visitor gets a session (`session_or_open`);
//!   a file that exists but cannot be read keeps it closed.
//! - The session: a cookie signed with Django's secret key (HMAC-SHA256),
//!   `issued:nonce:password-tag:signature`. Nothing is stored on the server:
//!   it ends after `SESSION_LIFETIME`, or when the password changes (the tag
//!   no longer matches).
//! - The CSRF token, derived from the session nonce: the pages send it as
//!   Django's did (`csrfmiddlewaretoken` field or `X-CSRFToken` header).
//! - The password given again: the actions that give rights on the rabbit
//!   (installing from an address, its settings, SSH) ask for it, since a
//!   page of a third-party application is served on the same origin and
//!   could act with the session (but not know the password). Right, it
//!   opens a window of `CONFIRMATION_WINDOW` for that session, kept here.

use std::io::{BufRead, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use argon2::{Argon2, PasswordHasher, PasswordVerifier};
use axum::http::HeaderMap;
use axum::http::header::COOKIE;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as BASE64;
use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;

pub const SESSION_COOKIE: &str = "nabweb_session";
pub const SESSION_LIFETIME: Duration = Duration::from_secs(30 * 24 * 3600);
/// A failed attempt holds the next ones this long.
const FAILED_LOGIN_DELAY: Duration = Duration::from_secs(1);
pub const MINIMUM_PASSWORD_CHARS: usize = 8;
/// A longer password is refused: its hash would only cost time.
pub const MAXIMUM_PASSWORD_CHARS: usize = 1024;
/// How long a password given again opens the actions that give rights.
pub const CONFIRMATION_WINDOW: Duration = Duration::from_secs(5 * 60);

type HmacSha256 = Hmac<Sha256>;

/// An open session (the request carried a valid cookie).
#[derive(Debug, Clone)]
pub struct Session {
    nonce: String,
}

/// The password of the interface, as its file says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Password {
    /// No password (no file, or an empty one): the interface is open.
    Open,
    /// Its Argon2id hash.
    Set(String),
    /// A file that cannot be read: the interface stays closed.
    Unreadable,
}

pub struct Auth {
    /// HMAC keyed with the secret key, cloned for each signature.
    keyed: HmacSha256,
    password_file: PathBuf,
    /// One password check at a time.
    attempts: tokio::sync::Mutex<()>,
    /// One change of the password at a time (System page): the check of the
    /// current one, the hash and the writing of the new one.
    pub changes: tokio::sync::Mutex<()>,
    /// The sessions that gave the password again, and when (see
    /// [`Auth::confirm`]).
    confirmed: std::sync::Mutex<Vec<(String, std::time::Instant)>>,
}

impl Auth {
    pub fn new(key: &[u8], password_file: &Path) -> Result<Auth> {
        Ok(Auth {
            keyed: HmacSha256::new_from_slice(key)
                .map_err(|error| anyhow::anyhow!("secret key: {error}"))?,
            password_file: password_file.to_owned(),
            attempts: tokio::sync::Mutex::new(()),
            changes: tokio::sync::Mutex::new(()),
            confirmed: std::sync::Mutex::new(Vec::new()),
        })
    }

    /// With the secret key of the rabbit, which must exist.
    pub fn load(secret_key_file: &Path, password_file: &Path) -> Result<Auth> {
        let key = std::fs::read_to_string(secret_key_file)
            .with_context(|| format!("secret key {}", secret_key_file.display()))?;
        let key = key.trim();
        if key.is_empty() {
            bail!("secret key {}: empty", secret_key_file.display());
        }
        Auth::new(key.as_bytes(), password_file)
    }

    fn mac(&self, purpose: &str, data: &str) -> HmacSha256 {
        let mut mac = self.keyed.clone();
        mac.update(purpose.as_bytes());
        mac.update(b"\0");
        mac.update(data.as_bytes());
        mac
    }

    /// Signature of `data` for a `purpose` (one key, several uses).
    pub fn sign(&self, purpose: &str, data: &str) -> String {
        BASE64.encode(self.mac(purpose, data).finalize().into_bytes())
    }

    /// Constant-time check of a signature.
    pub fn verify(&self, purpose: &str, data: &str, signature: &str) -> bool {
        BASE64
            .decode(signature)
            .is_ok_and(|signature| self.mac(purpose, data).verify_slice(&signature).is_ok())
    }

    /// The password file, read once.
    pub fn password(&self) -> Password {
        match std::fs::read_to_string(&self.password_file) {
            Ok(hash) if hash.trim().is_empty() => Password::Open,
            Ok(hash) => Password::Set(hash.trim().to_owned()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Password::Open,
            Err(_) => Password::Unreadable,
        }
    }

    /// Whether the interface is open: no password file, or an empty one.
    pub fn is_open(&self) -> bool {
        self.password() == Password::Open
    }

    /// The password hash, if a password is set.
    pub fn password_hash(&self) -> Option<String> {
        match self.password() {
            Password::Set(hash) => Some(hash),
            Password::Open | Password::Unreadable => None,
        }
    }

    /// Ties the sessions to the password: changing it closes them. None:
    /// the file cannot be read, no session.
    fn password_tag(&self, password: &Password) -> Option<String> {
        let key = match password {
            Password::Open => "",
            Password::Set(hash) => hash,
            Password::Unreadable => return None,
        };
        Some(self.sign("password", key).chars().take(16).collect())
    }

    /// A new session issued at `now` (Unix time), and the value of its
    /// cookie.
    fn new_session_with(&self, password: &Password, now: i64) -> Result<(Session, String)> {
        let tag = self
            .password_tag(password)
            .context("password file unreadable")?;
        let mut nonce = [0u8; 16];
        getrandom::fill(&mut nonce).map_err(|error| anyhow::anyhow!("random: {error}"))?;
        let nonce = BASE64.encode(nonce);
        let payload = format!("{now}:{nonce}:{tag}");
        let cookie = format!("{payload}:{}", self.sign("session", &payload));
        Ok((Session { nonce }, cookie))
    }

    /// Value of the cookie of a new session, issued at `now` (Unix time).
    pub fn new_session(&self, now: i64) -> Result<String> {
        Ok(self.new_session_with(&self.password(), now)?.1)
    }

    /// The session of a request, if its cookie is valid at `now`.
    pub fn session(&self, headers: &HeaderMap, now: i64) -> Option<Session> {
        self.session_of(cookie(headers, SESSION_COOKIE)?, now, &self.password())
    }

    /// The session of a request (the password file read once): its own,
    /// if its cookie is valid at `now`; else, on the open interface, a new
    /// one with the value of its cookie, to set on the answer. None: a
    /// password is set and the request has no valid session.
    pub fn session_or_open(
        &self,
        headers: &HeaderMap,
        now: i64,
    ) -> Option<(Session, Option<String>)> {
        let password = self.password();
        if let Some(session) = cookie(headers, SESSION_COOKIE)
            .and_then(|cookie| self.session_of(cookie, now, &password))
        {
            return Some((session, None));
        }
        if password != Password::Open {
            return None;
        }
        let (session, cookie) = self.new_session_with(&password, now).ok()?;
        Some((session, Some(cookie)))
    }

    /// The session of a cookie value, if valid at `now`.
    fn session_of(&self, cookie: &str, now: i64, password: &Password) -> Option<Session> {
        let (payload, signature) = cookie.rsplit_once(':')?;
        if !self.verify("session", payload, signature) {
            return None;
        }
        let mut fields = payload.split(':');
        let issued: i64 = fields.next()?.parse().ok()?;
        let nonce = fields.next()?;
        let tag = fields.next()?;
        let age = now.checked_sub(issued)?;
        let lifetime = i64::try_from(SESSION_LIFETIME.as_secs()).ok()?;
        // A little tolerance for a clock set back.
        if !(-60..lifetime).contains(&age) {
            return None;
        }
        (Some(tag.to_owned()) == self.password_tag(password)).then(|| Session {
            nonce: nonce.to_owned(),
        })
    }

    pub fn csrf_token(&self, session: &Session) -> String {
        self.sign("csrf", &session.nonce)
    }

    pub fn csrf_valid(&self, session: &Session, token: &str) -> bool {
        self.verify("csrf", &session.nonce, token)
    }

    /// Whether `session` gave the password again less than
    /// CONFIRMATION_WINDOW ago (the expired ones are forgotten).
    pub fn recently_confirmed(&self, session: &Session) -> bool {
        // Open: there is no password to give again.
        if self.is_open() {
            return true;
        }
        let Ok(mut confirmed) = self.confirmed.lock() else {
            return false;
        };
        confirmed.retain(|(_, at)| at.elapsed() < CONFIRMATION_WINDOW);
        confirmed.iter().any(|(nonce, _)| *nonce == session.nonce)
    }

    /// An action that gives rights, for `session`: allowed if the session
    /// gave the password again recently, or if `password` is the password
    /// (checked as at the login, a wrong one delayed); then the window of
    /// the session opens.
    pub async fn confirm(&self, session: &Session, password: Option<&str>) -> bool {
        if self.recently_confirmed(session) {
            return true;
        }
        let Some(password) = password.filter(|password| !password.is_empty()) else {
            return false;
        };
        if password.chars().count() > MAXIMUM_PASSWORD_CHARS
            || !self.check_password(password.to_owned()).await
        {
            return false;
        }
        if let Ok(mut confirmed) = self.confirmed.lock() {
            confirmed.retain(|(nonce, _)| *nonce != session.nonce);
            confirmed.push((session.nonce.clone(), std::time::Instant::now()));
        }
        true
    }

    /// Is this the password? A wrong one holds the next attempts a while.
    /// Open (no password): any answer goes.
    pub async fn check_password(&self, password: String) -> bool {
        let _attempt = self.attempts.lock().await;
        let hash = match self.password() {
            Password::Open => return true,
            Password::Set(hash) => hash,
            Password::Unreadable => return false,
        };
        let valid = tokio::task::spawn_blocking(move || {
            Argon2::default()
                .verify_password(password.as_bytes(), hash.as_str())
                .is_ok()
        })
        .await
        .unwrap_or(false);
        if !valid {
            tokio::time::sleep(FAILED_LOGIN_DELAY).await;
        }
        valid
    }
}

/// Value of a cookie of the request.
fn cookie<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers
        .get_all(COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find_map(|(key, value)| (key == name).then_some(value))
}

/// `Set-Cookie` of a session: `SameSite=Strict`, no JavaScript access. Not
/// `Secure`: the rabbit is reached in HTTP on the local network.
pub fn session_cookie(value: &str) -> String {
    format!(
        "{SESSION_COOKIE}={value}; Path=/; Max-Age={}; HttpOnly; SameSite=Strict",
        SESSION_LIFETIME.as_secs()
    )
}

pub fn expired_session_cookie() -> String {
    format!("{SESSION_COOKIE}=; Path=/; Max-Age=0; HttpOnly; SameSite=Strict")
}

/// Argon2id hash (PHC string) of a password.
pub fn hash_password(password: &str) -> Result<String> {
    let count = password.chars().count();
    if count < MINIMUM_PASSWORD_CHARS {
        bail!("the password needs {MINIMUM_PASSWORD_CHARS} characters at least");
    }
    if count > MAXIMUM_PASSWORD_CHARS {
        bail!("the password may have {MAXIMUM_PASSWORD_CHARS} characters at most");
    }
    let hash = Argon2::default()
        .hash_password(password.as_bytes())
        .map_err(|error| anyhow::anyhow!("hashing the password: {error}"))?;
    Ok(hash.to_string())
}

/// `nabweb-rs password`: reads a new password (twice, without echo, on a
/// terminal; one line otherwise) and writes its hash in `file`, mode 0640,
/// group nabweb when it exists (run as root on the rabbit).
pub fn set_password(file: &Path) -> Result<()> {
    let stdin = std::io::stdin();
    let password = if stdin.is_terminal() {
        let first = read_hidden("New password: ")?;
        let second = read_hidden("Again: ")?;
        if first != second {
            bail!("the two passwords differ");
        }
        first
    } else {
        let mut line = String::new();
        stdin.lock().read_line(&mut line)?;
        line.trim_end_matches(['\r', '\n']).to_owned()
    };
    let hash = hash_password(&password)?;
    write_password_file(file, &hash)?;
    println!("Password saved in {}.", file.display());
    Ok(())
}

fn read_hidden(prompt: &str) -> Result<String> {
    use rustix::termios::{LocalModes, OptionalActions, tcgetattr, tcsetattr};
    let stdin = std::io::stdin();
    let mut stderr = std::io::stderr();
    write!(stderr, "{prompt}")?;
    stderr.flush()?;
    let saved = tcgetattr(&stdin)?;
    let mut hidden = saved.clone();
    hidden.local_modes.remove(LocalModes::ECHO);
    tcsetattr(&stdin, OptionalActions::Now, &hidden)?;
    let mut line = String::new();
    let read = stdin.lock().read_line(&mut line);
    tcsetattr(&stdin, OptionalActions::Now, &saved)?;
    writeln!(stderr)?;
    read?;
    Ok(line.trim_end_matches(['\r', '\n']).to_owned())
}

fn write_password_file(file: &Path, hash: &str) -> Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    let directory = file.parent().unwrap_or(Path::new("."));
    let temporary = directory.join(".nabweb-password.new");
    let _ = std::fs::remove_file(&temporary);
    let mut output = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o640)
        .open(&temporary)
        .with_context(|| format!("{}", temporary.display()))?;
    writeln!(output, "{hash}")?;
    output.sync_all()?;
    if let Some(gid) = group_id("nabweb") {
        if let Err(error) = std::os::unix::fs::chown(&temporary, None, Some(gid)) {
            eprintln!("warning: group nabweb not set ({error}): nabweb-rs may not read the file");
        }
    } else {
        eprintln!("warning: no group nabweb on this system");
    }
    std::fs::rename(&temporary, file).with_context(|| format!("{}", file.display()))?;
    Ok(())
}

/// Id of a group, from /etc/group.
fn group_id(name: &str) -> Option<u32> {
    let groups = std::fs::read_to_string("/etc/group").ok()?;
    groups.lines().find_map(|line| {
        let mut fields = line.split(':');
        (fields.next()? == name)
            .then(|| fields.nth(1)?.parse().ok())
            .flatten()
    })
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use axum::http::HeaderValue;

    pub const PASSWORD: &str = "carottes-123";

    /// A hash quick to check in debug builds (the parameters are in it).
    fn quick_hash(password: &str) -> Result<String> {
        let params =
            argon2::Params::new(1024, 1, 1, None).map_err(|error| anyhow::anyhow!("{error}"))?;
        let argon2 = Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params);
        let hash = argon2
            .hash_password(password.as_bytes())
            .map_err(|error| anyhow::anyhow!("{error}"))?;
        Ok(hash.to_string())
    }

    /// Auth with a password set, in a temporary directory.
    pub fn auth_with_password(directory: &Path) -> Result<Auth> {
        let file = directory.join("password");
        std::fs::write(&file, quick_hash(PASSWORD)?)?;
        Auth::new(b"test key, never the one of a rabbit", &file)
    }

    pub fn with_cookie(value: &str) -> Result<HeaderMap> {
        let mut headers = HeaderMap::new();
        let cookie = format!("csrftoken=x; {SESSION_COOKIE}={value}");
        headers.insert(COOKIE, HeaderValue::from_str(&cookie)?);
        Ok(headers)
    }

    #[test]
    fn sessions() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let auth = auth_with_password(directory.path())?;
        let now = 1_800_000_000;
        let cookie = auth.new_session(now)?;
        let session = auth.session(&with_cookie(&cookie)?, now + 3600);
        assert!(session.is_some());
        // Expired, or from the future.
        let lifetime = i64::try_from(SESSION_LIFETIME.as_secs())?;
        assert!(
            auth.session(&with_cookie(&cookie)?, now + lifetime)
                .is_none()
        );
        assert!(auth.session(&with_cookie(&cookie)?, now - 3600).is_none());
        // Tampered with.
        let forged = cookie.replacen("18", "19", 1);
        assert!(auth.session(&with_cookie(&forged)?, now).is_none());
        // Another key.
        let other = Auth::new(b"another key", &directory.path().join("password"))?;
        assert!(other.session(&with_cookie(&cookie)?, now).is_none());
        // New password: the sessions end.
        std::fs::write(directory.path().join("password"), quick_hash("navets-456")?)?;
        assert!(auth.session(&with_cookie(&cookie)?, now).is_none());
        // No cookie, garbage.
        assert!(auth.session(&HeaderMap::new(), now).is_none());
        assert!(auth.session(&with_cookie("a:b:c:d")?, now).is_none());
        Ok(())
    }

    /// The password given again opens the actions that give rights for
    /// this session only.
    #[tokio::test]
    async fn confirmation_by_password() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let auth = auth_with_password(directory.path())?;
        let now = jiff::Timestamp::now().as_second();
        let first = auth
            .session(&with_cookie(&auth.new_session(now)?)?, now)
            .context("session")?;
        let second = auth
            .session(&with_cookie(&auth.new_session(now)?)?, now)
            .context("session")?;
        assert!(!auth.recently_confirmed(&first));
        assert!(!auth.confirm(&first, None).await);
        assert!(!auth.confirm(&first, Some("")).await);
        assert!(!auth.confirm(&first, Some("wrong password")).await);
        assert!(!auth.recently_confirmed(&first));
        assert!(auth.confirm(&first, Some(PASSWORD)).await);
        assert!(auth.recently_confirmed(&first));
        // Then without the password, for this session only.
        assert!(auth.confirm(&first, None).await);
        assert!(!auth.recently_confirmed(&second));
        assert!(!auth.confirm(&second, None).await);
        Ok(())
    }

    #[test]
    fn csrf_tokens() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let auth = auth_with_password(directory.path())?;
        let first = Session {
            nonce: "one".into(),
        };
        let second = Session {
            nonce: "two".into(),
        };
        let token = auth.csrf_token(&first);
        assert!(auth.csrf_valid(&first, &token));
        assert!(!auth.csrf_valid(&second, &token));
        assert!(!auth.csrf_valid(&first, ""));
        assert!(!auth.csrf_valid(&first, "not base64!"));
        Ok(())
    }

    #[tokio::test]
    async fn passwords() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let auth = auth_with_password(directory.path())?;
        assert!(auth.check_password(PASSWORD.into()).await);
        assert!(!auth.check_password("navets".into()).await);
        assert!(hash_password("court").is_err());
        // The real parameters: Argon2id, 19 MiB, 2 passes.
        let real = hash_password(PASSWORD)?;
        assert!(
            real.starts_with("$argon2id$v=19$m=19456,t=2,p=1$"),
            "{real}"
        );
        std::fs::write(directory.path().join("password"), &real)?;
        assert!(auth.check_password(PASSWORD.into()).await);
        Ok(())
    }

    /// Without a password the interface is open: a session for everyone,
    /// any password checks; setting one ends those sessions, removing it
    /// (empty file) opens again. An unreadable file keeps it closed.
    #[tokio::test]
    async fn open_interface() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let file = directory.path().join("none");
        let open = Auth::new(b"key", &file)?;
        let now = 1_800_000_000;
        assert!(open.is_open());
        assert!(open.check_password(String::new()).await);
        let none = HeaderMap::new();
        let (session, cookie) = open.session_or_open(&none, now).context("open session")?;
        let cookie = cookie.context("no cookie for the new session")?;
        assert!(open.recently_confirmed(&session));
        assert!(open.session(&with_cookie(&cookie)?, now).is_some());
        // With its cookie: the same session, no new cookie.
        let (again, new_cookie) = open
            .session_or_open(&with_cookie(&cookie)?, now)
            .context("session lost")?;
        assert_eq!(again.nonce, session.nonce);
        assert!(new_cookie.is_none());
        std::fs::write(&file, quick_hash(PASSWORD)?)?;
        assert!(!open.is_open());
        let hash = std::fs::read_to_string(&file)?;
        assert_eq!(open.password(), Password::Set(hash.trim().to_owned()));
        assert!(open.session_or_open(&none, now).is_none());
        assert!(open.session(&with_cookie(&cookie)?, now).is_none());
        assert!(!open.check_password(String::new()).await);
        std::fs::write(&file, "\n")?;
        assert!(open.is_open());
        assert!(open.session(&with_cookie(&cookie)?, now).is_some());
        // A directory in place of the file: unreadable, closed.
        std::fs::remove_file(&file)?;
        std::fs::create_dir(&file)?;
        assert_eq!(open.password(), Password::Unreadable);
        assert!(open.session_or_open(&none, now).is_none());
        assert!(open.session(&with_cookie(&cookie)?, now).is_none());
        assert!(!open.check_password(String::new()).await);
        Ok(())
    }

    #[test]
    fn password_file() -> Result<()> {
        use std::os::unix::fs::PermissionsExt;
        let directory = tempfile::tempdir()?;
        let file = directory.path().join("nabweb-password");
        write_password_file(&file, "$argon2id$hash")?;
        assert_eq!(std::fs::read_to_string(&file)?, "$argon2id$hash\n");
        let mode = std::fs::metadata(&file)?.permissions().mode();
        assert_eq!(mode & 0o777, 0o640);
        Ok(())
    }
}
