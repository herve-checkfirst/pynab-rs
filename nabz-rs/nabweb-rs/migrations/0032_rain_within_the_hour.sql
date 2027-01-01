-- La pluie dans l'heure annoncée (nouveau en 1.24). Dans la ligne Météo : l'annonce à voix haute
-- (éteinte par défaut) et son avance, 15, 30 ou 45 minutes avant la pluie (15 par défaut).
-- Pour chaque compte Telegram : l'alerte écrite, que chacun demande avec /pluie (non par
-- défaut). Écrits par la carte Météo et par le bot Telegram, lus par nabz (le service Météo).
-- Les premières colonnes que nabz ajoute à des tables de pynab (jusqu'ici, il créait les siennes) :
-- la 1.23 et la branche python les ignorent (leurs requêtes nomment leurs colonnes), et les
-- valeurs par défaut gardent valides les lignes qu'elles écrivent.
ALTER TABLE nabweatherd_config
    ADD COLUMN rain_aloud boolean NOT NULL DEFAULT false,
    ADD COLUMN rain_ahead integer NOT NULL DEFAULT 15,
    ADD CONSTRAINT nabweatherd_config_rain_ahead_check CHECK (rain_ahead IN (15, 30, 45));
ALTER TABLE nabtelegramd_account
    ADD COLUMN rain_alerts boolean NOT NULL DEFAULT false;
