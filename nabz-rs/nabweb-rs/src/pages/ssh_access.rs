//! The section « Advanced access (SSH) » of the System page, folded by
//! default: the password of root and dietpi (or pi, under Raspbian 11), and
//! the public keys allowed to log in as them, through the tool `nabweb-ssh` (sudo, `SSH_TOOL`), which
//! reads what the page sends on its standard input and checks it again.
//! Nothing of it is logged. Like enabling SSH, these actions give rights on
//! the rabbit: with a password on the interface, it is asked again
//! (`Auth::confirm`).

use std::sync::Arc;

use axum::Extension;
use axum::extract::{Form, State};
use axum::http::StatusCode;
use axum::http::header::LOCATION;
use axum::response::{IntoResponse, Response};
use base64::Engine;
use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD};
use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::app::App;
use crate::auth::Session;
use crate::commands::SSH_TOOL;
use crate::pages::system::{Refusal, refused};

/// The `id` of the section.
pub const SECTION: &str = "ssh-access";
/// The key types accepted (those of Dropbear and OpenSSH today).
const KEY_TYPES: [&str; 7] = [
    "ssh-ed25519",
    "ssh-rsa",
    "ecdsa-sha2-nistp256",
    "ecdsa-sha2-nistp384",
    "ecdsa-sha2-nistp521",
    "sk-ssh-ed25519@openssh.com",
    "sk-ecdsa-sha2-nistp256@openssh.com",
];
/// Longest key line accepted (an RSA key of 16384 bits fits).
const KEY_MAX: usize = 8192;
const COMMENT_MAX: usize = 100;
const PASSWORD_MIN: usize = 8;
const PASSWORD_MAX: usize = 128;

const fn refusal(code: &'static str, msgid: &'static str) -> Refusal {
    Refusal {
        code,
        section: SECTION,
        msgid,
        count: None,
    }
}
const WRONG_INTERFACE_PASSWORD: Refusal =
    refusal("ssh-interface-password", "The interface password is wrong.");
const PASSWORD_INVALID: Refusal = refusal(
    "ssh-password-invalid",
    "The password needs 8 to 128 characters, without a colon (:) or accents.",
);
const PASSWORD_MISMATCH: Refusal = refusal(
    "ssh-password-mismatch",
    "The password and its confirmation differ.",
);
const KEY_INVALID: Refusal = refusal(
    "ssh-key-invalid",
    "This is not a public SSH key (one line: type, key, comment; nothing before the type).",
);
const NOT_DONE: Refusal = refusal(
    "ssh-not-done",
    "The change could not be made. Try again in a moment; if it happens again, restart the rabbit (below).",
);
pub const REFUSALS: [Refusal; 5] = [
    WRONG_INTERFACE_PASSWORD,
    PASSWORD_INVALID,
    PASSWORD_MISMATCH,
    KEY_INVALID,
    NOT_DONE,
];

/// A public key of the accounts, as shown on the page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicKey {
    pub kind: String,
    /// The key itself, in base64 (what « Remove » sends).
    pub blob: String,
    pub comment: String,
    /// `SHA256:…`, as `ssh-keygen -l` shows it.
    pub fingerprint: String,
}

/// A public key line, `TYPE BASE64 [COMMENT]`, checked: a known type,
/// base64 that holds that same type, a comment of plain characters, nothing
/// before the type (no options, no command).
pub fn parse_key(line: &str) -> Option<PublicKey> {
    let line = line.trim();
    if line.is_empty() || line.len() > KEY_MAX || line.contains(['\n', '\r']) {
        return None;
    }
    let mut words = line.split_whitespace();
    let kind = words.next()?;
    let blob = words.next()?;
    let comment = words.collect::<Vec<_>>().join(" ");
    if !KEY_TYPES.contains(&kind) {
        return None;
    }
    let decoded = STANDARD.decode(blob).ok()?;
    let length = usize::try_from(u32::from_be_bytes(decoded.get(..4)?.try_into().ok()?)).ok()?;
    // get(4..)?.get(..length): no addition that could overflow (32 bits).
    if decoded.get(4..)?.get(..length)? != kind.as_bytes() {
        return None;
    }
    let plain = |c: char| c.is_ascii_alphanumeric() || "@._+:- ".contains(c);
    if comment.len() > COMMENT_MAX || !comment.chars().all(plain) {
        return None;
    }
    Some(PublicKey {
        kind: kind.to_owned(),
        blob: blob.to_owned(),
        comment,
        fingerprint: format!(
            "SHA256:{}",
            STANDARD_NO_PAD.encode(Sha256::digest(&decoded))
        ),
    })
}

impl PublicKey {
    /// The line written in authorized_keys.
    fn line(&self) -> String {
        if self.comment.is_empty() {
            format!("{} {}", self.kind, self.blob)
        } else {
            format!("{} {} {}", self.kind, self.blob, self.comment)
        }
    }
}

/// The lines of authorized_keys, as the page shows them: the keys it
/// manages, and how many other lines (options written by hand…) are kept
/// in the files without being shown.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Keys {
    pub keys: Vec<PublicKey>,
    pub others: usize,
}

impl Keys {
    /// From the lines of the tool's `cles` (all accounts, no comment, no
    /// duplicate).
    fn of_lines(lines: &str) -> Keys {
        let mut keys = Keys::default();
        for line in lines.lines().filter(|line| !line.trim().is_empty()) {
            match parse_key(line) {
                Some(key) => keys.keys.push(key),
                None => keys.others += 1,
            }
        }
        keys
    }
}

/// The keys of the accounts (the tool's `cles`).
pub async fn keys(app: &App) -> Keys {
    match app.privileged.run(&[SSH_TOOL, "cles"], None).await {
        Ok(lines) => Keys::of_lines(&lines),
        Err(error) => {
            tracing::warn!("SSH keys not read: {error:#}");
            Keys::default()
        }
    }
}

/// Whether the password is one the tool takes (chpasswd: no colon, no
/// line break; printable ASCII).
pub fn password_valid(password: &str) -> bool {
    (PASSWORD_MIN..=PASSWORD_MAX).contains(&password.chars().count())
        && password
            .chars()
            .all(|c| c.is_ascii() && !c.is_ascii_control() && c != ':')
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct PasswordForm {
    password: String,
    confirm: String,
    /// The password of the interface, when there is one.
    interface_password: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct KeyForm {
    key: String,
    interface_password: Option<String>,
}

/// Back to the section, after a change made.
fn done() -> Response {
    let location = format!("/system-info/?ssh=ok#{SECTION}");
    (StatusCode::SEE_OTHER, [(LOCATION, location)]).into_response()
}

/// POST `/system-info/ssh-password`: the password of root and dietpi.
pub async fn set_password(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
    Form(form): Form<PasswordForm>,
) -> Response {
    if !app
        .auth
        .confirm(&session, form.interface_password.as_deref())
        .await
    {
        return refused(WRONG_INTERFACE_PASSWORD);
    }
    if !password_valid(&form.password) {
        return refused(PASSWORD_INVALID);
    }
    if form.password != form.confirm {
        return refused(PASSWORD_MISMATCH);
    }
    let input = format!("{}\n", form.password);
    match app
        .privileged
        .run(&[SSH_TOOL, "mot-de-passe"], Some(&input))
        .await
    {
        Ok(_) => {
            tracing::info!("password of root and dietpi changed");
            done()
        }
        Err(error) => {
            tracing::error!("password of root and dietpi not changed: {error:#}");
            refused(NOT_DONE)
        }
    }
}

/// POST `/system-info/ssh-key`: a public key added (root and dietpi).
pub async fn add_key(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
    Form(form): Form<KeyForm>,
) -> Response {
    if !app
        .auth
        .confirm(&session, form.interface_password.as_deref())
        .await
    {
        return refused(WRONG_INTERFACE_PASSWORD);
    }
    let Some(key) = parse_key(&form.key) else {
        return refused(KEY_INVALID);
    };
    let input = format!("{}\n", key.line());
    match app
        .privileged
        .run(&[SSH_TOOL, "ajouter-cle"], Some(&input))
        .await
    {
        Ok(_) => {
            tracing::info!(fingerprint = %key.fingerprint, "SSH key added");
            done()
        }
        Err(error) => {
            tracing::error!("SSH key not added: {error:#}");
            refused(NOT_DONE)
        }
    }
}

/// POST `/system-info/ssh-key/remove`: a key removed, given by its base64.
pub async fn remove_key(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
    Form(form): Form<KeyForm>,
) -> Response {
    if !app
        .auth
        .confirm(&session, form.interface_password.as_deref())
        .await
    {
        return refused(WRONG_INTERFACE_PASSWORD);
    }
    let blob = form.key.trim();
    if blob.is_empty() || STANDARD.decode(blob).is_err() {
        return refused(KEY_INVALID);
    }
    match app
        .privileged
        .run(&[SSH_TOOL, "retirer-cle"], Some(&format!("{blob}\n")))
        .await
    {
        Ok(_) => {
            tracing::info!("SSH key removed");
            done()
        }
        Err(error) => {
            tracing::error!("SSH key not removed: {error:#}");
            refused(NOT_DONE)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A real ed25519 key blob: its type, then 32 bytes.
    fn blob() -> String {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&11u32.to_be_bytes());
        bytes.extend_from_slice(b"ssh-ed25519");
        bytes.extend_from_slice(&32u32.to_be_bytes());
        bytes.extend_from_slice(&[7u8; 32]);
        STANDARD.encode(bytes)
    }

    #[test]
    fn keys_are_checked() -> anyhow::Result<()> {
        let blob = blob();
        let key = parse_key(&format!("ssh-ed25519 {blob} camille@portable"));
        let key = key.ok_or_else(|| anyhow::anyhow!("valid key refused"))?;
        assert_eq!(key.comment, "camille@portable");
        assert!(key.fingerprint.starts_with("SHA256:"));
        assert!(!key.fingerprint.ends_with('='));
        assert_eq!(key.line(), format!("ssh-ed25519 {blob} camille@portable"));
        assert!(parse_key(&format!("  ssh-ed25519 {blob}  ")).is_some());
        // Options or a command first, another type inside, garbage.
        assert!(parse_key(&format!("command=\"x\" ssh-ed25519 {blob}")).is_none());
        assert!(parse_key(&format!("ssh-rsa {blob}")).is_none());
        assert!(parse_key("ssh-ed25519 pas-du-base64!").is_none());
        assert!(parse_key("ssh-ed25519").is_none());
        assert!(parse_key(&format!("ssh-ed25519 {blob} a\"b")).is_none());
        assert!(parse_key(&format!("ssh-ed25519 {blob} {}", "x".repeat(101))).is_none());
        assert!(parse_key(&format!("ssh-ed25519 {blob}\nssh-ed25519 {blob}")).is_none());
        assert!(parse_key("").is_none());
        // A length prefix of u32::MAX: refused, without overflowing.
        let mut huge = u32::MAX.to_be_bytes().to_vec();
        huge.extend_from_slice(b"ssh-ed25519");
        assert!(parse_key(&format!("ssh-ed25519 {}", STANDARD.encode(huge))).is_none());
        Ok(())
    }

    #[test]
    fn other_lines_are_counted() {
        let blob = blob();
        let keys = Keys::of_lines(&format!(
            "ssh-ed25519 {blob} camille@portable\ncommand=\"x\" ssh-ed25519 {blob}\n\nfrom=\"*\" ssh-rsa AAAA\n"
        ));
        assert_eq!(keys.keys.len(), 1);
        assert_eq!(keys.others, 2);
        assert_eq!(Keys::of_lines(""), Keys::default());
    }

    #[test]
    fn passwords_for_chpasswd() {
        assert!(password_valid("Carottes du jardin 42"));
        assert!(!password_valid("court"));
        assert!(!password_valid("avec:deux-points"));
        assert!(!password_valid("carottes\nroot:x"));
        assert!(!password_valid("accentué-123"));
        assert!(!password_valid(&"x".repeat(129)));
    }
}
