-- Les radios favorites et l'annuaire des radios du monde (nouveau en 1.16).
-- Retour à la 1.15 : elle ignore la colonne et les deux tables ; ses radios gardent l'ordre de
-- leur ajout.
-- Les CHECK en expression régulière, comme dans 0005 et 0009 (nabzctl compare les pg_dump).

-- Une radio favorite (l'étoile de la carte Radio) : les favorites passent en tête de la liste,
-- de /radio et des tags ; la voix et le geste « radio » jouent la première de la liste, donc la
-- première favorite s'il y en a une.
ALTER TABLE nabradio_station ADD COLUMN favorite boolean NOT NULL DEFAULT false;

-- L'annuaire IPRD (iprd-org.github.io), copié par nabz (src/radio_directory) un pays après
-- l'autre, une fois par mois, et cherché par la page Trouver une radio de nabweb-rs, qui ne
-- demande rien à IPRD.
CREATE TABLE nabradio_directory_config (
    id integer PRIMARY KEY CHECK (id = 1),
    -- Écrit par nabweb-rs : la première visite de la page, ou son bouton Mettre à jour
    -- l'annuaire ; nabz le remet à faux en commençant la copie.
    update_asked boolean NOT NULL DEFAULT false,
    -- Écrits par nabz. La copie en cours : le rang du prochain pays (NULL : aucune copie en
    -- cours) et son départ.
    copy_offset integer CHECK (copy_offset >= 0),
    copy_started_at timestamp with time zone,
    -- Le départ de la dernière copie finie, et la prochaine copie (une fois par mois ; le
    -- lendemain après une copie qui n'a presque rien trouvé). NULL : jamais demandée.
    copied_at timestamp with time zone,
    next_update_at timestamp with time zone,
    -- Le code du dernier problème de la copie (nabz, services::copy::Problem::code), traduit
    -- par la page ; vide sans problème.
    copy_error character varying(20) NOT NULL DEFAULT '' CHECK (copy_error ~ '^[a-z-]{0,20}$')
);
INSERT INTO nabradio_directory_config (id) VALUES (1);
-- Les radios de l'annuaire, une par adresse de flux (son id reste d'une copie à l'autre).
-- `genres` : tels qu'IPRD les écrit ; `themes` : les bits des thèmes de la page
-- (nabweb_settings::radios::THEMES) ; `words` et `name_words` : les mots du nom et des genres,
-- et du nom seul, sans accents ni majuscules (nabweb_settings::text), pour chercher.
CREATE TABLE nabradio_directory (
    id serial PRIMARY KEY,
    url character varying(500) NOT NULL UNIQUE CHECK (url ~ '^https?://'),
    name character varying(60) NOT NULL,
    country character varying(2) NOT NULL CHECK (country ~ '^[a-z]{2}$'),
    genres character varying(300) NOT NULL,
    themes integer NOT NULL,
    words text NOT NULL,
    name_words text NOT NULL,
    -- Le départ de la copie qui l'a écrite : une copie finie retire les radios qu'elle n'a pas
    -- vues.
    copied_at timestamp with time zone NOT NULL
);
CREATE INDEX nabradio_directory_country ON nabradio_directory (country);
