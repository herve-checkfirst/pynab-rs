-- Les radios (nouveau en 1.10.1, nabz #5) : une liste à elles, gérée par la ligne Radio de la page
-- Services (nabweb-rs), jouée depuis cette ligne, Telegram (/radio), la commande vocale « radio »
-- (la première de la liste) ou un tag NFC.
-- Un tag radio garde son adresse dans nabradio_config.json_data_base ({uid: adresse}), comme
-- avant : la ligne n'y écrit que des adresses de la liste, et retirer une radio efface son
-- adresse des tags qui la jouaient.
-- Retour à la 1.10.0 : elle ignore cette table et joue toujours les tags.
CREATE TABLE nabradio_station (
    id serial PRIMARY KEY,
    name character varying(60) NOT NULL UNIQUE,
    url character varying(500) NOT NULL UNIQUE
);
-- Les radios des tags existants, une par adresse, dans l'ordre des tags (octet par octet, comme
-- le tri de nabz : la commande vocale jouait le premier) ; leur nom, celui que donnait /radio : le
-- fichier du flux sans son extension (fip-midfi), sinon le site ; précédé du site pour un nom
-- générique (live, stream…) ou partagé ; numéroté s'il reste partagé.
-- Une adresse qui n'est pas en http(s), qui contient un blanc, ou de plus de 500 caractères, reste
-- sur son tag sans entrer dans la liste (le formulaire du tag la montre) ; un nom déjà pris aussi.
-- json_data_base est un objet JSON (ou vide), toujours écrit ainsi par nabweb-rs et pynab : s'il
-- ne l'était pas, la migration échouerait, et la mise à jour reviendrait à la version d'avant.
INSERT INTO nabradio_station (name, url)
WITH flux AS (
    SELECT btrim(e.value #>> '{}', E' \t\n\r') AS url, min(e.key COLLATE "C") AS premier_tag
    FROM nabradio_config c,
        jsonb_each(CASE WHEN btrim(c.json_data_base, E' \t\n\r') LIKE '{%'
            THEN c.json_data_base::jsonb ELSE '{}'::jsonb END) e
    WHERE c.id = 1 AND jsonb_typeof(e.value) = 'string'
        AND btrim(e.value #>> '{}', E' \t\n\r') ~* '^https?://[^[:space:][:cntrl:]]*$'
        AND char_length(btrim(e.value #>> '{}', E' \t\n\r')) <= 500
    GROUP BY 1
),
parties AS (
    SELECT url, premier_tag,
        lower(substring(url FROM '^[A-Za-z][A-Za-z0-9+.-]*://(?:[^/?#@]*@)?(?:www[.])?([^/?#:]+)'))
            AS site,
        regexp_replace(
            substring(url FROM '^[A-Za-z][A-Za-z0-9+.-]*://[^/?#]*/(?:[^?#]*/)?([^/?#]*)'),
            '[.][^.]*$', '') AS fichier
    FROM flux
),
nommes AS (
    SELECT url, premier_tag, site, COALESCE(NULLIF(fichier, ''), site, 'Radio') AS nom
    FROM parties
),
prefixes AS (
    SELECT url, premier_tag,
        CASE WHEN (count(*) OVER (PARTITION BY lower(nom)) > 1
                OR lower(nom) IN ('live', 'stream', 'listen', 'radio', 'play', 'index', 'direct',
                    'audio'))
            AND site IS NOT NULL AND site <> nom
        THEN site || ' / ' || nom ELSE nom END AS nom
    FROM nommes
),
numerotes AS (
    SELECT url, premier_tag, left(nom, 55) AS nom,
        row_number() OVER (PARTITION BY lower(left(nom, 55))
            ORDER BY premier_tag COLLATE "C") AS rang
    FROM prefixes
)
SELECT CASE WHEN rang = 1 THEN nom ELSE nom || ' ' || rang END, url
FROM numerotes
ORDER BY premier_tag COLLATE "C"
ON CONFLICT DO NOTHING;
