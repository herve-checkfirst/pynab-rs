//! The services of the rabbit and where their cards are. Born from the
//! applications of pynab, with their name in the NFC tags page (pynab:
//! nab*/__init__.py); the pages are nabz's own since Django is gone:
//!
//! - Rabbit (`/`): the clock, with the state of the rabbit and its voice;
//! - Services (`/services/`): what the rabbit does by itself, by category;
//! - Connections (`/connections/`): its links with other systems (MQTT and
//!   Home Assistant, IFTTT, nabblockly, the applications installed from an
//!   address);
//! - no row: the webhook, set tag by tag in the NFC tags page.

/// Category of the Services page (« rubrique »), in the order of the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    /// The people of the house: Welcome home, the Bluetooth speaker, the
    /// birthdays.
    Home,
    /// What the rabbit tells: weather, air quality, podcasts, radios, books,
    /// audio books.
    News,
    /// Tai chi, surprises, the magic 8 ball, « What's this song? », the
    /// exquisite corpses, the applications delivered with nabz (the Sudoku).
    Fun,
    /// Voice messages, Telegram, Mastodon, the warren.
    Messages,
}

impl Category {
    pub const ALL: [Category; 4] = [
        Category::Home,
        Category::News,
        Category::Fun,
        Category::Messages,
    ];

    /// Title of the category (msgid).
    pub fn title(self) -> &'static str {
        match self {
            Category::Home => "House",
            Category::News => "News",
            Category::Fun => "Games and surprises",
            Category::Messages => "Messages",
        }
    }
}

/// Page that shows the card of a service.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// The Rabbit page (`/`).
    Rabbit,
    Services(Category),
    Connections,
    /// No row: set tag by tag in the NFC tags page (the webhook).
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
pub const SERVICES: [Service; 24] = [
    service("nabclockd", "Clock", Place::Rabbit, Some("Clock")),
    service(
        "nabpresenced",
        "Welcome home",
        Place::Services(Category::Home),
        None,
    ),
    service(
        "nabspeaker",
        "Bluetooth speaker",
        Place::Services(Category::Home),
        None,
    ),
    service(
        "nabbirthdayd",
        "Birthdays",
        Place::Services(Category::Home),
        None,
    ),
    service(
        "nabweatherd",
        "Weather",
        Place::Services(Category::News),
        Some("Weather"),
    ),
    service(
        "nabairqualityd",
        "Air quality",
        Place::Services(Category::News),
        Some("Air quality"),
    ),
    service(
        "nabpodcastd",
        "Podcasts",
        Place::Services(Category::News),
        Some("Podcast"),
    ),
    service(
        "nabradio",
        "Radio",
        Place::Services(Category::News),
        Some("Radio"),
    ),
    service(
        "nabbookd",
        "Interactive books",
        Place::Services(Category::News),
        Some("Interactive books"),
    ),
    service(
        "nablibrivox",
        "Audio books",
        Place::Services(Category::News),
        Some("Audio book"),
    ),
    service(
        "nabtaichid",
        "Tai chi",
        Place::Services(Category::Fun),
        Some("Tai chi"),
    ),
    service(
        "nabsurprised",
        "Surprise",
        Place::Services(Category::Fun),
        Some("Surprise"),
    ),
    service(
        "nab8balld",
        "Magic 8 Ball",
        Place::Services(Category::Fun),
        Some("Magic 8 Ball"),
    ),
    service(
        "nabsongd",
        "What's this song?",
        Place::Services(Category::Fun),
        None,
    ),
    service(
        "nabcadavred",
        "Exquisite corpses",
        Place::Services(Category::Fun),
        None,
    ),
    service(
        "nabmessagesd",
        "Messages",
        Place::Services(Category::Messages),
        None,
    ),
    service(
        "nabtelegramd",
        "Telegram",
        Place::Services(Category::Messages),
        None,
    ),
    service(
        "nabmastodond",
        "Mastodon",
        Place::Services(Category::Messages),
        None,
    ),
    service(
        "nabwarrend",
        "Warren",
        Place::Services(Category::Messages),
        None,
    ),
    service(
        "nabmqttd",
        "MQTT and Home Assistant",
        Place::Connections,
        None,
    ),
    service("nabautomationsd", "Automations", Place::Connections, None),
    service(
        "nabiftttd",
        "If This Then That",
        Place::Connections,
        Some("If This Then That"),
    ),
    service("nabblockly", "nabblockly", Place::Connections, None),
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
            names(Place::Services(Category::Home)),
            ["nabpresenced", "nabspeaker", "nabbirthdayd"]
        );
        assert_eq!(
            names(Place::Services(Category::News)),
            [
                "nabweatherd",
                "nabairqualityd",
                "nabpodcastd",
                "nabradio",
                "nabbookd",
                "nablibrivox"
            ]
        );
        assert_eq!(
            names(Place::Services(Category::Fun)),
            [
                "nabtaichid",
                "nabsurprised",
                "nab8balld",
                "nabsongd",
                "nabcadavred"
            ]
        );
        assert_eq!(
            names(Place::Services(Category::Messages)),
            ["nabmessagesd", "nabtelegramd", "nabmastodond", "nabwarrend"]
        );
        assert_eq!(
            names(Place::Connections),
            ["nabmqttd", "nabautomationsd", "nabiftttd", "nabblockly"]
        );
        assert_eq!(names(Place::Tags), ["nabwebhook"]);
    }

    /// Every service has one place, and no category is empty.
    #[test]
    fn every_service_once() {
        let mut all: Vec<&str> = [Place::Rabbit, Place::Connections, Place::Tags]
            .into_iter()
            .chain(Category::ALL.into_iter().map(Place::Services))
            .flat_map(names)
            .collect();
        all.sort_unstable();
        let mut expected: Vec<&str> = SERVICES.iter().map(|service| service.name).collect();
        expected.sort_unstable();
        assert_eq!(all, expected);
        for category in Category::ALL {
            assert!(
                !cards_of(Place::Services(category)).is_empty(),
                "{category:?}"
            );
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

    /// The docs that count the services say how many rows this table has
    /// (in words, FR and EN): a new service changes them too.
    #[test]
    fn docs_count_the_services() -> std::io::Result<()> {
        assert_eq!(
            SERVICES.len(),
            24,
            "write the new count here and in the docs"
        );
        let (french, english) = ("vingt-quatre services", "twenty-four services");
        let docs = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs");
        for (doc, words) in [
            ("README.md", french),
            ("dev/architecture.md", french),
            ("en/README.md", english),
            ("en/dev/architecture.md", english),
        ] {
            let text = std::fs::read_to_string(docs.join(doc))?;
            assert!(text.contains(words), "docs/{doc}: « {words} »");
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
        for category in Category::ALL {
            assert!(has_french(category.title()), "{category:?}");
        }
    }
}
