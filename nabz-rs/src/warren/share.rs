//! Sharing with the family (1.16): a radio, a podcast, an audio book or a
//! choreography of this rabbit, offered to a member to put on one of its
//! tags. A person asks by the command `/partager` (`crate::commands`) or by
//! the button « Partager avec la famille » of the NFC tags page (the row
//! writes `nabwarrend_config.share_request`, then SIGUSR1: `mod.rs`); both
//! name an item of this rabbit's own lists ([`Shared`]), never its content:
//! [`offer`] reads it here, and makes the [`Offer`] that travels.

use anyhow::Result;
use nabpresence::warren::{MAX_BOOK_TITLE, has_credentials};
use tokio_postgres::Client;

use super::family::reaches_home;
use super::protocol::{Offer, Signal};
use crate::choreographies::Library;

/// What a person shares: an item of the lists of this rabbit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Shared {
    /// A radio of the list (its id in nabradio_station).
    Radio(i32),
    /// A podcast (its id in nabpodcastd_feed).
    Podcast(i32),
    /// An audio book of the library (its number at LibriVox).
    Book(i32),
    /// A saved choreography (the name of its file).
    Choreography(String),
}

/// The kinds of what may be shared, in the order the command offers them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Radio,
    Podcast,
    Book,
    Choreography,
}

impl Kind {
    pub const ALL: [Kind; 4] = [Kind::Radio, Kind::Podcast, Kind::Book, Kind::Choreography];

    /// As the `type` of the wire and of the request of the NFC tags page.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Radio => "radio",
            Kind::Podcast => "podcast",
            Kind::Book => "book",
            Kind::Choreography => "choreography",
        }
    }
}

impl Shared {
    pub fn kind(&self) -> Kind {
        match self {
            Shared::Radio(_) => Kind::Radio,
            Shared::Podcast(_) => Kind::Podcast,
            Shared::Book(_) => Kind::Book,
            Shared::Choreography(_) => Kind::Choreography,
        }
    }

    /// The item of a request of the NFC tags page: its kind and its
    /// reference (a number, or the name of a choreography).
    pub fn parse(kind: &str, reference: &str) -> Option<Shared> {
        let number = || reference.parse::<i32>().ok().filter(|id| *id > 0);
        match kind {
            "radio" => number().map(Shared::Radio),
            "podcast" => number().map(Shared::Podcast),
            "book" => number().map(Shared::Book),
            "choreography" if nabchor::valid_name(reference) => {
                Some(Shared::Choreography(reference.to_owned()))
            }
            _ => None,
        }
    }
}

/// Why an item is not shared.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotShared {
    /// No longer in the list.
    Missing,
    /// It leads to the local network (written as such): another rabbit
    /// could not reach it, and must not.
    Local,
    /// The address of a podcast holds a user or a password.
    Secret,
    /// A choreography too long to travel (`protocol::MAX_SIGNAL`).
    TooLong,
    /// Its name or its address is refused by the other rabbits
    /// (`Offer::valid`: a name of an older rule).
    Invalid,
}

impl NotShared {
    /// As the row reads it (`nabwarrend_config.share_state`).
    pub fn state(self) -> &'static str {
        match self {
            NotShared::Missing => "missing",
            NotShared::Local => "local",
            NotShared::Secret => "secret",
            NotShared::TooLong => "too_long",
            NotShared::Invalid => "invalid",
        }
    }

    /// The answer of the commands (French, as all of them).
    pub fn text(self) -> &'static str {
        match self {
            NotShared::Missing => "Ce n'est plus dans les listes du lapin.",
            NotShared::Local => {
                "C'est sur le réseau de ta maison : un autre lapin ne pourrait pas l'écouter."
            }
            NotShared::Secret => {
                "Ce podcast a un mot de passe dans son adresse : il n'est pas partagé."
            }
            NotShared::TooLong => {
                "Cette chorégraphie est trop longue pour être partagée : quelques dizaines de pas \
                 au plus."
            }
            NotShared::Invalid => {
                "Son nom n'est pas accepté par les autres lapins : renomme-le d'abord."
            }
        }
    }
}

/// Two text columns of the row `id` of a statement, if it is there.
async fn texts(db: &Client, statement: &str, id: i32) -> Result<Option<(String, String)>> {
    Ok(match db.query_opt(statement, &[&id]).await? {
        Some(row) => Some((row.try_get(0)?, row.try_get(1)?)),
        None => None,
    })
}

/// The offer of `shared`, read from the lists of this rabbit, if it may
/// travel.
pub async fn offer(
    db: &Client,
    library: &Library,
    shared: &Shared,
) -> Result<Result<Offer, NotShared>> {
    let offer = match shared {
        Shared::Radio(id) => texts(
            db,
            "SELECT name, url FROM nabradio_station WHERE id = $1",
            *id,
        )
        .await?
        .map(|(name, url)| Offer::Radio { name, url }),
        Shared::Podcast(id) => texts(
            db,
            "SELECT name, url FROM nabpodcastd_feed WHERE id = $1",
            *id,
        )
        .await?
        .map(|(name, url)| Offer::Podcast { name, url }),
        // Its title as the catalogue of LibriVox gave it, made a label
        // (`nabtags::clean_label`: no control nor invisible character, cut):
        // a book is not renamed, and the other rabbit takes it from its own
        // catalogue.
        Shared::Book(id) => texts(
            db,
            "SELECT title, language FROM nablibrivox_library WHERE id = $1",
            *id,
        )
        .await?
        .map(|(title, language)| Offer::Book {
            id: *id,
            title: nabtags::clean_label(&title, MAX_BOOK_TITLE).unwrap_or_default(),
            language,
        }),
        Shared::Choreography(name) => library.model(name).await.map(|saved| Offer::Choreography {
            title: saved.title,
            choreography: saved.choreography,
        }),
    };
    let Some(offer) = offer else {
        return Ok(Err(NotShared::Missing));
    };
    Ok(refusal(&offer).map_or(Ok(offer), Err))
}

/// Why `offer` cannot travel, if it cannot.
pub fn refusal(offer: &Offer) -> Option<NotShared> {
    if offer.url().is_some_and(has_credentials) {
        Some(NotShared::Secret)
    } else if reaches_home(offer) {
        Some(NotShared::Local)
    } else if Signal::Offer(offer.clone()).clear().is_none() {
        Some(NotShared::TooLong)
    } else if !offer.valid() {
        Some(NotShared::Invalid)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_of_the_page() {
        assert_eq!(Shared::parse("radio", "12"), Some(Shared::Radio(12)));
        assert_eq!(Shared::parse("podcast", "3"), Some(Shared::Podcast(3)));
        assert_eq!(Shared::parse("book", "47"), Some(Shared::Book(47)));
        assert_eq!(
            Shared::parse("choreography", "fete-2"),
            Some(Shared::Choreography("fete-2".to_owned()))
        );
        for (kind, reference) in [
            ("radio", "0"),
            ("radio", "-1"),
            ("radio", "fip"),
            ("book", ""),
            ("choreography", "../fete"),
            ("choreography", "Fête"),
            ("webhook", "1"),
            ("shutdown", "reboot"),
        ] {
            assert_eq!(Shared::parse(kind, reference), None, "{kind} {reference}");
        }
        for kind in Kind::ALL {
            assert!(nabpresence::warren::Offer::KINDS.contains(&kind.name()));
        }
    }

    #[test]
    fn refusals_before_sending() {
        let radio = |url: &str| Offer::Radio {
            name: "Ma radio".to_owned(),
            url: url.to_owned(),
        };
        assert_eq!(refusal(&radio("https://radio.example.org/a.mp3")), None);
        assert_eq!(
            refusal(&radio("http://10.0.2.20:8000/maison.mp3")),
            Some(NotShared::Local)
        );
        assert_eq!(
            refusal(&Offer::Podcast {
                name: "Privé".to_owned(),
                url: "https://moi:secret@podcast.example.org/rss".to_owned(),
            }),
            Some(NotShared::Secret)
        );
        assert_eq!(
            refusal(&Offer::Radio {
                name: "F\u{202E}IP".to_owned(),
                url: "https://radio.example.org/a.mp3".to_owned(),
            }),
            Some(NotShared::Invalid)
        );
    }

    /// Each item of the lists becomes its offer; gone, it is said missing.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn offers_of_the_lists_postgres() -> anyhow::Result<()> {
        let db = crate::testdb::scratch_database("nabz_partage").await?;
        db.batch_execute(
            "INSERT INTO nabradio_station (id, name, url) VALUES \
               (1, 'FIP', 'https://radio.example.org/fip.mp3'), \
               (2, 'Maison', 'http://10.0.2.20:8000/maison.mp3'); \
             INSERT INTO nabpodcastd_feed (id, name, url) VALUES \
               (1, 'Pompon', 'https://podcast.example.org/rss'); \
             INSERT INTO nablibrivox_library (id, title, authors, language, seconds, url) VALUES \
               (47, 'Les Misérables', 'Victor Hugo', 'French', 3600, ''), \
               (48, E'Le \\u202EPetit\\nPrince', 'Antoine de Saint-Exupéry', 'French', 60, '')",
        )
        .await?;
        let folder = tempfile::tempdir()?;
        let library = Library::at(folder.path());
        assert_eq!(
            offer(&db, &library, &Shared::Radio(1)).await?,
            Ok(Offer::Radio {
                name: "FIP".to_owned(),
                url: "https://radio.example.org/fip.mp3".to_owned()
            })
        );
        assert_eq!(
            offer(&db, &library, &Shared::Radio(2)).await?,
            Err(NotShared::Local)
        );
        assert!(matches!(
            offer(&db, &library, &Shared::Podcast(1)).await?,
            Ok(Offer::Podcast { .. })
        ));
        assert_eq!(
            offer(&db, &library, &Shared::Book(47)).await?,
            Ok(Offer::Book {
                id: 47,
                title: "Les Misérables".to_owned(),
                language: "French".to_owned()
            })
        );
        // A title with a line break and an invisible character: cleaned,
        // never refused (a book is not renamed).
        assert_eq!(
            offer(&db, &library, &Shared::Book(48)).await?,
            Ok(Offer::Book {
                id: 48,
                title: "Le Petit Prince".to_owned(),
                language: "French".to_owned()
            })
        );
        for gone in [
            Shared::Radio(9),
            Shared::Podcast(9),
            Shared::Book(9),
            Shared::Choreography("absente".to_owned()),
        ] {
            assert_eq!(
                offer(&db, &library, &gone).await?,
                Err(NotShared::Missing),
                "{gone:?}"
            );
        }
        Ok(())
    }
}
