//! `nabweb-rs verify-signature KEY FILE SIGNATURE`: checks the Ed25519
//! signature of a release (`SHA256SUMS`) for `nabz-upgrade`. The OpenSSL of
//! the rabbit (1.1.1) cannot verify Ed25519 signatures from the command
//! line; nabweb-rs is installed on every rabbit.
//!
//! - KEY: an Ed25519 public key in PEM (SubjectPublicKeyInfo, as written by
//!   `openssl pkey -pubout`); any other type of key is refused.
//! - FILE: the signed file, as it is (1 MiB at most).
//! - SIGNATURE: the 64 raw bytes of a pure Ed25519 signature (not
//!   Ed25519ph), as written by `openssl pkeyutl -sign -rawin` (OpenSSL 3).
//!
//! Reads no settings and connects to nothing. The verification is ring's
//! (already in the binary through rustls): no new dependency.

use std::fmt;
use std::io::Read;
use std::path::Path;

use anyhow::{Context, Result};
use base64::Engine;

/// DER of an Ed25519 SubjectPublicKeyInfo before the 32 bytes of the key:
/// SEQUENCE (42), SEQUENCE (5) { OID 1.3.101.112 }, BIT STRING (33, no
/// unused bits).
const SPKI_PREFIX: [u8; 12] = [
    0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00,
];
const KEY_LENGTH: usize = 32;
const SIGNATURE_LENGTH: usize = 64;
/// Largest signed file (a SHA256SUMS is a few hundred bytes).
const MAX_FILE: u64 = 1 << 20;
/// Largest key or signature file read.
const MAX_SMALL_FILE: u64 = 4096;
const PEM_BEGIN: &str = "-----BEGIN PUBLIC KEY-----";
const PEM_END: &str = "-----END PUBLIC KEY-----";

/// Why a signature is refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SignatureError {
    /// The key file is not a PEM public key.
    Pem,
    /// A PEM public key, but not an Ed25519 one.
    NotEd25519,
    /// The signature does not have 64 bytes (its length).
    Length(usize),
    /// The signature does not match the file and the key.
    Invalid,
}

impl fmt::Display for SignatureError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SignatureError::Pem => write!(f, "the key is not a PEM public key"),
            SignatureError::NotEd25519 => write!(f, "the key is not an Ed25519 public key"),
            SignatureError::Length(length) => write!(
                f,
                "the signature has {length} bytes, not {SIGNATURE_LENGTH}"
            ),
            SignatureError::Invalid => write!(f, "invalid signature"),
        }
    }
}

impl std::error::Error for SignatureError {}

/// The 32 bytes of an Ed25519 public key in PEM.
pub fn public_key(pem: &str) -> Result<[u8; KEY_LENGTH], SignatureError> {
    let mut lines = pem.lines().map(str::trim).filter(|line| !line.is_empty());
    if lines.next() != Some(PEM_BEGIN) {
        return Err(SignatureError::Pem);
    }
    let mut body = String::new();
    loop {
        match lines.next() {
            Some(PEM_END) => break,
            Some(line) => body.push_str(line),
            None => return Err(SignatureError::Pem),
        }
    }
    if lines.next().is_some() {
        return Err(SignatureError::Pem);
    }
    let der = base64::engine::general_purpose::STANDARD
        .decode(body)
        .map_err(|_| SignatureError::Pem)?;
    der.strip_prefix(&SPKI_PREFIX)
        .and_then(|key| <[u8; KEY_LENGTH]>::try_from(key).ok())
        .ok_or(SignatureError::NotEd25519)
}

/// Checks `signature` (raw, 64 bytes) of `message` by `key`.
pub fn verify(
    key: &[u8; KEY_LENGTH],
    message: &[u8],
    signature: &[u8],
) -> Result<(), SignatureError> {
    if signature.len() != SIGNATURE_LENGTH {
        return Err(SignatureError::Length(signature.len()));
    }
    ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, key)
        .verify(message, signature)
        .map_err(|_| SignatureError::Invalid)
}

/// The content of a file of `limit` bytes at most.
fn read_bounded(path: &Path, limit: u64) -> Result<Vec<u8>> {
    let mut content = Vec::new();
    std::fs::File::open(path)
        .and_then(|file| file.take(limit + 1).read_to_end(&mut content))
        .with_context(|| format!("reading {}", path.display()))?;
    anyhow::ensure!(
        content.len() as u64 <= limit,
        "{}: more than {limit} bytes",
        path.display()
    );
    Ok(content)
}

/// `nabweb-rs verify-signature`: Ok if the signature is valid; the error
/// says why not (exit code 1).
pub fn run(key: &Path, file: &Path, signature: &Path) -> Result<()> {
    let pem = read_bounded(key, MAX_SMALL_FILE)?;
    let pem = String::from_utf8(pem).map_err(|_| SignatureError::Pem);
    let key_bytes = pem
        .and_then(|pem| public_key(&pem))
        .with_context(|| key.display().to_string())?;
    let message = read_bounded(file, MAX_FILE)?;
    let signature_bytes = read_bounded(signature, MAX_SMALL_FILE)?;
    verify(&key_bytes, &message, &signature_bytes).with_context(|| {
        format!(
            "{} (file {}, key {})",
            signature.display(),
            file.display(),
            key.display()
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(text: &str) -> Vec<u8> {
        (0..text.len())
            .step_by(2)
            .map(|index| u8::from_str_radix(&text[index..index + 2], 16).unwrap_or_default())
            .collect()
    }

    /// The PEM of a raw Ed25519 public key, as `openssl pkey -pubout`.
    fn pem_of(key: &[u8]) -> String {
        let der: Vec<u8> = SPKI_PREFIX.iter().chain(key).copied().collect();
        let body = base64::engine::general_purpose::STANDARD.encode(der);
        format!("{PEM_BEGIN}\n{body}\n{PEM_END}\n")
    }

    /// RFC 8032, 7.1, tests 1 and 2: (public key, message, signature).
    const RFC8032: [(&str, &str, &str); 2] = [
        (
            "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a",
            "",
            "e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e065224901555fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b",
        ),
        (
            "3d4017c3e843895a92b70aa74d1b7ebc9c982ccf2ec4968cc0cd55f12af4660c",
            "72",
            "92a009a9f0d4cab8720e820b5f642540a2b27b5416503f8fb3762223ebdb69da085ac1e43e15996e458f3613d0f11d8c387b2eaeb4302aeeb00d291612bb0c00",
        ),
    ];

    /// Made by OpenSSL 3.5 (`openssl genpkey -algorithm ed25519`, `openssl
    /// pkey -pubout`, `openssl pkeyutl -sign -rawin`); a throwaway key, its
    /// private half deleted.
    const OPENSSL_KEY: &str = "-----BEGIN PUBLIC KEY-----
MCowBQYDK2VwAyEAS7R05zDqzJ8VRebN5Z9Lo5RIsVAA4y8VmfylmYyAf4A=
-----END PUBLIC KEY-----
";
    const OPENSSL_FILE: &[u8] = b"abc  nabz-0.2.0.tar.gz\n";
    const OPENSSL_SIGNATURE: &str = "7925ef8d6345e02316d45c876b437f072942b7b36fa0e5a28bcfb57d1fd292c96cd1cb833a486cd9fc3e48a724013889ab64c6a5ba3c02b24894ed0228070208";

    #[test]
    fn vecteurs_de_la_rfc_8032() -> Result<(), SignatureError> {
        for (key, message, signature) in RFC8032 {
            let key = public_key(&pem_of(&hex(key)))?;
            verify(&key, &hex(message), &hex(signature))?;
            // Another message.
            assert_eq!(
                verify(&key, b"x", &hex(signature)),
                Err(SignatureError::Invalid)
            );
        }
        Ok(())
    }

    #[test]
    fn jeu_d_openssl_3() -> Result<(), SignatureError> {
        let key = public_key(OPENSSL_KEY)?;
        let signature = hex(OPENSSL_SIGNATURE);
        verify(&key, OPENSSL_FILE, &signature)?;
        // CRLF in the PEM is accepted.
        assert_eq!(public_key(&OPENSSL_KEY.replace('\n', "\r\n"))?, key);
        // The file modified.
        assert_eq!(
            verify(&key, b"abd  nabz-0.2.0.tar.gz\n", &signature),
            Err(SignatureError::Invalid)
        );
        // A signature by another key (RFC 8032, test 2).
        assert_eq!(
            verify(&key, &hex(RFC8032[1].1), &hex(RFC8032[1].2)),
            Err(SignatureError::Invalid)
        );
        // Truncated, or longer.
        assert_eq!(
            verify(&key, OPENSSL_FILE, &signature[..63]),
            Err(SignatureError::Length(63))
        );
        let mut longer = signature.clone();
        longer.push(b'\n');
        assert_eq!(
            verify(&key, OPENSSL_FILE, &longer),
            Err(SignatureError::Length(65))
        );
        Ok(())
    }

    #[test]
    fn cles_refusees() {
        // P-256 and RSA public keys made by OpenSSL.
        let ec = "-----BEGIN PUBLIC KEY-----
MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAE2d1bnU78Fp1WZS808ZELUnZsEOcp
E7pD6ckaRy5z/BP734Qf5MZSx8WL3BJU3aHyQJmW0ujFaiBFFVI7EOmk9A==
-----END PUBLIC KEY-----
";
        let rsa = "-----BEGIN PUBLIC KEY-----
MIGfMA0GCSqGSIb3DQEBAQUAA4GNADCBiQKBgQDcA9LKuiNXOBKms991qOx855H+
8n3wla3rLfPjhFrlXbcG28iMEGJWs42Y1m5hNeeTBWr3NasoQhA4x3H2baS/Azcc
+H6Wfs3ZoMJVv3GXf7+Zjq2MrYVxmGAsWhyFWoWreHp1WXtuCmSKT7lbAr4P28bQ
84lS4Y+DpBnCCKic/QIDAQAB
-----END PUBLIC KEY-----
";
        assert_eq!(public_key(ec), Err(SignatureError::NotEd25519));
        assert_eq!(public_key(rsa), Err(SignatureError::NotEd25519));
        // An Ed25519 key one byte short or long.
        let key = hex(RFC8032[0].0);
        assert_eq!(
            public_key(&pem_of(&key[..31])),
            Err(SignatureError::NotEd25519)
        );
        let longer: Vec<u8> = key.iter().copied().chain([0]).collect();
        assert_eq!(
            public_key(&pem_of(&longer)),
            Err(SignatureError::NotEd25519)
        );
        // Not PEM.
        for pem in [
            "",
            "MCowBQYDK2VwAyEAS7R05zDqzJ8VRebN5Z9Lo5RIsVAA4y8VmfylmYyAf4A=",
            "-----BEGIN PUBLIC KEY-----\nMCow\n",
            "-----BEGIN PUBLIC KEY-----\n!!!\n-----END PUBLIC KEY-----\n",
            "-----BEGIN PRIVATE KEY-----\nMCow\n-----END PRIVATE KEY-----\n",
        ] {
            assert_eq!(public_key(pem), Err(SignatureError::Pem), "{pem:?}");
        }
        // Two keys in one file.
        assert_eq!(
            public_key(&format!("{OPENSSL_KEY}{OPENSSL_KEY}")),
            Err(SignatureError::Pem)
        );
    }

    #[test]
    fn sous_commande() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let path = |name: &str| directory.path().join(name);
        std::fs::write(path("k.pub"), OPENSSL_KEY)?;
        std::fs::write(path("S"), OPENSSL_FILE)?;
        std::fs::write(path("S.sig"), hex(OPENSSL_SIGNATURE))?;
        run(&path("k.pub"), &path("S"), &path("S.sig"))?;
        std::fs::write(path("S"), b"autre")?;
        let error = run(&path("k.pub"), &path("S"), &path("S.sig"))
            .err()
            .map(|error| format!("{error:#}"))
            .unwrap_or_default();
        assert!(error.contains("invalid signature"), "{error}");
        // A file too large is not read whole.
        let large = vec![b'a'; usize::try_from(MAX_FILE)? + 1];
        std::fs::write(path("S"), large)?;
        assert!(run(&path("k.pub"), &path("S"), &path("S.sig")).is_err());
        assert!(run(&path("absent"), &path("S"), &path("S.sig")).is_err());
        Ok(())
    }
}
