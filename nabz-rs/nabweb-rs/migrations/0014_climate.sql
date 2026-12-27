-- La température et l'humidité de la pièce (nouveau en 1.12, nabz #9) : le capteur de la carte
-- (Si7020 ou Si7021), lu chaque minute par nabd-rs (hardware.climate de gestalt).
--
-- nabd_climate : les réglages de la rubrique Pièce de la page Lapin, une seule ligne (id = 1),
-- comme nabd_heartbeat. temperature_offset et humidity_offset corrigent la carte (°C, points
-- d'humidité) : NULL, le réglage d'origine (nabclient::climate::DEFAULT_TEMPERATURE_OFFSET et
-- DEFAULT_HUMIDITY_OFFSET) ; corrected_at, quand ils ont été corrigés (NULL : jamais). nabd-rs
-- lit les deux décalages au démarrage et à chaque config-update de nabd (slot « climate ») ;
-- sans la table (une base pas encore migrée), il garde le réglage d'origine. nabz les lit chaque
-- minute avec les alertes (trop sec, trop humide), éteintes au départ. Les bornes sont celles de
-- nabclient::climate.
--
-- nabd_climate_reading : l'historique, une ligne par minute, 8 jours (nabz efface les plus
-- anciennes). Les valeurs brutes de la carte : une nouvelle correction corrige aussi le passé.
-- soc_temperature, celle du processeur, pour vérifier plus tard que la correction tient pendant
-- une longue écoute. nabzctl backup n'en sauvegarde pas les données.
--
-- Retour à la 1.11 : elle ne lit ni n'écrit ces tables.
CREATE TABLE nabd_climate (
    id integer PRIMARY KEY CHECK (id = 1),
    temperature_offset real CHECK (temperature_offset BETWEEN -25 AND 5),
    humidity_offset real CHECK (humidity_offset BETWEEN -30 AND 30),
    corrected_at timestamp with time zone,
    alerts boolean NOT NULL DEFAULT false,
    too_dry smallint NOT NULL DEFAULT 30 CHECK (too_dry BETWEEN 10 AND 60),
    too_humid smallint NOT NULL DEFAULT 70 CHECK (too_humid BETWEEN 40 AND 90),
    CHECK (too_dry + 10 <= too_humid)
);
INSERT INTO nabd_climate (id) VALUES (1);
CREATE TABLE nabd_climate_reading (
    at timestamp with time zone PRIMARY KEY,
    board_temperature real NOT NULL,
    board_humidity real NOT NULL,
    soc_temperature real
);
