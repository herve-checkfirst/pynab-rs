-- Le dernier envoi des automatisations et le bouton « Envoyer un essai » (nouveau en 1.19), sur
-- la ligne Automatisations de la page Connexions : des colonnes de nabautomationsd_config, la
-- table de nabz de la migration 0019 (pas une table de Django).
-- test_asked_at : écrit par nabweb-rs, l'heure où le bouton a été pressé ; nabz envoie alors un
-- événement d'essai, une fois par demande, s'il lit la demande dans les 15 secondes.
-- Écrits par nabz après chaque envoi, essai compris : sent_at, l'heure du dernier envoi (NULL :
-- jamais) ; sent_outcome, ce qu'il est devenu (none : rien envoyé encore, received : reçu par
-- l'automatisation, refused : l'automatisation a répondu par une erreur, unreachable : l'adresse
-- ne répond pas, late : pas de réponse à temps) ; sent_status, le code HTTP de la réponse (NULL :
-- pas de réponse).
-- Écrits par nabz après un essai seulement, pour que la ligne dise ce qu'il est devenu, et non ce
-- qu'est devenu un événement envoyé entre-temps : test_answered_at, le test_asked_at de l'essai ;
-- test_outcome et test_status, comme sent_outcome et sent_status (NULL : pas encore d'essai).
-- Retour à la 1.18 : ses requêtes ne nomment pas ces colonnes.
-- Les CHECK en expression régulière, comme dans 0005 : un « IN » sur un varchar ne revient pas
-- identique d'un pg_dump restauré (nabzctl le compare).
ALTER TABLE nabautomationsd_config
    ADD COLUMN test_asked_at timestamp with time zone,
    ADD COLUMN test_answered_at timestamp with time zone,
    ADD COLUMN sent_at timestamp with time zone,
    ADD COLUMN sent_outcome character varying(11) NOT NULL DEFAULT 'none'
        CHECK (sent_outcome ~ '^(none|received|refused|unreachable|late)$'),
    ADD COLUMN sent_status integer CHECK (sent_status BETWEEN 100 AND 999),
    ADD COLUMN test_outcome character varying(11)
        CHECK (test_outcome ~ '^(received|refused|unreachable|late)$'),
    ADD COLUMN test_status integer CHECK (test_status BETWEEN 100 AND 999);
