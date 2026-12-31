-- Les messages reçus retirés de la liste (nouveau en 1.19) : les boutons « Retirer » et « Tout
-- retirer » de la carte Messages ne suppriment plus la ligne de nabmessagesd_received, que nabz
-- lit pour ne jamais redire un message dont l'accusé de réception avait échoué ; ils la notent
-- ici. Une table à nabz : les tables de pynab (nabmessagesd_received) gardent le schéma de Django.
-- Écrite par nabweb-rs (la carte), lue par nabweb-rs (la carte n'en montre pas les messages) ;
-- nabz ne la lit pas. Une ligne supprimée de nabmessagesd_received emporte la sienne.
-- Retour à la 1.18 : elle ne lit ni n'écrit cette table ; sa carte montre de nouveau les
-- messages retirés (ses boutons les suppriment pour de bon).
CREATE TABLE nabmessagesd_removed (
    received_id integer PRIMARY KEY
        REFERENCES nabmessagesd_received (id) ON DELETE CASCADE
);
