-- Le salut de la Journée du lapin une seule fois par jour, même après un redémarrage (nouveau en
-- 1.22) : le jour où le lapin a salué sa famille de la Garenne pour la dernière fois (NULL tant
-- qu'il ne l'a jamais saluée). Jusqu'ici gardé en mémoire, il était oublié par un redémarrage le
-- jour même, et la famille pouvait être saluée deux fois.
-- Une colonne de plus dans la table de nabz de la Journée (0027_rabbit_day) : les tables de pynab
-- ne changent pas. Écrite et lue par nabz (le service Anniversaires) seulement ; la carte
-- Anniversaires ne la lit pas, et sa remise à zéro l'efface avec la ligne.
-- Retour à la 1.21 : elle ne lit ni n'écrit cette colonne, et garde le jour du salut en mémoire,
-- comme avant.
ALTER TABLE nabbirthdayd_rabbit_day ADD COLUMN greeted date;
