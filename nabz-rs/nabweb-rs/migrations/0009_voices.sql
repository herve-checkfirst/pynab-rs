-- Les voix préparées à l'avance (nouveau en 1.8) : les messages programmés de ce lapin et les
-- phrases de l'accueil au retour à la maison. nabz (src/messages/prepare.rs) en fait fabriquer la
-- voix par le serveur de messages, comme celle des vœux d'anniversaire, et la garde dans le
-- dossier des vœux sous un nom tiré du texte et du ton (crate nabvoices) : une voix est prête
-- quand son fichier est là. Ni état ni nom de fichier en base.
-- Retour à la 1.7 : elle ne lit ni n'écrit ces tables et cette colonne ; la valeur par défaut
-- de speak_phrase remplit celle des téléphones qu'elle ajoute, la suppression d'un téléphone
-- emporte ses phrases (ON DELETE CASCADE). Son ménage des vœux efface les voix de ces tables,
-- que la 1.8 refait au retour.
-- Les CHECK en expression régulière, comme dans 0005 : un « IN » sur un varchar ne revient pas
-- identique d'un pg_dump restauré (nabzctl le compare).

-- Un message que ce lapin dira plus tard, demandé par l'interface, Telegram ou Nostr.
-- tone : le ton de la voix (nabvoices::Tone). at : quand le dire ; endormi à cette heure, le
-- lapin le dit à son réveil, le jour même. asked_by : qui l'a demandé, 'web',
-- 'telegram:<compte>' ou 'nostr:<clé publique en hexadécimal>' (chacun voit et annule les
-- siens). said : dit (jamais redit, même l'horloge reculée) ; la ligne part le lendemain.
-- warned : la personne a été prévenue la veille que la voix n'était pas prête.
-- Au plus nabvoices::MAX_SCHEDULED non dits, dont MAX_SCHEDULED_EACH par personne de Telegram ou
-- de Nostr, vérifié à l'ajout.
CREATE TABLE nabmessagesd_scheduled (
    id serial PRIMARY KEY,
    text character varying(300) NOT NULL CHECK (btrim(text) <> ''),
    tone character varying(6) NOT NULL DEFAULT 'normal' CHECK (tone ~ '^(normal|enjoue|calme)$'),
    at timestamp with time zone NOT NULL,
    asked_by character varying(70) NOT NULL
        CHECK (asked_by ~ '^(web|telegram:-?[0-9]{1,19}|nostr:[0-9a-f]{64})$'),
    created_at timestamp with time zone NOT NULL DEFAULT now(),
    said boolean NOT NULL DEFAULT false,
    warned boolean NOT NULL DEFAULT false
);

-- La case « Dire une phrase en l'accueillant » d'un téléphone.
ALTER TABLE nabpresenced_phone ADD COLUMN speak_phrase boolean NOT NULL DEFAULT false;

-- Les phrases de l'accueil : celles d'un téléphone (phone_id), ou pour tout le monde (NULL).
-- {prénom} y est remplacé par le prénom du téléphone accueilli.
CREATE TABLE nabpresenced_phrase (
    id serial PRIMARY KEY,
    phone_id integer REFERENCES nabpresenced_phone (id) ON DELETE CASCADE,
    text character varying(120) NOT NULL CHECK (btrim(text) <> '')
);
-- Les trois phrases proposées pour tout le monde (à retirer ou compléter dans la carte).
INSERT INTO nabpresenced_phrase (text) VALUES
    ('Bonjour {prénom} !'),
    ('Te revoilà, {prénom} !'),
    ('Contente de te revoir, {prénom}.');
