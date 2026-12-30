-- L'annonce de l'heure (nouveau en 1.18) : l'heure seulement, l'enregistrement du Nabaztag
-- d'origine (nabclockd/<heure>/1.mp3), ou l'heure avec une petite phrase au hasard, comme pynab
-- (simple à false, par défaut). Choisie sur la carte Horloge de la page Lapin.
-- Une table à nabz, à une seule ligne (id = 1), comme ses autres réglages : les tables de pynab
-- (nabclockd_config) gardent le schéma de Django.
-- nabz la lit à chaque annonce et à « quelle heure est-il ? » ; sans la table (une base pas
-- encore migrée), il garde la petite phrase.
-- Retour à la 1.17 : elle ne lit ni n'écrit cette table.
CREATE TABLE nabclockd_chime (
    id integer PRIMARY KEY CHECK (id = 1),
    simple boolean NOT NULL DEFAULT false
);
INSERT INTO nabclockd_chime (id) VALUES (1);
