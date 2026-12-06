-- Signets des livres interactifs (pynab #121) : où chaque livre a été laissé, par livre et par
-- voix (nabz, src/services/interactive.rs) ; le chapitre en cours, retiré à la fin du livre.
CREATE TABLE nabbookd_bookmark (
    isbn character varying(13) NOT NULL,
    voice character varying(64) NOT NULL,
    chapter integer NOT NULL CHECK (chapter >= 1),
    updated_at timestamp with time zone NOT NULL,
    PRIMARY KEY (isbn, voice)
);
