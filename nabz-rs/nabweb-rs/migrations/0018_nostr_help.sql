-- Les alertes du lapin à ses humains et l'aide à distance (nouveau en 1.15), sur Nostr.
-- nabwarrend_human.alerts : la case « Reçoit les alertes » de chaque personne autorisée,
-- décochée par défaut : le lapin lui écrit (message privé) quand une alerte cochée ci-dessous se
-- produit, une fois par événement.
-- nabwarrend_config.alert_upgrade, alert_failure, alert_room : les alertes envoyées (une
-- nouvelle version de nabz, un service qui s'arrête sans cesse, l'air de la pièce), cochées par
-- défaut : rien ne part tant que personne n'a la case « Reçoit les alertes ».
-- nabwarrend_config.alerted_release : écrit par nabz, la dernière version annoncée (pas deux
-- fois la même).
-- nabwarrend_config.remote_help : la case « Aide à distance », décochée par défaut : les
-- personnes qui peuvent redémarrer le lapin peuvent alors aussi lancer sa mise à jour et
-- relancer un de ses services, par message privé.
-- nabwarrend_help: écrit par nabz, ce que l'aide à distance a fait (les 20 dernières actions),
-- montré par la ligne Garenne ; le nom de la personne, jamais sa clé.
-- Retour à la 1.14 : ses requêtes ne nomment ni ces colonnes ni cette table.
ALTER TABLE nabwarrend_human ADD COLUMN alerts boolean NOT NULL DEFAULT false;
ALTER TABLE nabwarrend_config
    ADD COLUMN alert_upgrade boolean NOT NULL DEFAULT true,
    ADD COLUMN alert_failure boolean NOT NULL DEFAULT true,
    ADD COLUMN alert_room boolean NOT NULL DEFAULT true,
    ADD COLUMN alerted_release character varying(32) NOT NULL DEFAULT '',
    ADD COLUMN remote_help boolean NOT NULL DEFAULT false;
-- Le CHECK en expression régulière, comme dans 0005 : un « IN » sur un varchar ne revient pas
-- identique d'un pg_dump restauré (nabzctl le compare).
CREATE TABLE nabwarrend_help (
    id serial PRIMARY KEY,
    done_at timestamp with time zone NOT NULL DEFAULT now(),
    person character varying(40) NOT NULL,
    action character varying(16) NOT NULL
        CHECK (action ~ '^(upgrade|nabz|nabd-rs|nabweb|nabz-bt)$')
);
