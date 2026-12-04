//! The texts of the portal, in French and English, chosen by
//! `Accept-Language` (French without it: the rabbit's language).

use crate::network::{Failure, PskError};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    English,
    French,
}

impl Lang {
    /// The preferred of French and English in an `Accept-Language` header
    /// (`fr-FR,fr;q=0.9,en;q=0.8`): highest quality, then first listed.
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
        best.map_or(Lang::French, |(lang, _)| lang)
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

    /// Why an attempt failed.
    pub fn failure(self, failure: Failure) -> String {
        let french = self == Lang::French;
        let text = match failure {
            Failure::WrongPassword if french => "mot de passe refusé",
            Failure::WrongPassword => "password rejected",
            Failure::NotFound if french => "réseau introuvable",
            Failure::NotFound => "network not found",
            Failure::NoAddress if french => "pas d'adresse IP reçue (DHCP)",
            Failure::NoAddress => "no IP address received (DHCP)",
            Failure::Timeout if french => "pas de réponse à temps",
            Failure::Timeout => "no answer in time",
            Failure::Replaced if french => "NetworkManager a choisi un autre réseau",
            Failure::Replaced => "NetworkManager chose another network",
            Failure::Internal if french => "erreur de NetworkManager (voir le journal)",
            Failure::Internal => "NetworkManager error (see the log)",
            Failure::Other(code) if french => return format!("échec (code {code})"),
            Failure::Other(code) => return format!("failure (code {code})"),
        };
        text.to_owned()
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
    pub choose: &'static str,
    pub none_seen: &'static str,
    pub secured: &'static str,
    pub open: &'static str,
    pub hidden: &'static str,
    pub hidden_help: &'static str,
    pub password: &'static str,
    pub password_help: &'static str,
    pub connect: &'static str,
    pub rescan: &'static str,
    pub scan_refused: &'static str,
    pub busy: &'static str,
    pub trying_title: &'static str,
    pub trying: &'static str,
    pub trying_nose: &'static str,
    pub trying_then: &'static str,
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
    intro: "Choisissez le réseau Wi-Fi auquel le lapin doit se connecter.",
    choose: "Réseaux visibles",
    none_seen: "Aucun réseau vu.",
    secured: "protégé",
    open: "sans mot de passe",
    hidden: "Réseau caché (nom à saisir)",
    hidden_help: "Laissez vide pour utiliser le réseau coché.",
    password: "Mot de passe",
    password_help: "Laissez vide pour un réseau sans mot de passe.",
    connect: "Connecter",
    rescan: "Actualiser la liste",
    scan_refused: "Le lapin ne peut pas chercher les réseaux pendant qu'il est point \
                   d'accès : la liste date de son ouverture.",
    busy: "Le lapin est occupé : réessayez dans quelques secondes.",
    trying_title: "Connexion en cours",
    trying: "Le lapin essaie de se connecter à",
    trying_nose: "Son nez deviendra vert s'il y arrive.",
    trying_then: "Reconnectez ce téléphone à votre réseau habituel : l'interface du lapin \
                  sera à l'adresse http://nabaztag.local/.",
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
    intro: "Choose the Wi-Fi network the rabbit should connect to.",
    choose: "Visible networks",
    none_seen: "No network seen.",
    secured: "secured",
    open: "no password",
    hidden: "Hidden network (type its name)",
    hidden_help: "Leave empty to use the checked network.",
    password: "Password",
    password_help: "Leave empty for a network without a password.",
    connect: "Connect",
    rescan: "Refresh the list",
    scan_refused: "The rabbit cannot look for networks while it is an access point: the \
                   list dates from its opening.",
    busy: "The rabbit is busy: try again in a few seconds.",
    trying_title: "Connecting",
    trying: "The rabbit is trying to connect to",
    trying_nose: "Its nose will turn green if it succeeds.",
    trying_then: "Reconnect this phone to your usual network: the rabbit's interface will \
                  be at http://nabaztag.local/.",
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
        assert_eq!(Lang::choose(None), Lang::French);
        assert_eq!(Lang::choose(Some("")), Lang::French);
        assert_eq!(Lang::choose(Some("de-DE")), Lang::French);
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
        assert_eq!(
            Lang::English.failure(Failure::Other(36)),
            "failure (code 36)"
        );
        // The French colon has a space before it, the English one not.
        assert_eq!(
            Lang::French.last_attempt("Maison", Failure::WrongPassword),
            "Dernier essai, Maison : mot de passe refusé"
        );
        assert_eq!(
            Lang::English.last_attempt("Maison", Failure::NotFound),
            "Last attempt, Maison: network not found"
        );
    }
}
