-- Les automatisations (nouveau en 1.15) : n8n, Node-RED, Home Assistant sans MQTT, Make… La
-- ligne Automatisations de la page Connexions (nabweb-rs, src/pages/automations.rs), lue par nabz
-- (src/automations) : une seule ligne, id = 1.
--
-- enabled : l'interrupteur de la ligne ; rien n'est envoyé ni obéi sans lui.
-- Du lapin vers l'automate : webhook_url, l'adresse où nabz envoie ses événements (vide : nulle
-- part) ; webhook_secret, la clé de leur signature (HMAC-SHA256), faite par la carte et montrée
-- une seule fois (hexadécimal, 64 caractères ; nabz en a besoin telle quelle pour signer).
-- De l'automate vers le lapin : commands, l'adresse HTTP du lapin obéit (éteinte au départ) ;
-- token_hash, le SHA-256 (hexadécimal) du jeton montré une seule fois par la carte : le jeton
-- lui-même n'est gardé nulle part ; allow_reboot, la commande « reboot » obéie (refusée au départ).
--
-- Retour à la 1.14 : elle ne lit ni n'écrit cette table.
CREATE TABLE nabautomationsd_config (
    id integer PRIMARY KEY CHECK (id = 1),
    enabled boolean NOT NULL DEFAULT false,
    webhook_url character varying(2048) NOT NULL DEFAULT '',
    webhook_secret character varying(64) NOT NULL DEFAULT '',
    commands boolean NOT NULL DEFAULT false,
    token_hash character varying(64) NOT NULL DEFAULT '',
    allow_reboot boolean NOT NULL DEFAULT false
);
INSERT INTO nabautomationsd_config (id) VALUES (1);
