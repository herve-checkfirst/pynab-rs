-- Les messages « dès que prêt » (nouveau en 1.23) : écrits dans la carte Messages pour ce lapin
-- seul quand il n'a pas de serveur de messages, ils sont dits dès que le lapin a fini de
-- calculer leur voix lui-même (quelques minutes), et non à une heure choisie. `at` garde alors
-- l'heure de l'écriture. Une colonne de plus dans la table de nabz des messages programmés
-- (0009_voices) : les tables de pynab ne changent pas. Écrits par la carte Messages (web
-- seulement), lus par nabz (les services des voix préparées et des messages programmés).
-- Retour à la 1.22 : elle ne lit pas cette colonne et prend ces messages pour des messages
-- programmés à l'heure de leur écriture, donc déjà passée. Ceux du jour encore en attente sont
-- dus pour elle : elle sonne le carillon une fois à leur place (elle ne cherche que la voix du
-- serveur, .mp3) ; ceux des jours passés sont supprimés.
ALTER TABLE nabmessagesd_scheduled
    ADD COLUMN as_ready boolean NOT NULL DEFAULT false,
    ADD CONSTRAINT nabmessagesd_scheduled_as_ready_web CHECK (NOT as_ready OR asked_by = 'web');
