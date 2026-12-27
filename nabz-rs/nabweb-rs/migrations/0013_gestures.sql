-- Les gestes de l'accéléromètre (nouveau en 1.12, nabz #8) : ce que fait chaque geste, choisi dans
-- la rubrique Gestes de la page Lapin (nabweb-rs). Une ligne par geste qui fait quelque chose ;
-- sans ligne, le geste ne fait rien : c'est le départ, voulu (aucune action par défaut).
-- nabd-rs la lit au démarrage et à chaque config-update de nabd (slot « gestures »), et fait
-- l'action quand le lapin est au repos : l'asr_event de la commande vocale du même mot.
-- Les noms : nabclient::gestures (GESTURES, ACTIONS). L'action n'est pas figée dans le CHECK :
-- une action de plus ne demande pas de migration ; un nom inconnu (écrit par une version plus
-- récente) est ignoré par nabd-rs et montré « Rien » par la page.
-- Retour à la 1.11 : elle ne lit ni n'écrit cette table.
-- Les CHECK en expression régulière, comme dans 0005 et 0009 (nabzctl compare les pg_dump).
CREATE TABLE nabd_gesture (
    gesture character varying(20) PRIMARY KEY
        CHECK (gesture ~ '^(tilt_left|tilt_right|tilt_forward|tilt_back|tap|double_tap)$'),
    action character varying(20) NOT NULL CHECK (action ~ '^[a-z_]{1,20}$')
);
