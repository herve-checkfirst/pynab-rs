-- Rien avant une ville (nouveau en 1.21) : un lapin neuf ne contacte ni Météo-France (la météo)
-- ni api.waqi.info (la qualité de l'air) tant que son propriétaire n'a pas choisi sa ville dans
-- la ligne Météo. La ville par défaut de 0007_settings (Paris 14) disparaît : la ligne des
-- réglages de la météo, créée sans elle, n'a pas de ville (location et location_user_friendly
-- NULL), ce que nabz lit comme « aucune ville choisie » (src/services/info/weather.rs), et les
-- cartes Météo et Qualité de l'air le disent.
-- Les colonnes de pynab ne changent pas : seule leur valeur par défaut s'en va, comme 0007_settings
-- l'avait posée. Une carte qui recrée la ligne (db::singleton) la crée donc sans ville.
-- La ligne créée à l'instant par 0007_settings, dans cette même transaction (une base neuve, ou
-- une base de pynab qui n'avait pas encore de ligne), perd la ville qu'elle vient de recevoir :
-- xmin, la transaction qui a écrit la ligne, est alors la transaction en cours. Une ligne qui
-- existait avant (un lapin déjà installé, une base restaurée puis migrée à part) garde sa ville,
-- Paris 14 comprise : une mise à jour ne fait perdre la météo à personne.
-- Invariant : aucune migration avant 0029 ne doit réécrire nabweatherd_config (UPDATE, ALTER qui
-- réécrit la table) dans la même transaction, sinon son xmin serait le nôtre et une vraie ville
-- serait effacée (pas_de_ville_par_defaut_de_la_1_21_postgres, dans migrate.rs, le vérifie).
-- Retour à la 1.20 : elle lit une ligne sans ville comme « aucun lieu choisi » (pas de météo, la
-- carte le dit) ; la qualité de l'air de la 1.20 demande alors celle de l'endroit que api.waqi.info
-- devine de l'adresse IP, jusqu'au choix d'une ville. Les lapins qui avaient une ville la gardent.
ALTER TABLE nabweatherd_config
    ALTER COLUMN location DROP DEFAULT,
    ALTER COLUMN location_user_friendly DROP DEFAULT;
UPDATE nabweatherd_config SET location = NULL, location_user_friendly = NULL
    WHERE id = 1 AND xmin = pg_current_xact_id()::xid;
