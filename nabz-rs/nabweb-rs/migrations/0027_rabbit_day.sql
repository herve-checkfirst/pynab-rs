-- La Journée internationale du lapin (nouveau en 1.20) : le quatrième samedi de septembre, le
-- lapin la fête aux heures de chant des anniversaires (une danse aux couleurs de la carotte, une
-- phrase), garde une lueur orange et verte toute la journée, et salue sa famille de la Garenne.
-- Allumée par défaut ; éteinte, le lapin ne la fête pas et ne joue pas le salut de sa famille.
-- La phrase vide : celle de l'année (nabvoices::rabbit_day_phrase) ; sinon, le message dit à
-- sa place.
-- Une table à nabz, à une seule ligne (id = 1), comme ses autres réglages : les tables de pynab
-- (nabbirthdayd_config) gardent le schéma de Django.
-- Écrite par nabweb-rs (la carte Anniversaires), lue par nabz (le service Anniversaires, la
-- préparation des voix, la lueur, la Garenne) et par nabweb-rs ; sans la table (une base pas
-- encore migrée), nabz la fête avec la phrase de l'année.
-- Retour à la 1.19 : elle ne lit ni n'écrit cette table ; le lapin ne fête plus la Journée du
-- lapin, et jette le salut de sa famille sans le lire.
CREATE TABLE nabbirthdayd_rabbit_day (
    id integer PRIMARY KEY CHECK (id = 1),
    enabled boolean NOT NULL DEFAULT true,
    phrase character varying(200) NOT NULL DEFAULT ''
);
INSERT INTO nabbirthdayd_rabbit_day (id) VALUES (1);
