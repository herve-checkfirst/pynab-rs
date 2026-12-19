-- « Quel est ce morceau ? » (nouveau en 1.10.0, expérimental) : sur demande, le lapin écoute
-- 10 s, nabd-rs calcule la signature du son (jamais le son lui-même), nabz (src/song) la soumet
-- au service de reconnaissance de Shazam, dit la réponse et la garde ici. La ligne de nabweb-rs
-- (page Services, Jeux et surprises) l'active, lance une écoute et montre l'historique.
-- Retour à la 1.9.3 : elle ne lit ni n'écrit ces tables.
-- Les CHECK en expression régulière, comme dans 0005 et 0009 (nabzctl compare les pg_dump).
CREATE TABLE nabsongd_config (
    id integer PRIMARY KEY CHECK (id = 1),
    -- Désactivé par défaut : une empreinte du son part chez Shazam.
    enabled boolean NOT NULL DEFAULT false,
    -- Écrit par nabweb-rs : le bouton « Quel est ce morceau ? » de la ligne, l'heure de la
    -- demande ; nabz écoute une fois par demande, dans la minute.
    asked_at timestamp with time zone,
    -- Écrits par nabz : la demande de la ligne à laquelle il a répondu (son asked_at), et
    -- comment, pour que la ligne le dise.
    answered_at timestamp with time zone,
    outcome character varying(10) NOT NULL DEFAULT 'none'
        CHECK (outcome ~ '^(none|found|unknown|failed|limited|busy|microphone)$')
);
INSERT INTO nabsongd_config (id) VALUES (1);
-- Les morceaux reconnus, les plus récents d'abord dans la ligne ; nabz n'en garde que les 100
-- derniers. Pas de pochette : le navigateur la chargerait chez Apple, qui aurait l'adresse IP.
CREATE TABLE nabsongd_song (
    id serial PRIMARY KEY,
    heard_at timestamp with time zone NOT NULL DEFAULT now(),
    title character varying(200) NOT NULL,
    artist character varying(200) NOT NULL,
    -- La page du morceau chez Shazam : en https, ou vide.
    link character varying(500) NOT NULL DEFAULT '' CHECK (link ~ '^(https://.*)?$')
);
