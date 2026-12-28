-- Partager un tag NFC dans la Garenne (nouveau en 1.16) : une radio, un podcast, un livre audio
-- ou une chorégraphie, envoyé par un lapin de la famille, que la page Tags NFC propose de mettre
-- sur un tag de ce lapin.
-- nabwarrend_offer : écrite par nabz, ce que les membres ont envoyé (8 au plus, les plus
-- récents), déjà vérifié par nabz (ni adresse du réseau local, ni identifiants, ni webhook) ;
-- sender, la clé publique du membre (hexadécimal) : ses envois partent avec lui quand il quitte
-- la famille ; payload, l'envoi tel que le protocole le décrit (JSON) ; le même envoi du même
-- membre n'est gardé qu'une fois, de 5000 octets au plus (protocol::MAX_SIGNAL de nabz, comme
-- un partage envoyé). La page l'efface quand le tag est fait, ou refusé.
-- nabwarrend_config.share_request : le bouton « Partager avec la famille » de la page Tags NFC
-- (JSON : type, ref, to ; vide : rien), share_asked : quand il a été pressé ; lus et effacés par
-- nabz, qui note dans share_state ce qui est arrivé (none, waiting : pas encore lu, sent : parti,
-- wait : un envoi au même membre il y a moins d'une minute, stranger : pas de la famille,
-- missing, local, secret, too_long, invalid : pas envoyé, et pourquoi).
-- nabpodcastd_feed.elsewhere : un podcast reçu de la famille, dont nabz lit le flux par Internet
-- seulement (jamais le réseau de la maison, ni par un nom, ni par une redirection).
-- Retour à la 1.15 : ses requêtes ne nomment ni ces colonnes ni cette table (elle ajoute un
-- podcast par (name, url) : elsewhere vaut alors false).
-- Les CHECK en expression régulière, comme dans 0005 : un « IN » sur un varchar ne revient pas
-- identique d'un pg_dump restauré (nabzctl le compare).
CREATE TABLE nabwarrend_offer (
    id serial PRIMARY KEY,
    sender character varying(64) NOT NULL CHECK (sender ~ '^[0-9a-f]{64}$'),
    payload text NOT NULL CHECK (char_length(payload) <= 5000),
    received_at timestamp with time zone NOT NULL DEFAULT now()
);
CREATE UNIQUE INDEX nabwarrend_offer_once ON nabwarrend_offer (sender, md5(payload));
ALTER TABLE nabwarrend_config
    ADD COLUMN share_request character varying(200) NOT NULL DEFAULT '',
    ADD COLUMN share_asked timestamp with time zone,
    ADD COLUMN share_state character varying(10) NOT NULL DEFAULT 'none'
        CHECK (share_state ~ '^(none|waiting|sent|wait|stranger|missing|local|secret|too_long|invalid)$');
ALTER TABLE nabpodcastd_feed ADD COLUMN elsewhere boolean NOT NULL DEFAULT false;
