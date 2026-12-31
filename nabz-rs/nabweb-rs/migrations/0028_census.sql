-- Le compte des lapins nabz (nouveau en 1.20) : si son propriétaire l'a accepté, une fois par
-- jour, à un instant tiré au hasard, nabz publie sur les deux premiers relais publics de
-- nabwarrend_relay un événement signé d'une clé du jour (dérivée de la clé du lapin et de la
-- date, jamais la même deux jours) qui dit sa version de nabz et sa carte, rien d'autre
-- (docs/envois.md).
-- La réponse du propriétaire, demandée une fois par l'interface (la page Lapin, puis la page
-- Système) : NULL tant qu'il n'a pas répondu, vrai (oui), faux (non). Le lapin n'envoie rien,
-- et n'ouvre aucune connexion pour cela, tant qu'elle n'est pas vraie.
-- Une table à nabz, à une seule ligne (id = 1), comme ses autres réglages : les tables de pynab
-- gardent le schéma de Django.
-- Écrite par nabweb-rs (pages Lapin et Système), lue par nabz (src/census.rs) juste avant
-- chaque envoi ; sans la table (une base pas encore migrée), nabz n'envoie rien.
-- Retour à la 1.19 : elle ne lit ni n'écrit cette table ; le lapin n'envoie plus de compte, et
-- la question n'est plus posée.
CREATE TABLE nabz_census (
    id integer PRIMARY KEY CHECK (id = 1),
    answer boolean
);
INSERT INTO nabz_census (id) VALUES (1);
