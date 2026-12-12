//! The names of the countries, from their ISO 3166-1 code (Météo-France
//! gives the code of a place: "RU"), in French and in English, as they are
//! said every day ("Russie", not "Fédération de Russie").

use super::{Lang, normalized};

/// (code, French, English), sorted by code. A static: [`country_codes`]
/// lends its codes.
static COUNTRIES: [(&str, &str, &str); 250] = [
    ("AD", "Andorre", "Andorra"),
    ("AE", "Émirats arabes unis", "United Arab Emirates"),
    ("AF", "Afghanistan", "Afghanistan"),
    ("AG", "Antigua-et-Barbuda", "Antigua and Barbuda"),
    ("AI", "Anguilla", "Anguilla"),
    ("AL", "Albanie", "Albania"),
    ("AM", "Arménie", "Armenia"),
    ("AO", "Angola", "Angola"),
    ("AQ", "Antarctique", "Antarctica"),
    ("AR", "Argentine", "Argentina"),
    ("AS", "Samoa américaines", "American Samoa"),
    ("AT", "Autriche", "Austria"),
    ("AU", "Australie", "Australia"),
    ("AW", "Aruba", "Aruba"),
    ("AX", "Åland", "Åland Islands"),
    ("AZ", "Azerbaïdjan", "Azerbaijan"),
    ("BA", "Bosnie-Herzégovine", "Bosnia and Herzegovina"),
    ("BB", "Barbade", "Barbados"),
    ("BD", "Bangladesh", "Bangladesh"),
    ("BE", "Belgique", "Belgium"),
    ("BF", "Burkina Faso", "Burkina Faso"),
    ("BG", "Bulgarie", "Bulgaria"),
    ("BH", "Bahreïn", "Bahrain"),
    ("BI", "Burundi", "Burundi"),
    ("BJ", "Bénin", "Benin"),
    ("BL", "Saint-Barthélemy", "Saint Barthélemy"),
    ("BM", "Bermudes", "Bermuda"),
    ("BN", "Brunei", "Brunei"),
    ("BO", "Bolivie", "Bolivia"),
    ("BQ", "Pays-Bas caribéens", "Caribbean Netherlands"),
    ("BR", "Brésil", "Brazil"),
    ("BS", "Bahamas", "Bahamas"),
    ("BT", "Bhoutan", "Bhutan"),
    ("BV", "Île Bouvet", "Bouvet Island"),
    ("BW", "Botswana", "Botswana"),
    ("BY", "Biélorussie", "Belarus"),
    ("BZ", "Belize", "Belize"),
    ("CA", "Canada", "Canada"),
    ("CC", "Îles Cocos", "Cocos Islands"),
    (
        "CD",
        "République démocratique du Congo",
        "Democratic Republic of the Congo",
    ),
    ("CF", "Centrafrique", "Central African Republic"),
    ("CG", "Congo", "Congo"),
    ("CH", "Suisse", "Switzerland"),
    ("CI", "Côte d'Ivoire", "Côte d'Ivoire"),
    ("CK", "Îles Cook", "Cook Islands"),
    ("CL", "Chili", "Chile"),
    ("CM", "Cameroun", "Cameroon"),
    ("CN", "Chine", "China"),
    ("CO", "Colombie", "Colombia"),
    ("CR", "Costa Rica", "Costa Rica"),
    ("CU", "Cuba", "Cuba"),
    ("CV", "Cap-Vert", "Cape Verde"),
    ("CW", "Curaçao", "Curaçao"),
    ("CX", "Île Christmas", "Christmas Island"),
    ("CY", "Chypre", "Cyprus"),
    ("CZ", "Tchéquie", "Czechia"),
    ("DE", "Allemagne", "Germany"),
    ("DJ", "Djibouti", "Djibouti"),
    ("DK", "Danemark", "Denmark"),
    ("DM", "Dominique", "Dominica"),
    ("DO", "République dominicaine", "Dominican Republic"),
    ("DZ", "Algérie", "Algeria"),
    ("EC", "Équateur", "Ecuador"),
    ("EE", "Estonie", "Estonia"),
    ("EG", "Égypte", "Egypt"),
    ("EH", "Sahara occidental", "Western Sahara"),
    ("ER", "Érythrée", "Eritrea"),
    ("ES", "Espagne", "Spain"),
    ("ET", "Éthiopie", "Ethiopia"),
    ("FI", "Finlande", "Finland"),
    ("FJ", "Fidji", "Fiji"),
    ("FK", "Îles Malouines", "Falkland Islands"),
    ("FM", "Micronésie", "Micronesia"),
    ("FO", "Îles Féroé", "Faroe Islands"),
    ("FR", "France", "France"),
    ("GA", "Gabon", "Gabon"),
    ("GB", "Royaume-Uni", "United Kingdom"),
    ("GD", "Grenade", "Grenada"),
    ("GE", "Géorgie", "Georgia"),
    ("GF", "Guyane", "French Guiana"),
    ("GG", "Guernesey", "Guernsey"),
    ("GH", "Ghana", "Ghana"),
    ("GI", "Gibraltar", "Gibraltar"),
    ("GL", "Groenland", "Greenland"),
    ("GM", "Gambie", "Gambia"),
    ("GN", "Guinée", "Guinea"),
    ("GP", "Guadeloupe", "Guadeloupe"),
    ("GQ", "Guinée équatoriale", "Equatorial Guinea"),
    ("GR", "Grèce", "Greece"),
    ("GS", "Géorgie du Sud", "South Georgia"),
    ("GT", "Guatemala", "Guatemala"),
    ("GU", "Guam", "Guam"),
    ("GW", "Guinée-Bissau", "Guinea-Bissau"),
    ("GY", "Guyana", "Guyana"),
    ("HK", "Hong Kong", "Hong Kong"),
    (
        "HM",
        "Îles Heard-et-MacDonald",
        "Heard and McDonald Islands",
    ),
    ("HN", "Honduras", "Honduras"),
    ("HR", "Croatie", "Croatia"),
    ("HT", "Haïti", "Haiti"),
    ("HU", "Hongrie", "Hungary"),
    ("ID", "Indonésie", "Indonesia"),
    ("IE", "Irlande", "Ireland"),
    ("IL", "Israël", "Israel"),
    ("IM", "Île de Man", "Isle of Man"),
    ("IN", "Inde", "India"),
    (
        "IO",
        "Territoire britannique de l'océan Indien",
        "British Indian Ocean Territory",
    ),
    ("IQ", "Irak", "Iraq"),
    ("IR", "Iran", "Iran"),
    ("IS", "Islande", "Iceland"),
    ("IT", "Italie", "Italy"),
    ("JE", "Jersey", "Jersey"),
    ("JM", "Jamaïque", "Jamaica"),
    ("JO", "Jordanie", "Jordan"),
    ("JP", "Japon", "Japan"),
    ("KE", "Kenya", "Kenya"),
    ("KG", "Kirghizistan", "Kyrgyzstan"),
    ("KH", "Cambodge", "Cambodia"),
    ("KI", "Kiribati", "Kiribati"),
    ("KM", "Comores", "Comoros"),
    ("KN", "Saint-Christophe-et-Niévès", "Saint Kitts and Nevis"),
    ("KP", "Corée du Nord", "North Korea"),
    ("KR", "Corée du Sud", "South Korea"),
    ("KW", "Koweït", "Kuwait"),
    ("KY", "Îles Caïmans", "Cayman Islands"),
    ("KZ", "Kazakhstan", "Kazakhstan"),
    ("LA", "Laos", "Laos"),
    ("LB", "Liban", "Lebanon"),
    ("LC", "Sainte-Lucie", "Saint Lucia"),
    ("LI", "Liechtenstein", "Liechtenstein"),
    ("LK", "Sri Lanka", "Sri Lanka"),
    ("LR", "Liberia", "Liberia"),
    ("LS", "Lesotho", "Lesotho"),
    ("LT", "Lituanie", "Lithuania"),
    ("LU", "Luxembourg", "Luxembourg"),
    ("LV", "Lettonie", "Latvia"),
    ("LY", "Libye", "Libya"),
    ("MA", "Maroc", "Morocco"),
    ("MC", "Monaco", "Monaco"),
    ("MD", "Moldavie", "Moldova"),
    ("ME", "Monténégro", "Montenegro"),
    ("MF", "Saint-Martin", "Saint Martin"),
    ("MG", "Madagascar", "Madagascar"),
    ("MH", "Îles Marshall", "Marshall Islands"),
    ("MK", "Macédoine du Nord", "North Macedonia"),
    ("ML", "Mali", "Mali"),
    ("MM", "Birmanie", "Myanmar"),
    ("MN", "Mongolie", "Mongolia"),
    ("MO", "Macao", "Macao"),
    ("MP", "Îles Mariannes du Nord", "Northern Mariana Islands"),
    ("MQ", "Martinique", "Martinique"),
    ("MR", "Mauritanie", "Mauritania"),
    ("MS", "Montserrat", "Montserrat"),
    ("MT", "Malte", "Malta"),
    ("MU", "Maurice", "Mauritius"),
    ("MV", "Maldives", "Maldives"),
    ("MW", "Malawi", "Malawi"),
    ("MX", "Mexique", "Mexico"),
    ("MY", "Malaisie", "Malaysia"),
    ("MZ", "Mozambique", "Mozambique"),
    ("NA", "Namibie", "Namibia"),
    ("NC", "Nouvelle-Calédonie", "New Caledonia"),
    ("NE", "Niger", "Niger"),
    ("NF", "Île Norfolk", "Norfolk Island"),
    ("NG", "Nigeria", "Nigeria"),
    ("NI", "Nicaragua", "Nicaragua"),
    ("NL", "Pays-Bas", "Netherlands"),
    ("NO", "Norvège", "Norway"),
    ("NP", "Népal", "Nepal"),
    ("NR", "Nauru", "Nauru"),
    ("NU", "Niue", "Niue"),
    ("NZ", "Nouvelle-Zélande", "New Zealand"),
    ("OM", "Oman", "Oman"),
    ("PA", "Panama", "Panama"),
    ("PE", "Pérou", "Peru"),
    ("PF", "Polynésie française", "French Polynesia"),
    ("PG", "Papouasie-Nouvelle-Guinée", "Papua New Guinea"),
    ("PH", "Philippines", "Philippines"),
    ("PK", "Pakistan", "Pakistan"),
    ("PL", "Pologne", "Poland"),
    (
        "PM",
        "Saint-Pierre-et-Miquelon",
        "Saint Pierre and Miquelon",
    ),
    ("PN", "Îles Pitcairn", "Pitcairn Islands"),
    ("PR", "Porto Rico", "Puerto Rico"),
    ("PS", "Palestine", "Palestine"),
    ("PT", "Portugal", "Portugal"),
    ("PW", "Palaos", "Palau"),
    ("PY", "Paraguay", "Paraguay"),
    ("QA", "Qatar", "Qatar"),
    ("RE", "La Réunion", "Réunion"),
    ("RO", "Roumanie", "Romania"),
    ("RS", "Serbie", "Serbia"),
    ("RU", "Russie", "Russia"),
    ("RW", "Rwanda", "Rwanda"),
    ("SA", "Arabie saoudite", "Saudi Arabia"),
    ("SB", "Îles Salomon", "Solomon Islands"),
    ("SC", "Seychelles", "Seychelles"),
    ("SD", "Soudan", "Sudan"),
    ("SE", "Suède", "Sweden"),
    ("SG", "Singapour", "Singapore"),
    ("SH", "Sainte-Hélène", "Saint Helena"),
    ("SI", "Slovénie", "Slovenia"),
    ("SJ", "Svalbard et Jan Mayen", "Svalbard and Jan Mayen"),
    ("SK", "Slovaquie", "Slovakia"),
    ("SL", "Sierra Leone", "Sierra Leone"),
    ("SM", "Saint-Marin", "San Marino"),
    ("SN", "Sénégal", "Senegal"),
    ("SO", "Somalie", "Somalia"),
    ("SR", "Suriname", "Suriname"),
    ("SS", "Soudan du Sud", "South Sudan"),
    ("ST", "Sao Tomé-et-Principe", "São Tomé and Príncipe"),
    ("SV", "Salvador", "El Salvador"),
    ("SX", "Saint-Martin (partie néerlandaise)", "Sint Maarten"),
    ("SY", "Syrie", "Syria"),
    ("SZ", "Eswatini", "Eswatini"),
    ("TC", "Îles Turques-et-Caïques", "Turks and Caicos Islands"),
    ("TD", "Tchad", "Chad"),
    (
        "TF",
        "Terres australes françaises",
        "French Southern Territories",
    ),
    ("TG", "Togo", "Togo"),
    ("TH", "Thaïlande", "Thailand"),
    ("TJ", "Tadjikistan", "Tajikistan"),
    ("TK", "Tokelau", "Tokelau"),
    ("TL", "Timor oriental", "Timor-Leste"),
    ("TM", "Turkménistan", "Turkmenistan"),
    ("TN", "Tunisie", "Tunisia"),
    ("TO", "Tonga", "Tonga"),
    ("TR", "Turquie", "Turkey"),
    ("TT", "Trinité-et-Tobago", "Trinidad and Tobago"),
    ("TV", "Tuvalu", "Tuvalu"),
    ("TW", "Taïwan", "Taiwan"),
    ("TZ", "Tanzanie", "Tanzania"),
    ("UA", "Ukraine", "Ukraine"),
    ("UG", "Ouganda", "Uganda"),
    (
        "UM",
        "Îles mineures éloignées des États-Unis",
        "United States Minor Outlying Islands",
    ),
    ("US", "États-Unis", "United States"),
    ("UY", "Uruguay", "Uruguay"),
    ("UZ", "Ouzbékistan", "Uzbekistan"),
    ("VA", "Vatican", "Vatican City"),
    (
        "VC",
        "Saint-Vincent-et-les-Grenadines",
        "Saint Vincent and the Grenadines",
    ),
    ("VE", "Venezuela", "Venezuela"),
    ("VG", "Îles Vierges britanniques", "British Virgin Islands"),
    (
        "VI",
        "Îles Vierges des États-Unis",
        "United States Virgin Islands",
    ),
    ("VN", "Viêt Nam", "Vietnam"),
    ("VU", "Vanuatu", "Vanuatu"),
    ("WF", "Wallis-et-Futuna", "Wallis and Futuna"),
    ("WS", "Samoa", "Samoa"),
    ("XK", "Kosovo", "Kosovo"),
    ("YE", "Yémen", "Yemen"),
    ("YT", "Mayotte", "Mayotte"),
    ("ZA", "Afrique du Sud", "South Africa"),
    ("ZM", "Zambie", "Zambia"),
    ("ZW", "Zimbabwe", "Zimbabwe"),
];

/// The name of the country of this code, in this language; an unknown code
/// as it is (Météo-France may give a code this table does not have yet).
pub fn country_name(code: &str, lang: Lang) -> &str {
    match COUNTRIES.binary_search_by(|(known, _, _)| (*known).cmp(code)) {
        Ok(index) => match lang {
            Lang::French => COUNTRIES[index].1,
            Lang::English => COUNTRIES[index].2,
        },
        Err(_) => code,
    }
}

/// Other names of a few countries, as people write them after a city
/// (« Londres Angleterre »), normalized (`super::normalized`), and their
/// codes: « Congo » alone is either of the two (Brazzaville, Kinshasa).
/// Read before the table of the countries.
const OTHER_NAMES: [(&str, &[&str]); 12] = [
    ("angleterre", &["GB"]),
    ("england", &["GB"]),
    ("grande bretagne", &["GB"]),
    ("great britain", &["GB"]),
    ("uk", &["GB"]),
    ("usa", &["US"]),
    ("hollande", &["NL"]),
    ("holland", &["NL"]),
    ("congo", &["CG", "CD"]),
    ("rdc", &["CD"]),
    ("rd congo", &["CD"]),
    ("republique du congo", &["CG"]),
];

/// The codes of the country named `name` (normalized: `super::normalized`),
/// in French or in English, with or without its article (« Réunion » for
/// « La Réunion »), or by one of a few other names (« Angleterre »): one
/// code, two for « Congo », none for a name that is no country.
pub fn country_codes(name: &str) -> &'static [&'static str] {
    if name.is_empty() {
        return &[];
    }
    if let Some((_, codes)) = OTHER_NAMES.iter().find(|(other, _)| *other == name) {
        return codes;
    }
    let named = |country: &str| {
        let country = normalized(country);
        country == name
            || ["la ", "le ", "les ", "l "]
                .iter()
                .any(|article| country.strip_prefix(article) == Some(name))
    };
    COUNTRIES
        .iter()
        .find(|(_, french, english)| named(french) || named(english))
        .map_or(&[], |(code, _, _)| std::slice::from_ref(code))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sorted_unique_codes() {
        assert!(
            COUNTRIES.windows(2).all(|pair| pair[0].0 < pair[1].0),
            "the table must be sorted by code, without duplicates"
        );
        assert!(
            COUNTRIES.iter().all(|(code, _, _)| code.len() == 2
                && code.bytes().all(|byte| byte.is_ascii_uppercase()))
        );
    }

    #[test]
    fn names() {
        assert_eq!(country_name("RU", Lang::French), "Russie");
        assert_eq!(country_name("US", Lang::French), "États-Unis");
        assert_eq!(country_name("US", Lang::English), "United States");
        assert_eq!(country_name("AD", Lang::French), "Andorre");
        assert_eq!(country_name("ZW", Lang::English), "Zimbabwe");
        assert_eq!(country_name("QZ", Lang::French), "QZ");
        assert_eq!(country_name("", Lang::French), "");
    }

    #[test]
    fn codes() {
        assert_eq!(country_codes("royaume uni"), ["GB"]);
        assert_eq!(country_codes("united kingdom"), ["GB"]);
        assert_eq!(country_codes("angleterre"), ["GB"]);
        assert_eq!(country_codes("canada"), ["CA"]);
        assert_eq!(country_codes("etats unis"), ["US"]);
        assert_eq!(country_codes("reunion"), ["RE"]);
        assert_eq!(country_codes("la reunion"), ["RE"]);
        assert_eq!(country_codes("cote d ivoire"), ["CI"]);
        assert_eq!(country_codes("georgia"), ["GE"]);
        // Both Congos, or one.
        assert_eq!(country_codes("congo"), ["CG", "CD"]);
        assert_eq!(country_codes("rdc"), ["CD"]);
        assert_eq!(country_codes("republique democratique du congo"), ["CD"]);
        assert!(country_codes("londres").is_empty());
        assert!(country_codes("").is_empty());
        // Every name of the table is found from its normalized form.
        for (code, french, english) in &COUNTRIES {
            let french = country_codes(&normalized(french));
            let english = country_codes(&normalized(english));
            assert!(french.contains(code) && english.contains(code), "{code}");
        }
    }
}
