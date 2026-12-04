//! The services of the rabbit and their cards: what Django finds in the
//! `__init__.py` of each application (`NABAZTAG_SERVICE_PRIORITY`,
//! `NABAZTAG_SERVICE_PAGE`, `NABAZTAG_RFID_APPLICATION_NAME`).

/// Page that shows the settings card of a service.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardPage {
    Home,
    Services,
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

/// In the order of `INSTALLED_APPS` (`nabweb/settings.py`).
pub const SERVICES: [Service; 14] = [
    service("nab8balld", 6, CardPage::Services, Some("Magic 8 Ball")),
    service(
        "nabbookd",
        10,
        CardPage::Services,
        Some("Interactive books"),
    ),
    service("nabclockd", 1, CardPage::Services, Some("Clock")),
    service("nabmastodond", 1, CardPage::Home, None),
    service("nabsurprised", 5, CardPage::Services, Some("Surprise")),
    service("nabtaichid", 3, CardPage::Services, Some("Tai Chi")),
    service("nabweatherd", 2, CardPage::Services, Some("Weather")),
    service("nabairqualityd", 4, CardPage::Services, Some("Air quality")),
    service(
        "nabiftttd",
        10,
        CardPage::Services,
        Some("If This Then That"),
    ),
    service("nabradio", 10, CardPage::Services, Some("Radio")),
    service("nabwebhook", 10, CardPage::Services, Some("Webhook")),
    service("nabbirthdayd", 11, CardPage::Services, None),
    service("nabmessagesd", 12, CardPage::Services, None),
    service("nabtelegramd", 13, CardPage::Services, None),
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
    fn order_of_django() {
        assert_eq!(cards_of(CardPage::Home), ["nabmastodond"]);
        assert_eq!(
            cards_of(CardPage::Services),
            [
                "nabclockd",
                "nabweatherd",
                "nabtaichid",
                "nabairqualityd",
                "nabsurprised",
                "nab8balld",
                "nabbookd",
                "nabiftttd",
                "nabradio",
                "nabwebhook",
                "nabbirthdayd",
                "nabmessagesd",
                "nabtelegramd",
            ]
        );
    }

    /// The table matches the `__init__.py` of the applications.
    #[test]
    fn same_as_the_applications() -> std::io::Result<()> {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        for service in &SERVICES {
            let init = std::fs::read_to_string(root.join(service.name).join("__init__.py"))?;
            let priority = format!("NABAZTAG_SERVICE_PRIORITY = {}", service.priority);
            assert!(init.contains(&priority), "{}", service.name);
            assert_eq!(
                init.contains("NABAZTAG_SERVICE_PAGE = \"home\""),
                service.page == CardPage::Home,
                "{}",
                service.name
            );
            let rfid = service
                .rfid_name
                .map(|name| format!("NABAZTAG_RFID_APPLICATION_NAME = \"{name}\""));
            assert_eq!(
                rfid.is_some_and(|line| init.contains(&line)),
                init.contains("NABAZTAG_RFID_APPLICATION_NAME"),
                "{}",
                service.name
            );
        }
        Ok(())
    }
}
