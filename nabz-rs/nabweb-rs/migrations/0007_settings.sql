-- Les réglages de chaque service : une seule ligne (id = 1), créée ici. pynab la créait à la
-- première lecture ; sur une base neuve, nabz la trouvait absente (la météo s'arrêtait : « no
-- weather settings »). Les valeurs par défaut vivent en base, et seulement ici : celles des
-- modèles Django de pynab, ou de nabz pour ses propres services. La ligne se crée donc partout
-- avec `INSERT … (id) VALUES (1)`, ici comme dans les cartes de nabweb-rs (pages/*). Un lapin venu
-- de pynab a déjà ces lignes : ON CONFLICT n'y touche pas.
ALTER TABLE nabd_config ALTER COLUMN locale SET DEFAULT 'fr_FR';
ALTER TABLE nab8balld_config ALTER COLUMN enabled SET DEFAULT true;
ALTER TABLE nabairqualityd_config
    ALTER COLUMN index_airquality SET DEFAULT 'aqi',
    ALTER COLUMN visual_airquality SET DEFAULT 'always';
ALTER TABLE nabbirthdayd_config ALTER COLUMN times SET DEFAULT '09:00';
ALTER TABLE nabclockd_config
    ALTER COLUMN wakeup_hour SET DEFAULT 7, ALTER COLUMN wakeup_min SET DEFAULT 0,
    ALTER COLUMN sleep_hour SET DEFAULT 22, ALTER COLUMN sleep_min SET DEFAULT 0,
    ALTER COLUMN wakeup_hour_monday SET DEFAULT 7, ALTER COLUMN wakeup_min_monday SET DEFAULT 0,
    ALTER COLUMN sleep_hour_monday SET DEFAULT 22, ALTER COLUMN sleep_min_monday SET DEFAULT 0,
    ALTER COLUMN wakeup_hour_tuesday SET DEFAULT 7, ALTER COLUMN wakeup_min_tuesday SET DEFAULT 0,
    ALTER COLUMN sleep_hour_tuesday SET DEFAULT 22, ALTER COLUMN sleep_min_tuesday SET DEFAULT 0,
    ALTER COLUMN wakeup_hour_wednesday SET DEFAULT 7,
    ALTER COLUMN wakeup_min_wednesday SET DEFAULT 0,
    ALTER COLUMN sleep_hour_wednesday SET DEFAULT 22,
    ALTER COLUMN sleep_min_wednesday SET DEFAULT 0,
    ALTER COLUMN wakeup_hour_thursday SET DEFAULT 7,
    ALTER COLUMN wakeup_min_thursday SET DEFAULT 0,
    ALTER COLUMN sleep_hour_thursday SET DEFAULT 22,
    ALTER COLUMN sleep_min_thursday SET DEFAULT 0,
    ALTER COLUMN wakeup_hour_friday SET DEFAULT 7, ALTER COLUMN wakeup_min_friday SET DEFAULT 0,
    ALTER COLUMN sleep_hour_friday SET DEFAULT 22, ALTER COLUMN sleep_min_friday SET DEFAULT 0,
    ALTER COLUMN wakeup_hour_saturday SET DEFAULT 7,
    ALTER COLUMN wakeup_min_saturday SET DEFAULT 0,
    ALTER COLUMN sleep_hour_saturday SET DEFAULT 22,
    ALTER COLUMN sleep_min_saturday SET DEFAULT 0,
    ALTER COLUMN wakeup_hour_sunday SET DEFAULT 7, ALTER COLUMN wakeup_min_sunday SET DEFAULT 0,
    ALTER COLUMN sleep_hour_sunday SET DEFAULT 22, ALTER COLUMN sleep_min_sunday SET DEFAULT 0,
    ALTER COLUMN chime_hour SET DEFAULT true,
    ALTER COLUMN play_wakeup_sleep_sounds SET DEFAULT true,
    ALTER COLUMN settings_per_day SET DEFAULT false;
ALTER TABLE nabiftttd_config
    ALTER COLUMN ifttt_key SET DEFAULT '', ALTER COLUMN json_data_base SET DEFAULT '';
ALTER TABLE nabmastodond_config ALTER COLUMN instance SET DEFAULT '';
-- Service de nabz : les messages relevés chaque minute (5 avant la 1.5).
ALTER TABLE nabmessagesd_config
    ALTER COLUMN server_url SET DEFAULT '', ALTER COLUMN token SET DEFAULT '',
    ALTER COLUMN rabbit_name SET DEFAULT '', ALTER COLUMN poll_minutes SET DEFAULT 1,
    ALTER COLUMN last_error SET DEFAULT '';
ALTER TABLE nabradio_config
    ALTER COLUMN streaming_url SET DEFAULT '', ALTER COLUMN json_data_base SET DEFAULT '';
ALTER TABLE nabsurprised_config ALTER COLUMN surprise_frequency SET DEFAULT 30;
ALTER TABLE nabtaichid_config ALTER COLUMN taichi_frequency SET DEFAULT 30;
ALTER TABLE nabtelegramd_config
    ALTER COLUMN token SET DEFAULT '', ALTER COLUMN bot_username SET DEFAULT '',
    ALTER COLUMN pairing_code SET DEFAULT '';
ALTER TABLE nabweatherd_config
    ALTER COLUMN location SET DEFAULT '{"insee": "75056", "name": "Paris 14", "lat": 48.8331,
        "lon": 2.3264, "country": "FR", "admin": "Île-de-France", "admin2": "75",
        "postCode": "75014"}',
    ALTER COLUMN location_user_friendly SET DEFAULT 'Paris 14 - Île-de-France (75) - FR',
    ALTER COLUMN unit SET DEFAULT 1,
    ALTER COLUMN weather_animation_type SET DEFAULT 'weather_and_rain',
    ALTER COLUMN weather_frequency SET DEFAULT 0,
    ALTER COLUMN next_performance_weather_vocal_flag SET DEFAULT 0,
    ALTER COLUMN weather_playtime_hour SET DEFAULT 7,
    ALTER COLUMN weather_playtime_min SET DEFAULT 0;
ALTER TABLE nabwebhook_config
    ALTER COLUMN webhook_url SET DEFAULT '', ALTER COLUMN json_data_base SET DEFAULT '';
-- MQTT (0002), les podcasts (0004), l'accueil (0005) et la Garenne (0006) ont déjà leurs valeurs
-- par défaut ; les podcasts et la Garenne créent déjà leur ligne : toutes écrites ici pour que la
-- liste soit complète.
INSERT INTO nabd_config (id) VALUES (1) ON CONFLICT (id) DO NOTHING;
INSERT INTO nab8balld_config (id) VALUES (1) ON CONFLICT (id) DO NOTHING;
INSERT INTO nabairqualityd_config (id) VALUES (1) ON CONFLICT (id) DO NOTHING;
INSERT INTO nabbirthdayd_config (id) VALUES (1) ON CONFLICT (id) DO NOTHING;
INSERT INTO nabclockd_config (id) VALUES (1) ON CONFLICT (id) DO NOTHING;
INSERT INTO nabiftttd_config (id) VALUES (1) ON CONFLICT (id) DO NOTHING;
INSERT INTO nabmastodond_config (id) VALUES (1) ON CONFLICT (id) DO NOTHING;
INSERT INTO nabmessagesd_config (id) VALUES (1) ON CONFLICT (id) DO NOTHING;
INSERT INTO nabmqttd_config (id) VALUES (1) ON CONFLICT (id) DO NOTHING;
INSERT INTO nabpodcastd_config (id) VALUES (1) ON CONFLICT (id) DO NOTHING;
INSERT INTO nabpresenced_config (id) VALUES (1) ON CONFLICT (id) DO NOTHING;
INSERT INTO nabradio_config (id) VALUES (1) ON CONFLICT (id) DO NOTHING;
INSERT INTO nabsurprised_config (id) VALUES (1) ON CONFLICT (id) DO NOTHING;
INSERT INTO nabtaichid_config (id) VALUES (1) ON CONFLICT (id) DO NOTHING;
INSERT INTO nabtelegramd_config (id) VALUES (1) ON CONFLICT (id) DO NOTHING;
INSERT INTO nabweatherd_config (id) VALUES (1) ON CONFLICT (id) DO NOTHING;
INSERT INTO nabwebhook_config (id) VALUES (1) ON CONFLICT (id) DO NOTHING;
INSERT INTO nabwarrend_config (id) VALUES (1) ON CONFLICT (id) DO NOTHING;
