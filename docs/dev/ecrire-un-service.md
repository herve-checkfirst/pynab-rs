[English](../en/dev/ecrire-un-service.md) · **Français**

# Écrire un service

Un service de nabz, de bout en bout, sur l'exemple réel le plus simple : le **Gourou**
(`nab8balld`, « Magic 8 Ball »). On maintient le bouton, on pose une question, on relâche : le
lapin répond au hasard. Sa carte dans l'interface n'a qu'un interrupteur. Les chemins sont ceux
du dossier `nabz-rs/`.

Un service, c'est quatre morceaux :

1. ses **réglages en base** (une table, créée par une migration) ;
2. son **code dans nabz**, qui lit ces réglages et parle à nabd-rs ;
3. sa **carte dans l'interface** (nabweb-rs), qui écrit ces réglages ;
4. ses **textes** en anglais et en français, ses **sons**, sa **documentation**, ses **tests**.

[Retour au sommaire](README.md)

## 1. Les réglages en base

Chaque service a sa table de réglages, `<service>_config`, d'une seule ligne (`id = 1`). Celle
du Gourou vient de Django (`nabweb-rs/migrations/0001_django.sql`) : une colonne `enabled`. Sa
valeur par défaut et sa ligne sont posées par `0007_settings.sql` :

```sql
ALTER TABLE nab8balld_config ALTER COLUMN enabled SET DEFAULT true;
INSERT INTO nab8balld_config (id) VALUES (1) ON CONFLICT (id) DO NOTHING;
```

Pour un **nouveau** service, une nouvelle migration :

- un fichier `nabweb-rs/migrations/000N_<nom>.sql`, au numéro suivant, avec ses tables, leurs
  valeurs par défaut, leurs bornes (`CHECK`) et la ligne de réglages. Modèle :
  `0005_presence.sql` (`nabpresenced_config`, `id integer PRIMARY KEY CHECK (id = 1)`, puis
  `INSERT INTO nabpresenced_config (id) VALUES (1);`) ;
- son entrée dans `MIGRATIONS`, dans `nabweb-rs/src/migrate.rs` ;
- pas de `BEGIN` ni de `COMMIT` dans le fichier : `migrate` passe tout dans une seule
  transaction (un test le vérifie) ;
- **une migration publiée ne change plus jamais**, et le schéma reste lisible par la version
  d'avant : le retour arrière d'une mise à jour ne défait pas les migrations ;
- `nabweb-rs/test-web.sh` connaît la liste des migrations (« Migrations applied: … ») et des
  tables propres à nabz : y ajouter les nouvelles.

`nabweb-rs migrate` applique les migrations (l'installation et la mise à jour le lancent) ;
`nabweb-rs migrate --check` dit ce qu'il ferait.

## 2. Le code dans nabz

Le Gourou est dans `src/services/interactive.rs`. Ce qu'il fait tient en trois parties :

- **Une machine à états pure**, `EightBall::handle(event, now)` : un événement de nabd-rs
  (bouton, commande vocale `nab8balld/8ball`, tag NFC de l'application `nab8balld`) donne une
  liste d'actions (paquets à envoyer, retour à l'écoute). Sans entrées-sorties : elle se teste
  seule.
- **La boucle**, `eightball(db, reload)` : sa propre connexion à nabd-rs
  (`on_own_connection`, pour le mode interactif), ses abonnements (`button` seulement si le
  service est activé, `asr/nab8balld`, `rfid/nab8balld`), la lecture de `enabled` dans
  `nab8balld_config`, et l'attente d'un événement, d'un délai ou d'un rechargement.
- **Le rechargement** : `reload` est un `watch::Receiver<()>`. Quand nabweb-rs enregistre la
  carte, il envoie SIGUSR1 à nabz, qui prévient tous les services ; le Gourou relit alors
  `enabled` et change ses abonnements.

Le service est démarré dans `start_services`, `src/main.rs` :

```rust
start("magic 8 ball", |s| {
    Box::pin(services::interactive::eightball(s.db, s.reload))
});
```

`services::supervise` le relance s'il échoue, sans toucher aux autres. Un service a sous la main
la base (`s.db`), la connexion principale à nabd-rs (`s.nabd`), l'état du lapin (`s.state`), le
rechargement (`s.reload`) et le socle Nostr (`s.nostr`, voir [Nostr dans nabz](../nostr.md)).
Le protocole de nabd-rs est décrit dans [PROTOCOL.md](../../PROTOCOL.md).

Si le service écrit des fichiers, son dossier va à trois endroits, comparés par un test :
`ReadWritePaths` de `nabz.service`, la création des dossiers à la fin de
`paquet/installer-paquet.sh`, et `WRITTEN_FOLDERS` de `nabzctl/src/archive.rs` (la sauvegarde).

## 3. La carte dans l'interface

Côté nabweb-rs, quatre fichiers :

| Fichier | Ce qu'il contient |
|---|---|
| `nabweb-rs/src/pages/eightball.rs` | `load` (lit la ligne, la crée si elle manque : `db::singleton`), `settings` (GET, la carte), `save` (POST : vérifie le formulaire, écrit, puis `app.privileged.reload("nab8balld")`, le SIGUSR1). |
| `nabweb-rs/templates/nab8balld/settings.html` | La carte : `<details class="service" id="nab8balld" data-card="/nab8balld/settings">`, l'interrupteur `data-bool data-autosave`, le jeton `csrfmiddlewaretoken`. |
| `nabweb-rs/src/app.rs` | Les routes : `.route("/nab8balld/settings", get(eightball::settings).post(eightball::save))`. |
| `nabweb-rs/src/services.rs` | Sa place dans les pages : `service("nab8balld", "Magic 8 Ball", Place::Services(Category::Fun), Some("Magic 8 Ball"))` (le dernier : son nom dans la page Tags NFC, s'il a des tags). |

Une valeur invalide est refusée sans rien écrire (400, comme `enabled: missing`). Le test
`places_of_the_cards` de `services.rs` liste les cartes de chaque page : y ajouter la nouvelle.

## 4. Les textes, les sons, la documentation

- **Les textes** sont écrits en anglais dans le gabarit, par `lang.t("…")` (`lang.t_html` s'ils
  contiennent du HTML ; un test le vérifie). Leur traduction française va dans
  `nabweb-rs/locale/nabweb-rs/fr_FR/LC_MESSAGES/nabweb-rs.po` :

  ```po
  msgid "Answers a question asked aloud"
  msgstr "Répond à une question posée à voix haute"
  ```

  `build.rs` l'embarque à la compilation. Un texte sans traduction s'affiche en anglais. Les
  catalogues venus de Django (`locale/<service>/…/django.po`) restent tels quels.
- **Les sons** vont dans `donnees/<service>/sounds/…` (une langue par dossier, `fr_FR/…`), les
  chorégraphies dans `donnees/<service>/choreographies/`. Un son ajouté après coup doit aussi
  être listé dans `paquet/sons-paquet.txt` : sinon un lapin déjà installé ne le reçoit jamais
  (la mise à jour ne pose pas l'archive des données). Les sons générés et leurs licences :
  [Les sons ajoutés](../sons.md).
- **La documentation** : une page `docs/<service>.md` et sa traduction `docs/en/<service>.md`,
  alignées, une ligne dans le tableau de [docs/README.md](../README.md), et les notes de version.

## 5. Les tests

| Quoi | Où, comment |
|---|---|
| La machine à états | `#[test]` dans le module, sans base : `ball.handle(voice("nab8balld/8ball"), now)` doit envoyer la réponse. |
| La carte | `TestApp::with_database` (`nabweb-rs/src/app.rs`) : GET de la carte, POST qui change `enabled`, POST sans le champ refusé (test `card` d'`eightball.rs`). |
| Ce qui demande PostgreSQL | Marqué `#[ignore = "needs PostgreSQL: test-web.sh"]` ; côté nabz, `postgres` dans son nom (c'est ainsi que `test-web.sh` les choisit). |
| Le schéma | `nabweb-rs/test-web.sh` : `migrate` sur une base vide et sur la base de référence d'un lapin pynab, sur PostgreSQL 17, 15 et 13. |

`cargo test --workspace` saute les tests marqués `#[ignore]` ; `docker compose run --rm tests`
([environnement Docker](environnement.md)) ou `nabweb-rs/test-web.sh` les lancent. Avant de
proposer le changement, la [batterie](batterie.md) complète.

## Pour finir

Essayer la carte dans l'[environnement Docker](environnement.md) (`docker compose up` dans
`nabz-rs/dev/`), puis sur un lapin : la carte s'enregistre, nabz relit ses réglages (`journalctl -u nabz` :
« reloading settings »), le service fait ce qu'il doit.
