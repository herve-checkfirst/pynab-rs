-- Les personnes autorisées à écrire au lapin (ligne Garenne), nouveau en 1.7 : le lapin leur
-- répond et elles le commandent (/aide, /oreilles…).
-- admin : la case « Peut redémarrer et éteindre le lapin » (/etat, /redemarrer, /eteindre),
-- décochée par défaut.
-- dm_format : la façon dont la personne écrit (NIP-17, ou NIP-04 comme Damus), apprise de son
-- dernier message ; le lapin lui répond de la même façon.
-- Retour à la 1.6 : ses requêtes ne nomment pas ces colonnes, et les valeurs par défaut
-- remplissent celles des personnes qu'elle ajoute.
-- Le CHECK en expression régulière, comme dans 0005 : un « IN » sur un varchar ne revient pas
-- identique d'un pg_dump restauré (nabzctl le compare).
ALTER TABLE nabwarrend_human
    ADD COLUMN admin boolean NOT NULL DEFAULT false,
    ADD COLUMN dm_format character varying(5) NOT NULL DEFAULT 'nip17'
        CHECK (dm_format ~ '^(nip17|nip04)$');
