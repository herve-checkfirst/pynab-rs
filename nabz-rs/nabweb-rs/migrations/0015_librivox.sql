-- Les livres audio de LibriVox (nouveau en 1.13) : la ligne Livres audio de la page Services
-- (nabweb-rs) active le service et choisit les langues gardées ; nabz (src/librivox) copie le
-- catalogue de LibriVox, récupère les chapitres des livres de la bibliothèque, et les lit avec
-- un tag de l'application nablibrivox ou le bouton Écouter de la page Livres audio.
-- Retour à la 1.12 : elle ne lit ni n'écrit ces tables.
-- Les CHECK en expression régulière, comme dans 0005 et 0009 (nabzctl compare les pg_dump).
CREATE TABLE nablibrivox_config (
    id integer PRIMARY KEY CHECK (id = 1),
    -- Désactivé par défaut : le lapin contacte librivox.org et archive.org.
    enabled boolean NOT NULL DEFAULT false,
    -- Les langues gardées, comme LibriVox les nomme (`French,English`) ; vide : la langue de
    -- l'interface (nabweb_settings::librivox).
    languages character varying(200) NOT NULL DEFAULT '',
    -- Écrits par nabz : la copie du catalogue. Les langues de la copie faite ou en cours (une
    -- autre langue demande une nouvelle copie entière).
    copy_languages character varying(200) NOT NULL DEFAULT '',
    -- La copie en cours : le rang du prochain livre demandé (NULL : aucune copie en cours),
    -- son départ, et, pour une mise à jour, la date `since` demandée (NULL : copie entière).
    copy_offset integer CHECK (copy_offset >= 0),
    copy_started_at timestamp with time zone,
    copy_since timestamp with time zone,
    -- Le départ de la dernière copie finie, et la prochaine mise à jour (une fois par semaine).
    copied_at timestamp with time zone,
    next_update_at timestamp with time zone,
    -- Le code du dernier problème de la copie (nabz, librivox::Problem::code), traduit par la
    -- ligne ; vide sans problème.
    copy_error character varying(20) NOT NULL DEFAULT '' CHECK (copy_error ~ '^[a-z-]{0,20}$'),
    -- Écrits par nabweb-rs : le bouton Écouter de la page, le livre et l'heure de la demande ;
    -- nabz le lit une fois, dans la minute.
    play_book integer,
    play_asked_at timestamp with time zone,
    -- La minuterie : le lapin s'arrête à la fin de chaque chapitre (l'endroit gardé : le début
    -- du suivant).
    stop_after_chapter boolean NOT NULL DEFAULT false
);
INSERT INTO nablibrivox_config (id) VALUES (1);
-- Le catalogue copié : les livres des langues gardées. `words` et `title_words` : les mots du
-- titre, des auteurs et des genres, sans accents ni majuscules (nabweb_settings::text), pour
-- chercher sans rien demander à LibriVox.
CREATE TABLE nablibrivox_book (
    id integer PRIMARY KEY CHECK (id > 0),
    title character varying(500) NOT NULL,
    authors character varying(500) NOT NULL,
    language character varying(40) NOT NULL,
    seconds integer NOT NULL CHECK (seconds >= 0),
    chapters integer NOT NULL CHECK (chapters >= 0),
    genres character varying(100)[] NOT NULL,
    -- La page du livre chez LibriVox : en https, ou vide.
    url character varying(500) NOT NULL CHECK (url ~ '^(https://.*)?$'),
    words text NOT NULL,
    title_words text NOT NULL,
    -- Le départ de la copie qui l'a écrit : une copie entière finie retire les livres qu'elle
    -- n'a pas vus (retirés de LibriVox, ou d'une langue qui n'est plus gardée).
    copied_at timestamp with time zone NOT NULL
);
CREATE INDEX nablibrivox_book_language ON nablibrivox_book (language);
-- La bibliothèque : les livres ajoutés depuis la page, gardés même s'ils quittent le
-- catalogue (copiés ici), avec l'endroit où chacun a été laissé.
CREATE TABLE nablibrivox_library (
    id integer PRIMARY KEY CHECK (id > 0),
    title character varying(500) NOT NULL,
    authors character varying(500) NOT NULL,
    language character varying(40) NOT NULL,
    seconds integer NOT NULL CHECK (seconds >= 0),
    url character varying(500) NOT NULL CHECK (url ~ '^(https://.*)?$'),
    added_at timestamp with time zone NOT NULL DEFAULT now(),
    -- Les chapitres : à récupérer (waiting), récupérés (ready), le livre n'est plus chez
    -- LibriVox (removed), réponse inutilisable (failed).
    status character varying(10) NOT NULL DEFAULT 'waiting'
        CHECK (status ~ '^(waiting|ready|removed|failed)$'),
    -- Les lecteurs, nommés par LibriVox (les crédits de la page).
    readers character varying(1000) NOT NULL DEFAULT '',
    -- Le chapitre où le livre a été laissé, et la seconde de ce chapitre où il reprend (nabd-rs
    -- dit où il a été arrêté) ; NULL : au début.
    chapter integer CHECK (chapter >= 1),
    chapter_seconds integer NOT NULL DEFAULT 0 CHECK (chapter_seconds >= 0),
    -- Le chapitre qui n'a pas pu être joué la dernière fois (son fichier injoignable) ; NULL :
    -- aucun.
    missing_chapter integer CHECK (missing_chapter >= 1),
    CHECK (chapter IS NOT NULL OR chapter_seconds = 0)
);
CREATE TABLE nablibrivox_chapter (
    book integer NOT NULL REFERENCES nablibrivox_library (id) ON DELETE CASCADE,
    number integer NOT NULL CHECK (number >= 1),
    title character varying(500) NOT NULL,
    seconds integer NOT NULL CHECK (seconds >= 0),
    -- Le MP3 du chapitre (archive.org) : http ou https, que nabd-rs lit par curl.
    url character varying(500) NOT NULL CHECK (url ~ '^https?://'),
    PRIMARY KEY (book, number)
);
