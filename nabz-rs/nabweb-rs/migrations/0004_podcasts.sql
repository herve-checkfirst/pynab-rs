-- Podcasts (pynab #22) : la carte Podcasts (nabweb-rs) abonne le lapin à des flux RSS ; nabz
-- (src/podcasts) télécharge le dernier épisode de chacun et note s'il a été écouté.
CREATE TABLE nabpodcastd_config (
    id integer PRIMARY KEY CHECK (id = 1),
    -- Les LED signalent un épisode pas encore écouté.
    announce boolean NOT NULL DEFAULT true
);
-- Sa seule ligne, créée ici (table nouvelle, sans l'habitude de Django de la créer à la
-- première lecture) : nabz et la carte la lisent sans avoir à la créer.
INSERT INTO nabpodcastd_config (id) VALUES (1);
CREATE TABLE nabpodcastd_feed (
    id serial PRIMARY KEY,
    name character varying(60) NOT NULL UNIQUE,
    url character varying(500) NOT NULL UNIQUE,
    episode_guid character varying(500) NOT NULL DEFAULT '',
    episode_title character varying(300) NOT NULL DEFAULT '',
    -- Le fichier de l'épisode téléchargé (`<id>.<extension>` : mp3, m4a, aac, ogg ou flac),
    -- vide avant le premier.
    episode_file character varying(100) NOT NULL DEFAULT '',
    listened boolean NOT NULL DEFAULT true,
    checked_at timestamp with time zone,
    -- Le code du problème de la dernière consultation (nabz, Problem::code), traduit par la
    -- carte ; vide sans problème.
    error character varying(300) NOT NULL DEFAULT ''
);
