//! The texts of the portal, in French and English, chosen by
//! `Accept-Language` (English when the browser asks for neither, or sends no
//! header).

use crate::network::{Failure, PskError};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    English,
    French,
}

impl Lang {
    /// The preferred of French and English in an `Accept-Language` header
    /// (`fr-FR,fr;q=0.9,en;q=0.8`): highest quality, then first listed;
    /// English if the header names neither (`de-DE`) or is missing.
    pub fn choose(header: Option<&str>) -> Lang {
        let mut best: Option<(Lang, f32)> = None;
        for item in header.unwrap_or_default().split(',') {
            let mut parts = item.split(';');
            let tag = parts.next().unwrap_or_default().trim().to_ascii_lowercase();
            let quality = parts
                .find_map(|p| p.trim().strip_prefix("q="))
                .and_then(|q| q.trim().parse::<f32>().ok())
                .unwrap_or(1.0);
            let primary = tag.split('-').next().unwrap_or_default();
            let lang = match primary {
                "fr" => Lang::French,
                "en" => Lang::English,
                _ => continue,
            };
            if quality > 0.0 && best.is_none_or(|(_, q)| quality > q) {
                best = Some((lang, quality));
            }
        }
        best.map_or(Lang::English, |(lang, _)| lang)
    }

    /// For `<html lang>`.
    pub fn code(self) -> &'static str {
        match self {
            Lang::French => "fr",
            Lang::English => "en",
        }
    }

    /// The texts of the pages.
    pub fn texts(self) -> &'static Texts {
        match self {
            Lang::French => &FRENCH,
            Lang::English => &ENGLISH,
        }
    }

    /// Why an attempt failed, in plain words (no « DHCP » nor
    /// « NetworkManager »: the details are in the log).
    pub fn failure(self, failure: Failure) -> String {
        let french = self == Lang::French;
        let text = match failure {
            Failure::WrongPassword if french => "mot de passe refusé",
            Failure::WrongPassword => "password rejected",
            Failure::NotFound if french => {
                "réseau introuvable (le lapin ne voit que les réseaux 2,4 GHz : vérifiez que la box en a un)"
            }
            Failure::NotFound => {
                "network not found (the rabbit only sees 2.4 GHz networks: check that the box has one)"
            }
            Failure::NoAddress if french => "la box n'a pas donné d'adresse au lapin",
            Failure::NoAddress => "the box gave the rabbit no address",
            Failure::Timeout if french => "pas de réponse à temps",
            Failure::Timeout => "no answer in time",
            Failure::Replaced if french => "le lapin a rejoint un autre réseau qu'il connaît",
            Failure::Replaced => "the rabbit joined another network it knows",
            Failure::Internal | Failure::Other(_) if french => "échec inattendu, réessayez",
            Failure::Internal | Failure::Other(_) => "unexpected failure, try again",
        };
        text.to_owned()
    }

    /// The network chosen has no internet (first boot of the image of nabz:
    /// nabz-attente-reseau forgot it after a few minutes, and wrote its name
    /// in [`crate::portal::NO_INTERNET`]); `name` empty if unknown.
    pub fn no_internet(self, name: &str) -> String {
        match (self, name.is_empty()) {
            (Lang::French, false) => format!(
                "Le lapin s'est connecté à {name}, mais n'a pas pu joindre Internet. Vérifiez que la box est bien reliée à Internet, ou choisissez un autre réseau."
            ),
            (Lang::French, true) => "Le lapin s'est connecté au réseau choisi, mais n'a pas pu joindre Internet. Vérifiez que la box est bien reliée à Internet, ou choisissez un autre réseau.".to_owned(),
            (Lang::English, false) => format!(
                "The rabbit joined {name}, but could not reach the internet. Check that the box is connected to the internet, or choose another network."
            ),
            (Lang::English, true) => "The rabbit joined the network chosen, but could not reach the internet. Check that the box is connected to the internet, or choose another network.".to_owned(),
        }
    }

    /// The line of the last attempt: « Dernier essai, Maison : mot de passe
    /// refusé », "Last attempt, Maison: password rejected".
    pub fn last_attempt(self, ssid: &str, failure: Failure) -> String {
        let reason = self.failure(failure);
        match self {
            Lang::French => format!("Dernier essai, {ssid} : {reason}"),
            Lang::English => format!("Last attempt, {ssid}: {reason}"),
        }
    }

    /// What is wrong in the form.
    pub fn form_error(self, error: FormError) -> &'static str {
        let t = self.texts();
        match error {
            FormError::NoNetwork => t.no_network,
            FormError::InvalidSsid => t.invalid_ssid,
            FormError::PasswordRequired => t.password_required,
            FormError::Password(PskError::TooShort) => t.password_too_short,
            FormError::Password(PskError::TooLong) => t.password_too_long,
            FormError::Password(PskError::InvalidCharacters) => t.password_characters,
        }
    }
}

/// What is wrong in a form of the portal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormError {
    NoNetwork,
    InvalidSsid,
    PasswordRequired,
    Password(PskError),
}

/// The texts of the pages (no HTML inside: the templates escape them).
#[derive(Debug)]
pub struct Texts {
    pub title: &'static str,
    pub intro: &'static str,
    pub band: &'static str,
    pub choose: &'static str,
    pub none_seen: &'static str,
    pub secured: &'static str,
    pub open: &'static str,
    pub hidden: &'static str,
    pub hidden_help: &'static str,
    pub password: &'static str,
    pub password_help: &'static str,
    pub show_password: &'static str,
    pub connect: &'static str,
    pub rescan: &'static str,
    pub scan_refused: &'static str,
    pub busy: &'static str,
    pub trying_title: &'static str,
    pub trying: &'static str,
    pub trying_nose: &'static str,
    pub trying_leave: &'static str,
    pub trying_install: &'static str,
    pub trying_then: &'static str,
    pub trying_several: &'static str,
    pub trying_other: &'static str,
    pub trying_failure: &'static str,
    pub no_network: &'static str,
    pub invalid_ssid: &'static str,
    pub password_required: &'static str,
    pub password_too_short: &'static str,
    pub password_too_long: &'static str,
    pub password_characters: &'static str,
}

const FRENCH: Texts = Texts {
    title: "Wi-Fi du lapin",
    intro: "Choisissez votre box dans la liste, tapez son mot de passe Wi-Fi, puis \
            Connecter.",
    band: "Le lapin ne capte que le Wi-Fi 2,4 GHz : une box réglée en 5 GHz seulement \
           n'apparaît pas dans la liste.",
    choose: "Réseaux visibles",
    none_seen: "Aucun réseau vu.",
    secured: "protégé",
    open: "sans mot de passe",
    hidden: "Ou un réseau absent de la liste (nom à saisir)",
    hidden_help: "Laissez vide pour utiliser le réseau coché.",
    password: "Mot de passe",
    password_help: "Laissez vide pour un réseau sans mot de passe.",
    show_password: "Afficher le mot de passe",
    connect: "Connecter",
    rescan: "Actualiser la liste",
    scan_refused: "Le lapin ne peut pas chercher les réseaux pendant qu'il est point \
                   d'accès : la liste date de son ouverture.",
    busy: "Le lapin est occupé : réessayez dans quelques secondes.",
    trying_title: "Connexion en cours",
    trying: "Le lapin essaie de se connecter à",
    trying_nose: "Son nez devient orange pendant l'essai, puis vert s'il y arrive.",
    trying_leave: "Vous pouvez quitter ce réseau : le téléphone revient de lui-même sur \
                   votre box.",
    trying_install: "Au premier démarrage, le lapin s'installe ensuite tout seul (une heure \
                     environ) : ne le débranchez pas.",
    trying_then: "Quand il a dit bonjour, ouvrez son interface :",
    trying_several: "avec plusieurs lapins à la maison :",
    trying_other: " ; sinon, l'adresse du lapin dans la liste des appareils de la box",
    trying_failure: "En cas d'échec, le point d'accès du lapin revient dans une minute \
                     environ : reconnectez-y ce téléphone, le portail dira pourquoi.",
    no_network: "Choisissez un réseau ou saisissez le nom d'un réseau caché.",
    invalid_ssid: "Le nom du réseau doit faire de 1 à 32 octets, sans caractère de contrôle.",
    password_required: "Ce réseau est protégé : le mot de passe est nécessaire.",
    password_too_short: "Le mot de passe doit faire au moins 8 caractères.",
    password_too_long: "Le mot de passe doit faire au plus 63 caractères (ou 64 chiffres \
                        hexadécimaux).",
    password_characters: "Le mot de passe ne peut contenir que des caractères ASCII \
                          imprimables (pas d'accents).",
};

const ENGLISH: Texts = Texts {
    title: "Rabbit Wi-Fi",
    intro: "Choose your router in the list, type its Wi-Fi password, then Connect.",
    band: "The rabbit only receives 2.4 GHz Wi-Fi: a router set to 5 GHz only does not \
           show in the list.",
    choose: "Visible networks",
    none_seen: "No network seen.",
    secured: "secured",
    open: "no password",
    hidden: "Or a network missing from the list (type its name)",
    hidden_help: "Leave empty to use the checked network.",
    password: "Password",
    password_help: "Leave empty for a network without a password.",
    show_password: "Show the password",
    connect: "Connect",
    rescan: "Refresh the list",
    scan_refused: "The rabbit cannot look for networks while it is an access point: the \
                   list dates from its opening.",
    busy: "The rabbit is busy: try again in a few seconds.",
    trying_title: "Connecting",
    trying: "The rabbit is trying to connect to",
    trying_nose: "Its nose turns orange while it tries, then green if it succeeds.",
    trying_leave: "You can leave this network: the phone goes back to your router by \
                   itself.",
    trying_install: "On its first boot, the rabbit then installs itself (about an hour): do \
                     not unplug it.",
    trying_then: "Once it has said hello, open its interface:",
    trying_several: "with several rabbits at home:",
    trying_other: "; else, the rabbit's address in the router's list of devices",
    trying_failure: "If it fails, the rabbit's access point comes back in about a minute: \
                     reconnect this phone to it, the portal will tell why.",
    no_network: "Choose a network or type the name of a hidden one.",
    invalid_ssid: "The network name must be 1 to 32 bytes long, without control characters.",
    password_required: "This network is secured: the password is needed.",
    password_too_short: "The password must be at least 8 characters long.",
    password_too_long: "The password must be at most 63 characters long (or 64 \
                        hexadecimal digits).",
    password_characters: "The password may only contain printable ASCII characters (no \
                          accents).",
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn languages() {
        // Neither French nor English: English.
        assert_eq!(Lang::choose(None), Lang::English);
        assert_eq!(Lang::choose(Some("")), Lang::English);
        assert_eq!(Lang::choose(Some("de-DE")), Lang::English);
        assert_eq!(Lang::choose(Some("de-DE,de;q=0.9,es;q=0.8")), Lang::English);
        assert_eq!(Lang::choose(Some("*")), Lang::English);
        assert_eq!(Lang::choose(Some("fr;q=0")), Lang::English);
        // "fr" only as the primary subtag, not inside another one.
        assert_eq!(Lang::choose(Some("frr,fy-NL")), Lang::English);
        // French as soon as it is named, even after another language.
        assert_eq!(Lang::choose(Some("de-DE,fr;q=0.5")), Lang::French);
        assert_eq!(Lang::choose(Some("en-US,en;q=0.9")), Lang::English);
        assert_eq!(Lang::choose(Some("fr-FR,fr;q=0.9,en;q=0.8")), Lang::French);
        assert_eq!(Lang::choose(Some("de,en;q=0.5,fr;q=0.7")), Lang::French);
        assert_eq!(
            Lang::choose(Some("FR-ca;q=0.2, EN-gb;q=0.3")),
            Lang::English
        );
        assert_eq!(Lang::choose(Some("en;q=0,fr;q=0.1")), Lang::French);
        assert_eq!(Lang::choose(Some("en, fr")), Lang::English);
        assert_eq!(Lang::choose(Some("en;q=nonsense")), Lang::English);
    }

    #[test]
    fn failures_are_translated() {
        assert_eq!(
            Lang::French.failure(Failure::WrongPassword),
            "mot de passe refusé"
        );
        // No code, no jargon.
        assert_eq!(
            Lang::English.failure(Failure::Other(36)),
            "unexpected failure, try again"
        );
        for failure in [
            Failure::WrongPassword,
            Failure::NotFound,
            Failure::NoAddress,
            Failure::Timeout,
            Failure::Replaced,
            Failure::Internal,
            Failure::Other(36),
        ] {
            for lang in [Lang::French, Lang::English] {
                let text = lang.failure(failure);
                for jargon in ["DHCP", "NetworkManager", "36"] {
                    assert!(!text.contains(jargon), "{text}");
                }
            }
        }
        assert!(Lang::French.failure(Failure::NotFound).contains("2,4 GHz"));
        assert!(Lang::English.failure(Failure::NotFound).contains("2.4 GHz"));
        // The French colon has a space before it, the English one not.
        assert_eq!(
            Lang::French.last_attempt("Maison", Failure::WrongPassword),
            "Dernier essai, Maison : mot de passe refusé"
        );
        assert_eq!(
            Lang::English.last_attempt("Maison", Failure::Timeout),
            "Last attempt, Maison: no answer in time"
        );
    }

    #[test]
    fn no_internet() {
        assert!(
            Lang::French
                .no_internet("Maison")
                .starts_with("Le lapin s'est connecté à Maison, mais")
        );
        assert!(
            Lang::English
                .no_internet("")
                .starts_with("The rabbit joined the network chosen")
        );
    }
}
