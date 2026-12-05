-- MQTT et Home Assistant (carte MQTT de nabweb-rs, lue par nabz, src/mqtt) : une seule ligne,
-- id = 1, créée avec ses valeurs par défaut à la première lecture. Propre à nabz (pas de
-- modèle Django).
CREATE TABLE nabmqttd_config (
    id integer PRIMARY KEY CHECK (id = 1),
    enabled boolean NOT NULL DEFAULT false,
    host character varying(253) NOT NULL DEFAULT '',
    port integer NOT NULL DEFAULT 8883 CHECK (port BETWEEN 1 AND 65535),
    tls boolean NOT NULL DEFAULT true,
    ca text NOT NULL DEFAULT '',
    username character varying(128) NOT NULL DEFAULT '',
    password character varying(256) NOT NULL DEFAULT '',
    base_topic character varying(128) NOT NULL DEFAULT '',
    discovery boolean NOT NULL DEFAULT true,
    discovery_prefix character varying(64) NOT NULL DEFAULT 'homeassistant',
    -- La commande « reboot » : refusée sauf si la carte l'autorise.
    allow_reboot boolean NOT NULL DEFAULT false
);
