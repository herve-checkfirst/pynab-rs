-- Le journal à distance (nouveau en 1.19) : la commande /journal de l'aide à distance renvoie
-- par message privé les dernières erreurs du lapin (docs/garenne.md, « L'aide à distance »).
-- nabwarrend_help.action : un mot de plus, journal, écrit par nabz comme les autres actions,
-- montré par la ligne Garenne (« Dernières erreurs envoyées »). Le CHECK reste une expression
-- régulière, comme dans 0018.
-- Retour à la 1.18 : elle n'écrit jamais ce mot ; sa ligne Garenne montre une action journal
-- par son nom (« journal relancé »).
ALTER TABLE nabwarrend_help DROP CONSTRAINT nabwarrend_help_action_check;
ALTER TABLE nabwarrend_help ADD CONSTRAINT nabwarrend_help_action_check
    CHECK (action ~ '^(upgrade|nabz|nabd-rs|nabweb|nabz-bt|journal)$');
