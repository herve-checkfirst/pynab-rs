//! The French names of large cities abroad (« Londres », « Pékin »), and
//! the place Météo-France knows them by: its search does not know most of
//! them, or finds first another place (« Londres » is in Argentina first,
//! « Pékin » in Illinois). Names checked on Météo-France in December 2026.
//!
//! A name that is also a place of France (« Vienne », « Venise ») is not
//! taken from here unless its country is written (« Vienne, Autriche »): the
//! place of France is chosen, and the answer offers the other one.

use super::normalized;

/// A large city abroad, by its French name.
#[derive(Debug, PartialEq, Eq)]
pub struct Exonym {
    /// The French name, as shown (« Pékin »).
    pub french: &'static str,
    /// Météo-France's name, also searched ("Beijing").
    pub name: &'static str,
    /// ISO 3166-1 code of its country.
    pub country: &'static str,
    /// A place of France has the same name (« Vienne », in Isère).
    pub also_in_france: bool,
}

const fn city(french: &'static str, name: &'static str, country: &'static str) -> Exonym {
    Exonym {
        french,
        name,
        country,
        also_in_france: false,
    }
}

const fn also_in_france(french: &'static str, name: &'static str, country: &'static str) -> Exonym {
    Exonym {
        french,
        name,
        country,
        also_in_france: true,
    }
}

/// The cities, sorted by French name.
const EXONYMS: [Exonym; 51] = [
    city("Alger", "Algiers", "DZ"),
    city("Anvers", "Antwerpen", "BE"),
    city("Athènes", "Athens", "GR"),
    city("Bagdad", "Baghdad", "IQ"),
    city("Bâle", "Basel", "CH"),
    city("Barcelone", "Barcelona", "ES"),
    also_in_france("Berne", "Bern", "CH"),
    city("Beyrouth", "Beirut", "LB"),
    city("Bombay", "Mumbai", "IN"),
    city("Bruxelles", "Brussels", "BE"),
    city("Bucarest", "Bucharest", "RO"),
    city("Calcutta", "Kolkata", "IN"),
    also_in_france("Cologne", "Köln", "DE"),
    city("Copenhague", "Copenhagen", "DK"),
    city("Cracovie", "Krakow", "PL"),
    city("Damas", "Damascus", "SY"),
    city("Djakarta", "Jakarta", "ID"),
    city("Édimbourg", "Edinburgh", "GB"),
    city("Florence", "Florence", "IT"),
    city("Francfort", "Frankfurt", "DE"),
    city("Gênes", "Genoa", "IT"),
    city("Genève", "Genève", "CH"),
    city("Hambourg", "Hamburg", "DE"),
    city("Jérusalem", "Jerusalem", "IL"),
    city("Kyiv", "Kiev", "UA"),
    also_in_france("La Haye", "The Hague", "NL"),
    city("La Havane", "Havana", "CU"),
    city("La Mecque", "Mecca", "SA"),
    city("La Nouvelle-Orléans", "New Orleans", "US"),
    also_in_france("Le Caire", "Cairo", "EG"),
    city("Le Cap", "Cape Town", "ZA"),
    city("Lisbonne", "Lisbon", "PT"),
    city("Londres", "London", "GB"),
    city("Manille", "Manila", "PH"),
    city("Marrakech", "Marrakesh", "MA"),
    city("Mexico", "Mexico City", "MX"),
    city("Milan", "Milano", "IT"),
    city("Moscou", "Moscow", "RU"),
    city("Naples", "Napoli", "IT"),
    city("Nouvelle-Orléans", "New Orleans", "US"),
    city("Pékin", "Beijing", "CN"),
    city("Philadelphie", "Philadelphia", "US"),
    city("Saint-Pétersbourg", "Saint Petersburg", "RU"),
    city("Séoul", "Seoul", "KR"),
    city("Séville", "Sevilla", "ES"),
    city("Singapour", "Singapore", "SG"),
    city("Tanger", "Tangier", "MA"),
    city("Téhéran", "Tehran", "IR"),
    city("Varsovie", "Warsaw", "PL"),
    also_in_france("Venise", "Venice", "IT"),
    also_in_france("Vienne", "Vienna", "AT"),
];

/// The city of this French name (normalized: `super::normalized`), if the
/// table has it.
pub fn exonym(name: &str) -> Option<&'static Exonym> {
    EXONYMS
        .iter()
        .find(|exonym| normalized(exonym.french) == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn found_by_their_french_name() {
        assert_eq!(exonym("londres").map(|city| city.name), Some("London"));
        assert_eq!(exonym("pekin").map(|city| city.name), Some("Beijing"));
        assert_eq!(
            exonym("saint petersbourg").map(|city| city.country),
            Some("RU")
        );
        assert_eq!(
            exonym("le caire").map(|city| city.also_in_france),
            Some(true)
        );
        assert_eq!(exonym("paris"), None);
        assert_eq!(exonym(""), None);
    }

    /// One entry a name, each with a name for Météo-France and a country
    /// code of two capitals.
    #[test]
    fn well_formed() {
        for (index, city) in EXONYMS.iter().enumerate() {
            let key = normalized(city.french);
            assert!(
                EXONYMS[index + 1..]
                    .iter()
                    .all(|other| normalized(other.french) != key),
                "{}",
                city.french
            );
            assert!(!city.name.is_empty(), "{}", city.french);
            assert!(
                city.country.len() == 2 && city.country.bytes().all(|b| b.is_ascii_uppercase()),
                "{}",
                city.french
            );
        }
    }
}
