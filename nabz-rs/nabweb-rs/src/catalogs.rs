//! French catalogs embedded by `build.rs`, from the highest precedence to the
//! lowest, relative to the crate (`locale/<application>/fr_FR/LC_MESSAGES/`):
//! the catalogs of the Django applications, moved here unchanged, in the
//! order of Django's `INSTALLED_APPS` (Django kept the first translation
//! found), then the messages added by nabweb-rs.

pub const FRENCH_CATALOGS: [&str; 16] = [
    "locale/nab8balld/fr_FR/LC_MESSAGES/django.po",
    "locale/nabbookd/fr_FR/LC_MESSAGES/django.po",
    "locale/nabclockd/fr_FR/LC_MESSAGES/django.po",
    "locale/nabmastodond/fr_FR/LC_MESSAGES/django.po",
    "locale/nabsurprised/fr_FR/LC_MESSAGES/django.po",
    "locale/nabtaichid/fr_FR/LC_MESSAGES/django.po",
    "locale/nabweatherd/fr_FR/LC_MESSAGES/django.po",
    "locale/nabairqualityd/fr_FR/LC_MESSAGES/django.po",
    "locale/nabweb/fr_FR/LC_MESSAGES/django.po",
    "locale/nabiftttd/fr_FR/LC_MESSAGES/django.po",
    "locale/nabradio/fr_FR/LC_MESSAGES/django.po",
    "locale/nabwebhook/fr_FR/LC_MESSAGES/django.po",
    "locale/nabbirthdayd/fr_FR/LC_MESSAGES/django.po",
    "locale/nabmessagesd/fr_FR/LC_MESSAGES/django.po",
    "locale/nabtelegramd/fr_FR/LC_MESSAGES/django.po",
    "locale/nabweb-rs/fr_FR/LC_MESSAGES/nabweb-rs.po",
];
