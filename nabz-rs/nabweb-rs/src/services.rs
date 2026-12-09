//! The services of the rabbit and where their cards are. Born from the
//! applications of pynab, with their name in the NFC tags page (pynab:
//! nab*/__init__.py); the pages are nabz's own since Django is gone:
//!
//! - Rabbit (`/`): the clock, with the state of the rabbit and its voice;
//! - Services (`/services/`): what the rabbit does by itself, by family;
//! - Connections (`/connections/`): its links with other systems (MQTT and
//!   Home Assistant, IFTTT, nabblockly, the applications installed from an
//!   address);
//! - no row: the radio and the webhook, set tag by tag in the NFC tags page.

/// Family of the Services page, in the order of the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Family {
    /// The people of the house: the welcome by phone, the birthdays.
    Home,
    /// What the rabbit tells: weather, air quality, podcasts, books.
    News,
    /// Tai chi, surprises, the magic 8 ball, the applications delivered
    /// with nabz (the Sudoku).
    Fun,
    /// Voice messages, Telegram, Mastodon.
    Messages,
}

impl Family {
    pub const ALL: [Family; 4] = [Family::Home, Family::News, Family::Fun, Family::Messages];

    /// Title of the family (msgid).
    pub fn title(self) -> &'static str {
        match self {
            Family::Home => "House",
            Family::News => "News",
            Family::Fun => "Games and surprises",
            Family::Messages => "Messages",
        }
    }
}

/// Page that shows the card of a service.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// The Rabbit page (`/`).
    Rabbit,
    Services(Family),
    Connections,
    /// No row: set tag by tag in the NFC tags page (radio, webhook).
    Tags,
}

#[derive(Debug)]
pub struct Service {
    /// Name of the application, prefix of its URLs (`/nabclockd/settings`).
    pub name: &'static str,
    /// Name of the card while it loads (msgid).
    pub title: &'static str,
    pub place: Place,
    /// Name of the application in the NFC tags page, if tags can use it.
    pub rfid_name: Option<&'static str>,
}

const fn service(
    name: &'static str,
    title: &'static str,
    place: Place,
    rfid_name: Option<&'static str>,
) -> Service {
    Service {
        name,
        title,
        place,
        rfid_name,
    }
}

/// Every service, in the order of the cards on their page.
pub const SERVICES: [Service; 18] = [
    service("nabclockd", "Clock", Place::Rabbit, Some("Clock")),
    service(
        "nabpresenced",
        "Welcome by phone",
        Place::Services(Family::Home),
        None,
    ),
    service(
        "nabbirthdayd",
        "Birthdays",
        Place::Services(Family::Home),
        None,
    ),
    service(
        "nabweatherd",
        "Weather",
        Place::Services(Family::News),
        Some("Weather"),
    ),
    service(
        "nabairqualityd",
        "Air quality",
        Place::Services(Family::News),
        Some("Air quality"),
    ),
    service(
        "nabpodcastd",
        "Podcasts",
        Place::Services(Family::News),
        Some("Podcast"),
    ),
    service(
        "nabbookd",
        "Interactive books",
        Place::Services(Family::News),
        Some("Interactive books"),
    ),
    service(
        "nabtaichid",
        "Tai chi",
        Place::Services(Family::Fun),
        Some("Tai chi"),
    ),
    service(
        "nabsurprised",
        "Surprise",
        Place::Services(Family::Fun),
        Some("Surprise"),
    ),
    service(
        "nab8balld",
        "Magic 8 Ball",
        Place::Services(Family::Fun),
        Some("Magic 8 Ball"),
    ),
    service(
        "nabmessagesd",
        "Messages",
        Place::Services(Family::Messages),
        None,
    ),
    service(
        "nabtelegramd",
        "Telegram",
        Place::Services(Family::Messages),
        None,
    ),
    service(
        "nabmastodond",
        "Mastodon",
        Place::Services(Family::Messages),
        None,
    ),
    service(
        "nabmqttd",
        "MQTT and Home Assistant",
        Place::Connections,
        None,
    ),
    service(
        "nabiftttd",
        "If This Then That",
        Place::Connections,
        Some("If This Then That"),
    ),
    service("nabblockly", "nabblockly", Place::Connections, None),
    service("nabradio", "Radio", Place::Tags, Some("Radio")),
    service("nabwebhook", "Webhook", Place::Tags, Some("Webhook")),
];

/// Applications that NFC tags can use: (application, name), by name
/// (`NabWebRfidView.get_rfid_services`).
pub fn rfid_applications() -> Vec<(&'static str, &'static str)> {
    let mut applications: Vec<(&str, &str)> = SERVICES
        .iter()
        .filter_map(|service| Some((service.name, service.rfid_name?)))
        .collect();
    applications.sort_by_key(|(_, name)| *name);
    applications
}

/// The services whose card is on `place`, in the order of the page.
pub fn cards_of(place: Place) -> Vec<&'static Service> {
    SERVICES.iter().filter(|s| s.place == place).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::has_french;

    fn names(place: Place) -> Vec<&'static str> {
        cards_of(place).iter().map(|service| service.name).collect()
    }

    #[test]
    fn places_of_the_cards() {
        assert_eq!(names(Place::Rabbit), ["nabclockd"]);
        assert_eq!(
            names(Place::Services(Family::Home)),
            ["nabpresenced", "nabbirthdayd"]
        );
        assert_eq!(
            names(Place::Services(Family::News)),
            ["nabweatherd", "nabairqualityd", "nabpodcastd", "nabbookd"]
        );
        assert_eq!(
            names(Place::Services(Family::Fun)),
            ["nabtaichid", "nabsurprised", "nab8balld"]
        );
        assert_eq!(
            names(Place::Services(Family::Messages)),
            ["nabmessagesd", "nabtelegramd", "nabmastodond"]
        );
        assert_eq!(
            names(Place::Connections),
            ["nabmqttd", "nabiftttd", "nabblockly"]
        );
        assert_eq!(names(Place::Tags), ["nabradio", "nabwebhook"]);
    }

    /// Every service has one place, and no family is empty.
    #[test]
    fn every_service_once() {
        let mut all: Vec<&str> = [Place::Rabbit, Place::Connections, Place::Tags]
            .into_iter()
            .chain(Family::ALL.into_iter().map(Place::Services))
            .flat_map(names)
            .collect();
        all.sort_unstable();
        let mut expected: Vec<&str> = SERVICES.iter().map(|service| service.name).collect();
        expected.sort_unstable();
        assert_eq!(all, expected);
        for family in Family::ALL {
            assert!(!cards_of(Place::Services(family)).is_empty(), "{family:?}");
        }
    }

    /// Every card is a route of the interface (`/<name>/settings`); the
    /// services without one are not on a page.
    #[test]
    fn every_card_has_its_route() -> std::io::Result<()> {
        let routes = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/app.rs"),
        )?;
        for service in SERVICES.iter().filter(|s| s.place != Place::Tags) {
            let route = format!("\"/{}/settings\"", service.name);
            assert!(routes.contains(&route), "{route}");
        }
        Ok(())
    }

    /// The names shown while the cards load are in the catalogs, but the
    /// names of products.
    #[test]
    fn titles_are_translated() {
        const PRODUCTS: [&str; 3] = ["nabblockly", "Telegram", "Mastodon"];
        for service in SERVICES.iter().filter(|s| s.place != Place::Tags) {
            if !PRODUCTS.contains(&service.title) {
                assert!(has_french(service.title), "{}", service.name);
            }
        }
        for family in Family::ALL {
            assert!(has_french(family.title()), "{family:?}");
        }
    }
}
