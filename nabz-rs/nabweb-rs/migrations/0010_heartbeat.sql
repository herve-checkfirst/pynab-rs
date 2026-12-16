-- La couleur du battement de cœur du lapin (nouveau en 1.9.1) : la LED du bas qui pulse quand il
-- est au repos, choisie sur la page Lapin. Violet par défaut, comme le premier Nabaztag, de la
-- marque Violet (pynab pulsait en cyan) : nabclient::colours::DEFAULT_HEARTBEAT, la même valeur.
-- Une table à nabz, à une seule ligne (id = 1), comme ses autres réglages : les tables de pynab
-- (nabd_config) gardent le schéma de Django.
-- nabd-rs la lit au démarrage et à chaque config-update de nabd (slot « heartbeat ») ; sans la
-- table (une base pas encore migrée), il garde le violet.
-- Retour à la 1.9.0 : elle ne lit ni n'écrit cette table.
-- Le CHECK en expression régulière, comme dans 0005 et 0009 (nabzctl compare les pg_dump).
CREATE TABLE nabd_heartbeat (
    id integer PRIMARY KEY CHECK (id = 1),
    colour character varying(7) NOT NULL DEFAULT '#8000ff' CHECK (colour ~ '^#[0-9a-f]{6}$')
);
INSERT INTO nabd_heartbeat (id) VALUES (1);
