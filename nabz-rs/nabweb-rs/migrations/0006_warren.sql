-- La Garenne (familles de lapins par Nostr) : la ligne de nabweb-rs règle le service, nabz
-- (src/warren) s'y connecte aux relais avec la clé du lapin (un fichier à lui, jamais ici) et y
-- écrit la famille. Rien des messages échangés.
CREATE TABLE nabwarrend_config (
    id integer PRIMARY KEY CHECK (id = 1),
    enabled boolean NOT NULL DEFAULT false,
    -- Le nom de ce lapin pour sa famille (vide : aucun).
    name character varying(40) NOT NULL DEFAULT '',
    -- Lire à voix haute les messages des humains autorisés (voix du serveur de messages).
    speak_messages boolean NOT NULL DEFAULT true,
    -- Écrit par nabz : la clé publique du lapin (hexadécimal ; la ligne l'affiche en npub).
    public_key character varying(64) NOT NULL DEFAULT '' CHECK (public_key ~ '^([0-9a-f]{64})?$'),
    -- L'appairage demandé par la ligne : 'propose' (code donné) ou 'accept' (code saisi), le code
    -- de quatre mots et sa fin (10 min). Effacés par nabz dès la fin de l'appairage, qu'il note
    -- dans pairing_state.
    pairing_role character varying(10) NOT NULL DEFAULT 'none'
        CHECK (pairing_role ~ '^(none|propose|accept)$'),
    pairing_code character varying(40) NOT NULL DEFAULT ''
        CHECK (pairing_code ~ '^([a-z]{1,8}(-[a-z]{1,8}){3})?$'),
    pairing_expires timestamp with time zone,
    pairing_state character varying(10) NOT NULL DEFAULT 'none'
        CHECK (pairing_state ~ '^(none|waiting|done|expired|full|busy|failed)$'),
    -- « Quitter la famille », demandé par la ligne, fait par nabz.
    leave_requested boolean NOT NULL DEFAULT false,
    -- Écrits par nabz : les dernières oreilles de la famille (pour un retour en ligne) et quand
    -- elles ont bougé (millisecondes depuis 1970), le nombre de relais connectés.
    ears_left smallint CHECK (ears_left BETWEEN 0 AND 16),
    ears_right smallint CHECK (ears_right BETWEEN 0 AND 16),
    ears_at bigint NOT NULL DEFAULT 0,
    relays_connected integer NOT NULL DEFAULT 0,
    -- Écrits par nabz : quand le dernier état a été signé (secondes depuis 1970 ; le suivant est
    -- toujours plus tard), et l'attente de l'heure du réseau (le lapin n'a pas d'horloge à lui).
    state_at bigint NOT NULL DEFAULT 0,
    waiting_clock boolean NOT NULL DEFAULT false
);
INSERT INTO nabwarrend_config (id) VALUES (1);
-- Écrite par nabz : les membres de la famille, ce lapin compris, et les départs des 30 derniers
-- jours (present = false) ; changed_at : quand l'entrée a été écrite (millisecondes, horloge de
-- son auteur, toujours après l'entrée qu'il connaissait : la plus récente gagne).
CREATE TABLE nabwarrend_member (
    public_key character(64) PRIMARY KEY CHECK (public_key ~ '^[0-9a-f]{64}$'),
    name character varying(40) NOT NULL DEFAULT '',
    present boolean NOT NULL,
    changed_at bigint NOT NULL
);
-- Les humains dont le lapin accepte les messages privés (NIP-17), par leur clé publique.
CREATE TABLE nabwarrend_human (
    id serial PRIMARY KEY,
    name character varying(40) NOT NULL UNIQUE,
    public_key character(64) NOT NULL UNIQUE CHECK (public_key ~ '^[0-9a-f]{64}$')
);
-- Les relais Nostr (8 au plus) ; trois relais publics par défaut, modifiables dans la ligne.
CREATE TABLE nabwarrend_relay (
    id serial PRIMARY KEY,
    url character varying(200) NOT NULL UNIQUE CHECK (url ~ '^wss?://[a-z0-9.-]+(:[0-9]{1,5})?(/[A-Za-z0-9/._~-]*)?$')
);
INSERT INTO nabwarrend_relay (url) VALUES ('wss://nos.lol'), ('wss://relay.primal.net'), ('wss://nostr.mom');
