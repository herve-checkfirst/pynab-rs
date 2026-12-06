//! The services of the rabbit and their cards. The Home page holds the
//! general settings of the rabbit (its clock, its links with the outside:
//! message server, Telegram, MQTT), the Services page what it does. Born
//! from the applications of pynab, their priority, page and name in the NFC
//! page (pynab: nab*/__init__.py); the pages are nabz's own since Django is
//! gone.

/// Page that shows the settings card of a service.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardPage {
    Home,
    Services,
    /// No card: set tag by tag in the NFC page (radio, webhook).
    None,
}

#[derive(Debug)]
pub struct Service {
    /// Name of the application, prefix of its URLs (`/nabclockd/settings`).
    pub name: &'static str,
    /// Order of the cards (stable: equal priorities keep the order below).
    pub priority: u8,
    pub page: CardPage,
    /// Name of the application in the NFC page, if tags can use it.
    pub rfid_name: Option<&'static str>,
}

const fn service(
    name: &'static str,
    priority: u8,
    page: CardPage,
    rfid_name: Option<&'static str>,
) -> Service {
    Service {
        name,
        priority,
        page,
        rfid_name,
    }
}

/// Every card, ordered by priority on its page (equal priorities keep the
/// order below).
pub const SERVICES: [Service; 17] = [
    // General settings of the rabbit.
    service("nabclockd", 1, CardPage::Home, Some("Clock")),
    service("nabmessagesd", 2, CardPage::Home, None),
    service("nabtelegramd", 3, CardPage::Home, None),
    service("nabmqttd", 4, CardPage::Home, None),
    // What the rabbit does.
    service("nabweatherd", 2, CardPage::Services, Some("Weather")),
    service("nabtaichid", 3, CardPage::Services, Some("Tai Chi")),
    service("nabairqualityd", 4, CardPage::Services, Some("Air quality")),
    service("nabsurprised", 5, CardPage::Services, Some("Surprise")),
    service("nab8balld", 6, CardPage::Services, Some("Magic 8 Ball")),
    service(
        "nabbookd",
        10,
        CardPage::Services,
        Some("Interactive books"),
    ),
    service(
        "nabiftttd",
        10,
        CardPage::Services,
        Some("If This Then That"),
    ),
    service("nabradio", 10, CardPage::None, Some("Radio")),
    service("nabwebhook", 10, CardPage::None, Some("Webhook")),
    service("nabpodcastd", 10, CardPage::Services, Some("Podcast")),
    service("nabbirthdayd", 11, CardPage::Services, None),
    service("nabmastodond", 12, CardPage::Services, None),
    service("nabblockly", 13, CardPage::Services, None),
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

/// Services whose card is on `page`, by priority (`BaseView.get_services`).
pub fn cards_of(page: CardPage) -> Vec<&'static str> {
    let mut services: Vec<&Service> = SERVICES.iter().filter(|s| s.page == page).collect();
    services.sort_by_key(|service| service.priority);
    services.iter().map(|service| service.name).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_of_the_cards() {
        assert_eq!(
            cards_of(CardPage::Home),
            ["nabclockd", "nabmessagesd", "nabtelegramd", "nabmqttd"]
        );
        assert_eq!(
            cards_of(CardPage::Services),
            [
                "nabweatherd",
                "nabtaichid",
                "nabairqualityd",
                "nabsurprised",
                "nab8balld",
                "nabbookd",
                "nabiftttd",
                "nabpodcastd",
                "nabbirthdayd",
                "nabmastodond",
                "nabblockly",
            ]
        );
    }

    /// Every card is a route of the interface (`/<name>/settings`); the
    /// services without one are not on a page.
    #[test]
    fn every_card_has_its_route() -> std::io::Result<()> {
        let routes = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/app.rs"),
        )?;
        for service in SERVICES.iter().filter(|s| s.page != CardPage::None) {
            let route = format!("\"/{}/settings\"", service.name);
            assert!(routes.contains(&route), "{route}");
        }
        Ok(())
    }
}
