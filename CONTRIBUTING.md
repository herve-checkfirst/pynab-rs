[English](CONTRIBUTING.en.md) · **Français**

# Contribuer à nabz

Merci de vouloir aider les lapins. Cette page dit comment proposer un changement, ce qu'attend
une demande de fusion (pull request), et comment elle est relue. La documentation des
contributeurs est dans [docs/dev/](docs/dev/README.md).

## La règle du produit : « ma mère sait le faire ? »

Avant tout changement, une question : une personne qui ne connaît rien à l'informatique
saurait-elle s'en servir ?

- **Les fonctions de base marchent sans jargon et sans SSH** : flasher la carte, donner le
  Wi-Fi, régler les services dans l'interface, mettre à jour. Rien à taper dans un terminal,
  aucun mot technique dans l'interface quand un mot de tous les jours suffit.
- **La sécurité en plus se choisit après coup, en option** : un mot de passe, l'accès SSH, les
  applications installées depuis une adresse. Elle ne doit jamais empêcher un premier réglage.
- **Mais jamais de faille par défaut** : rien d'ouvert d'emblée qui donnerait le lapin à un
  inconnu (voir le [modèle de sécurité](docs/dev/securite.md)).

## Proposer un changement

1. **Un changement important se discute d'abord**, dans une issue : ce qu'il apporte au
   propriétaire du lapin, ce qu'il coûte (mémoire du Pi Zero, complexité).
2. **Une branche**, partie de `main`, et un commit par changement logique, chacun avec un message
   qui dit ce qui change et pourquoi.
3. **Les essais** : la [batterie](docs/dev/batterie.md) complète passe sur votre machine
   (`nabz-rs/batterie.sh`). Pour l'interface, l'[environnement Docker](docs/dev/environnement.md)
   (`docker compose up` dans `nabz-rs/dev/`) ; pour le reste,
   [travailler sans lapin](docs/dev/sans-lapin.md), puis, si c'est possible, un vrai lapin.
4. **La demande de fusion** dit ce qui change, comment c'est essayé, et ce qui ne l'a pas été
   (sur un vrai lapin, par exemple).

## Ce qu'attend une demande de fusion

- [ ] `cargo fmt` : le code est formaté (cargo se lance dans `nabz-rs/`).
- [ ] `cargo clippy -- -D warnings`, pour la machine et pour le lapin (ARMv6 :
      `./batterie.sh clippy-arm`) : aucun avertissement.
- [ ] Des **tests** pour ce qui change, cas limites compris ; les tests qui demandent PostgreSQL
      marqués `#[ignore]` (et, dans la crate `nabz` (`nabz-rs/src/`), `postgres` dans leur nom).
- [ ] La **batterie** complète passe (`nabz-rs/batterie.sh`).
- [ ] La **documentation** à jour, en français et en anglais, **alignées** : même contenu, mêmes
      sections (`docs/` et `docs/en/`, `*.md` et `*.en.md`).
- [ ] Les **textes de l'interface** en anglais dans le code, traduits en français
      (`nabz-rs/nabweb-rs/locale/nabweb-rs/fr_FR/LC_MESSAGES/nabweb-rs.po`).
- [ ] Une **migration** nouvelle pour tout changement du schéma, jamais une migration publiée
      modifiée ([Écrire un service](docs/dev/ecrire-un-service.md)).
- [ ] Les **scripts** propres pour `shellcheck` ; les images Docker et les dépendances
      **épinglées** (empreinte, commit, `Cargo.lock`).
- [ ] Aucun secret, aucune donnée personnelle : pas d'adresse IP réelle (exemples dans
      `192.0.2.0/24`), pas de nom de réseau, d'adresse MAC ni d'adresse e-mail ; des prénoms
      fictifs dans les exemples.

## Les langues

Le code, ses commentaires et ses journaux sont en anglais. La documentation est en français
(la référence) et en anglais. Les scripts et les unités systemd sont commentés en français. Les
noms des tests suivent la langue de ceux qui sont déjà dans le fichier.

## La relecture

Chaque demande de fusion est relue selon cette grille. Autant la passer soi-même avant.

| Axe | La question |
|---|---|
| **Simplicité** | Rien de plus que nécessaire ? Pas de cas `null`, de condition ou d'abstraction qui ne sert à rien, pas de code pour un besoin qui n'existe pas encore. |
| **Clarté** | Les noms disent ce qu'ils désignent ; les commentaires disent pourquoi, pas ce que le code dit déjà ; la documentation se lit sans connaître le code. |
| **Sécurité** | Les entrées venues de l'extérieur (réseau, fichiers, interface) vérifiées ; aucun secret dans le dépôt ni dans un journal ; le moins de droits possible ; dépendances épinglées. |
| **Cohérence** | Le même mot pour la même chose partout (code, interface, documentation, FR et EN), les mêmes structures que le code voisin, la documentation complète. |
| **Cas limites et tests** | Ce qui arrive quand c'est vide, trop grand, coupé au milieu, lancé deux fois, sans réseau ; un test pour chacun de ces cas qui compte. |
| **Rust** | Pas d'`unsafe` hors des crates `-sys` ; pas de panique sur une entrée ; la propriété et les types qui disent l'intention ; l'async sans blocage ; la compilation croisée ARMv6 (Pi Zero W) ; la mémoire (477 Mo pour tout le lapin). |

## Signaler une faille

Pas d'issue publique pour une faille : un signalement privé, par l'onglet **Security** du dépôt
sur GitHub (« Report a vulnerability »). Dites ce qui est touché, comment le reproduire, et sur
quelle version.

## La licence

nabz est sous licence GPL 3.0, comme pynab ([LICENSE](LICENSE)). Une contribution est publiée
sous la même licence.

## Les pages des contributeurs

- [Architecture](docs/dev/architecture.md)
- [Écrire un service](docs/dev/ecrire-un-service.md)
- [Modèle de sécurité](docs/dev/securite.md)
- [L'environnement Docker](docs/dev/environnement.md)
- [Travailler sans lapin](docs/dev/sans-lapin.md)
- [La batterie des essais](docs/dev/batterie.md)
- [Fabriquer et tester l'image](docs/dev/image.md)
- [Publier une version](docs/dev/publier.md)
- [Déployer à la main](docs/dev/deployer-a-la-main.md)
