//! The code of a marriage: four words (`carotte-lune-violon-tambour`) that
//! two rabbits share for ten minutes, once, only to exchange their public
//! keys. The words are drawn and checked by the row (nabweb-rs, French
//! BIP-39 list without accents: 44 bits); here, the code becomes the key
//! of the rendezvous through Argon2id, slow on purpose: from the public key
//! seen on the relays, finding the code takes far longer than its ten
//! minutes. Both rabbits sign and encrypt their pairing messages with that
//! key; its public key is the label they meet by.

use anyhow::{Result, anyhow, ensure};
use nostr::prelude::*;
use zeroize::Zeroizing;

/// Salt of the derivation: fixed, the code is single-use and short-lived.
const SALT: &[u8] = b"nabz-garenne-v1";
/// Argon2id: 8 MiB, 3 passes, 1 lane (a few seconds on a Pi Zero W, well
/// under the memory of nabz).
const MEMORY_KIB: u32 = 8 * 1024;
const PASSES: u32 = 3;
/// The words of a code.
pub const WORDS: usize = 4;
/// The longest word of the list.
const MAX_WORD: usize = 8;

/// Is `code` written as the row writes it: four words of lower case
/// letters joined by `-`?
pub fn well_formed(code: &str) -> bool {
    let words: Vec<&str> = code.split('-').collect();
    words.len() == WORDS
        && words.iter().all(|word| {
            (1..=MAX_WORD).contains(&word.len()) && word.bytes().all(|b| b.is_ascii_lowercase())
        })
}

/// The key of the rendezvous of `code` (slow: run it away from the loop).
pub fn rendezvous(code: &str) -> Result<Keys> {
    ensure!(well_formed(code), "malformed code");
    let params =
        argon2::Params::new(MEMORY_KIB, PASSES, 1, Some(32)).map_err(|e| anyhow!("{e}"))?;
    let argon = argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params);
    let mut secret = Zeroizing::new([0u8; 32]);
    argon
        .hash_password_into(code.as_bytes(), SALT, secret.as_mut())
        .map_err(|e| anyhow!("{e}"))?;
    // Out of the curve's range (about 2^-128): the code cannot be used.
    let secret = SecretKey::from_slice(secret.as_ref()).map_err(|_| anyhow!("unusable code"))?;
    Ok(Keys::new(secret))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes() {
        assert!(well_formed("carotte-lune-violon-tambour"));
        for refused in [
            "",
            "carotte-lune-violon",
            "carotte-lune-violon-tambour-x",
            "Carotte-lune-violon-tambour",
            "carotte lune violon tambour",
            "carotte--violon-tambour",
            "carottes1-lune-violon-tambour",
            "élève-lune-violon-tambour",
            "abcdefghi-lune-violon-tambour",
        ] {
            assert!(!well_formed(refused), "{refused}");
        }
    }

    #[test]
    fn same_code_same_rendezvous() -> Result<()> {
        let one = rendezvous("carotte-lune-violon-tambour")?;
        let again = rendezvous("carotte-lune-violon-tambour")?;
        let other = rendezvous("carotte-lune-violon-tamis")?;
        assert_eq!(one.public_key(), again.public_key());
        assert_ne!(one.public_key(), other.public_key());
        assert!(rendezvous("pas un code").is_err());
        Ok(())
    }
}
