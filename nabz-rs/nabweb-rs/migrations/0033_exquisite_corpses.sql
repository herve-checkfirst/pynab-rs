-- Les cadavres exquis (nouveau en 1.25) : des phrases drôles tirées au hasard (crate nabcadavre),
-- dites par le lapin à des moments tirés au hasard, quand il est réveillé, et écrites par
-- /cadavre. Quatre tables à nabz, aucune colonne ajoutée aux tables de pynab.
-- Retour à la 1.24 : elle ne lit ni n'écrit ces tables ; le lapin ne dit plus de cadavres exquis.
-- Les CHECK en expression régulière, comme dans 0005 et 0011 (nabzctl compare les pg_dump).
-- nabcadavred_config : la ligne de la page Services (Jeux et surprises), écrite par nabweb-rs.
CREATE TABLE nabcadavred_config (
    id integer PRIMARY KEY CHECK (id = 1),
    -- Éteint par défaut, comme les autres services qui parlent d'eux-mêmes.
    enabled boolean NOT NULL DEFAULT false,
    -- Combien de phrases par jour au plus, à des moments tirés au hasard : 0 (jamais : le bouton
    -- « En dire une maintenant » seul) à 3 (nabcadavre::MAX_FREQUENCY).
    frequency integer NOT NULL DEFAULT 1 CHECK (frequency >= 0 AND frequency <= 3),
    -- Les sortes de phrases cochées (Style::id de nabcadavre, Style::join), séparées par des
    -- virgules ; une au moins.
    styles character varying(40) NOT NULL DEFAULT 'classic,proverb,forecast,fact,ad'
        CHECK (styles ~ '^(classic|proverb|forecast|fact|ad)(,(classic|proverb|forecast|fact|ad))*$'),
    -- Écrits par nabz : le prochain moment tiré (NULL : aucun) ; le jour (heure du lapin) des
    -- dernières phrases dites à un moment tiré, et combien ce jour-là (frequency au plus).
    next_at timestamp with time zone,
    said_on date,
    said_count integer NOT NULL DEFAULT 0 CHECK (said_count >= 0),
    -- Écrit par nabweb-rs : le bouton « En dire une maintenant », l'heure de la demande ; nabz y
    -- répond une fois, dans la minute (answered_at : la demande à laquelle il a répondu ;
    -- outcome : comment, nabcadavre::Outcome ; said_text : la phrase dite, pour la carte).
    asked_at timestamp with time zone,
    answered_at timestamp with time zone,
    outcome character varying(10) CHECK (outcome ~ '^(said|unready|asleep)$'),
    said_text character varying(300)
);
INSERT INTO nabcadavred_config (id) VALUES (1);
-- Les prénoms de la famille et les noms des animaux, dits sans article ; écrits par nabweb-rs
-- (nabcadavre::MAX_NAMES au plus, de nabcadavre::MAX_NAME caractères chacun : valid_name le
-- vérifie avant).
CREATE TABLE nabcadavred_name (
    id serial PRIMARY KEY,
    name character varying(30) NOT NULL UNIQUE CHECK (name <> '')
);
-- Les phrases tirées d'avance, écrites par nabz, pour que leur voix soit prête (messages::prepare) :
-- assez pour le jour qui vient, et une pour « En dire une maintenant ». done_at : dite, ou écartée
-- (la langue, les sortes ou les prénoms ont changé, la ligne est éteinte) ; nabz l'efface une heure
-- après, et sa voix avec elle (nabcadavred_voice).
CREATE TABLE nabcadavred_phrase (
    id serial PRIMARY KEY,
    -- nabcadavre::MAX_TEXT caractères au plus.
    text character varying(300) NOT NULL UNIQUE,
    language character varying(2) NOT NULL CHECK (language ~ '^(fr|en)$'),
    style character varying(10) NOT NULL CHECK (style ~ '^(classic|proverb|forecast|fact|ad)$'),
    -- Le prénom qu'elle dit, s'il y en a un : elle est écartée s'il est retiré.
    name character varying(30),
    drawn_at timestamp with time zone NOT NULL DEFAULT now(),
    done_at timestamp with time zone
);
-- Les voix des phrases (nabvoices::key : 16 chiffres hexadécimaux), écrites par nabz : une voix
-- dont la phrase n'est plus en base (effacée, même à la main) est retirée du dossier des voix au
-- tour suivant, et encore pendant un jour (gone_at) : une voix que le lapin finissait de calculer
-- ne reste pas en cache.
CREATE TABLE nabcadavred_voice (
    key character varying(16) PRIMARY KEY CHECK (key ~ '^[0-9a-f]{16}$'),
    gone_at timestamp with time zone
);
