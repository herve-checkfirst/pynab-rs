-- Accueil au retour à la maison (présence Bluetooth) : la ligne de nabweb-rs règle le service,
-- nabz (src/presence) demande à nabz-bt si chaque téléphone répond, y écrit l'état et accueille les
-- retours. Contrat commun (bornes, clés, purge) : la crate nabpresence.
CREATE TABLE nabpresenced_config (
    id integer PRIMARY KEY CHECK (id = 1),
    enabled boolean NOT NULL DEFAULT false,
    -- Un retour n'est accueilli qu'après une absence d'au moins ce nombre de minutes.
    absence_minutes integer NOT NULL DEFAULT 30 CHECK (absence_minutes BETWEEN 5 AND 1440),
    -- Heures calmes (sans accueil), en minutes depuis minuit, heure du lapin : de quiet_start
    -- (compris) à quiet_end (exclu), par-dessus minuit si quiet_end vient avant ; égales : aucune.
    quiet_start integer NOT NULL DEFAULT 1320 CHECK (quiet_start BETWEEN 0 AND 1439),
    quiet_end integer NOT NULL DEFAULT 480 CHECK (quiet_end BETWEEN 0 AND 1439),
    -- Le lapin s'endort quand tout le monde est parti et se réveille au premier retour.
    sleep_when_away boolean NOT NULL DEFAULT false,
    -- Écrit par nabz : le problème du Bluetooth (clé de nabpresence::status::Problem).
    problem character varying(40) NOT NULL DEFAULT 'none',
    -- Écrit par nabz : ce que l'accueil a fait de la dérogation de l'Horloge (option sommeil ;
    -- nabz-rs/src/presence/sleep.rs), pour qu'un redémarrage de nabz reprenne où il en était.
    -- Jamais qui : 'idle', 'asleep', 'wake-owed' ou 'awoken'.
    welcome_sleep character varying(10) NOT NULL DEFAULT 'idle'
        CHECK (welcome_sleep ~ '^(idle|asleep|wake-owed|awoken)$')
);
-- Sa seule ligne, créée ici (comme celle des podcasts).
INSERT INTO nabpresenced_config (id) VALUES (1);
-- Les téléphones suivis. Jamais le nom Bluetooth du téléphone : seulement le prénom choisi dans
-- la carte. Vie privée : pas d'historique ; état et heures de plus de 24 h effacés
-- (nabpresence::status::PURGE).
CREATE TABLE nabpresenced_phone (
    id serial PRIMARY KEY,
    name character varying(40) NOT NULL UNIQUE,
    -- L'adresse Bluetooth classique, en majuscules (AA:BB:CC:DD:EE:01).
    address character varying(17) NOT NULL UNIQUE CHECK (address ~ '^([0-9A-F]{2}:){5}[0-9A-F]{2}$'),
    -- Le geste d'accueil : 'ears-and-lights', 'taichi', 'surprise', 'wakeup' ou 'chor:<nom>'.
    greeting character varying(60) NOT NULL DEFAULT 'ears-and-lights',
    -- Écrits par nabz : l'état ('unknown', 'present', 'absent'), quand il a été confirmé pour la
    -- dernière fois, et la dernière réponse du téléphone. Le CHECK en expression régulière : un
    -- « IN » sur un varchar ne revient pas identique d'un pg_dump restauré (nabzctl le compare).
    state character varying(10) NOT NULL DEFAULT 'unknown' CHECK (state ~ '^(unknown|present|absent)$'),
    state_at timestamp with time zone,
    last_seen timestamp with time zone
);
