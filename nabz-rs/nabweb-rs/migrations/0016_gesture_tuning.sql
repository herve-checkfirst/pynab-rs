-- La façon dont le lapin reconnaît les gestes (nouveau en 1.14) : la rubrique Gestes de la page
-- Lapin, une seule ligne (id = 1), comme nabd_climate. tilt et tap, la sensibilité aux
-- inclinaisons et aux tapotements : « low », « normal » (le réglage d'origine, les seuils mesurés)
-- ou « high » (nabclient::gestures::Sensitivity ; chaque niveau a ses seuils dans nabd-rs,
-- hw/accel.rs). swap_sides échange tilt_left et tilt_right, pour une carte montée autrement.
-- nabd-rs la lit au démarrage et à chaque config-update de nabd (slot « gesture_tuning ») ; sans
-- la table (une base pas encore migrée), il garde le réglage d'origine. Le niveau n'est pas figé
-- dans le CHECK, comme l'action de nabd_gesture : un niveau inconnu (écrit par une version plus
-- récente) vaut « normal ».
-- Retour à la 1.13 : elle ne lit ni n'écrit cette table.
CREATE TABLE nabd_gesture_tuning (
    id integer PRIMARY KEY CHECK (id = 1),
    tilt character varying(20) NOT NULL DEFAULT 'normal' CHECK (tilt ~ '^[a-z_]{1,20}$'),
    tap character varying(20) NOT NULL DEFAULT 'normal' CHECK (tap ~ '^[a-z_]{1,20}$'),
    swap_sides boolean NOT NULL DEFAULT false
);
INSERT INTO nabd_gesture_tuning (id) VALUES (1);
