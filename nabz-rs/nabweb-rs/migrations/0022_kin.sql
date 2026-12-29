-- Le mariage dans la Garenne (nouveau en 1.17) : les rôles dans la famille (le couple, les
-- lapereaux), son nom, les livrets de famille reçus, la lignée et les béguins.
-- Toutes les dates de cette migration : bigint, millisecondes depuis 1970, comme changed_at et
-- ears_at de 0006.
-- nabwarrend_config :
--   pairing_intent : ce que donne le code de la ligne, choisi par le bouton (marry : « Demander en
--   mariage », kit : « Accueillir un lapereau », crush : « Donner un code de béguin ») ; lu par
--   nabz avec pairing_role = 'propose', remis à marry par nabz à la fin de l'appariement (un code
--   donné ensuite par une 1.16, qui ne l'écrit pas, est un code de famille).
--   family_name : le nom de famille, écrit par nabz seul (le nom tiré au mariage, changé par la
--   ligne, ou reçu du conjoint et des parents) ; family_name_at : quand il a été écrit (horloge de
--   Lamport : le dernier qui écrit gagne).
--   wed_at : la date du mariage dans la Garenne, écrite par nabz seul ; NULL : pas de couple.
--   mastodon_wed_at : la date du mariage sur Mastodon, écrite quand il se fait (nabz, ou la ligne
--   Mastodon qui accepte) ; NULL pour un mariage d'avant la 1.17 (pynab ne la gardait pas : pas de
--   noces).
--   Les demandes de la ligne, lues puis effacées par nabz (vide ou NULL : rien) :
--   family_name_request (« Changer le nom »), wed_at_request (la date du mariage corrigée),
--   forget_request (« Ne plus l'attendre » : la clé, en hexadécimal, du membre silencieux à
--   retirer de la famille de ce lapin), let_pass_request (« Laisser passer ce béguin » : la clé
--   du béguin).
--   pairing_state : gagne born (naissance), crush (béguin), et les refus adoption, married, kin,
--   crushes, old (le message `no` de l'autre lapin).
-- nabwarrend_member.role : écrit par nabz, le rôle du membre vu de ce lapin (me : ce lapin,
-- spouse : son conjoint, parent : un de ses parents, kit : un lapereau ; vide : de la famille,
-- une famille d'avant, sans rôles).
-- nabwarrend_record : écrite par nabz, les livrets reçus et vérifiés (ceux de la famille et des
-- lapereaux suivis), 16 au plus, et celui de ce lapin : la clé de l'auteur, le livret en clair
-- (JSON, 4000 octets au plus : MAX_RECORD de nabpresence::warren), quand il a été signé
-- (created_at, en millisecondes ; celui de ce lapin croît toujours, comme state_at).
-- nabwarrend_kin : écrite par nabz, la lignée de ce lapin, des noms seulement (32 lignes au
-- plus) : relation (grandparent, parent, child, grandchild), public_key (parents et lapereaux
-- seulement, pour leur adresser le livret et lire le leur), name, family_name, partner (le
-- conjoint d'un lapereau parti), via (le lapereau dont il est le petit-lapereau), left_burrow
-- (le lapereau a quitté le terrier), at (la naissance, ou l'écriture).
-- nabwarrend_crush : écrite par nabz, les béguins de ce lapin (3 au plus : MAX_CRUSHES) : sa
-- clé, son nom, son nom de famille, depuis quand (since), le dernier rendez-vous reçu
-- (last_meadow), et passed_at (le béguin est passé : montré sept jours, puis effacé).
-- « Divorcer » et « Quitter le terrier » réutilisent leave_requested : c'est le même départ.
-- Retour à la 1.16 : ses requêtes nomment leurs colonnes, et toutes les nouvelles
-- ont une valeur par défaut ; elle ne lit ni ces tables ni ces colonnes, et un pairing_state
-- qu'elle ne connaît pas ne s'affiche pas.
-- Les CHECK en expression régulière, comme dans 0005 : un « IN » sur un varchar ne revient pas
-- identique d'un pg_dump restauré (nabzctl le compare).
ALTER TABLE nabwarrend_config
    ADD COLUMN pairing_intent character varying(6) NOT NULL DEFAULT 'marry'
        CHECK (pairing_intent ~ '^(marry|kit|crush)$'),
    ADD COLUMN family_name character varying(40) NOT NULL DEFAULT '',
    ADD COLUMN family_name_at bigint NOT NULL DEFAULT 0,
    ADD COLUMN wed_at bigint,
    ADD COLUMN mastodon_wed_at bigint,
    ADD COLUMN family_name_request character varying(40) NOT NULL DEFAULT '',
    ADD COLUMN wed_at_request bigint,
    ADD COLUMN forget_request character varying(64) NOT NULL DEFAULT ''
        CHECK (forget_request ~ '^([0-9a-f]{64})?$'),
    ADD COLUMN let_pass_request character varying(64) NOT NULL DEFAULT ''
        CHECK (let_pass_request ~ '^([0-9a-f]{64})?$'),
    DROP CONSTRAINT nabwarrend_config_pairing_state_check,
    ADD CONSTRAINT nabwarrend_config_pairing_state_check
        CHECK (pairing_state ~ '^(none|waiting|done|expired|full|busy|failed|born|crush|adoption|married|kin|crushes|old)$');
ALTER TABLE nabwarrend_member
    ADD COLUMN role character varying(6) NOT NULL DEFAULT ''
        CHECK (role ~ '^(|me|spouse|parent|kit)$');
CREATE TABLE nabwarrend_record (
    public_key character(64) PRIMARY KEY CHECK (public_key ~ '^[0-9a-f]{64}$'),
    payload text NOT NULL CHECK (octet_length(payload) <= 4000),
    signed_at bigint NOT NULL
);
CREATE TABLE nabwarrend_kin (
    id serial PRIMARY KEY,
    relation character varying(11) NOT NULL
        CHECK (relation ~ '^(grandparent|parent|child|grandchild)$'),
    public_key character(64) CHECK (public_key ~ '^[0-9a-f]{64}$'),
    name character varying(40) NOT NULL DEFAULT '',
    family_name character varying(40) NOT NULL DEFAULT '',
    partner character varying(40) NOT NULL DEFAULT '',
    via character varying(40) NOT NULL DEFAULT '',
    left_burrow boolean NOT NULL DEFAULT false,
    at bigint NOT NULL
);
CREATE TABLE nabwarrend_crush (
    public_key character(64) PRIMARY KEY CHECK (public_key ~ '^[0-9a-f]{64}$'),
    name character varying(40) NOT NULL DEFAULT '',
    family_name character varying(40) NOT NULL DEFAULT '',
    since bigint NOT NULL,
    last_meadow bigint,
    passed_at bigint
);
