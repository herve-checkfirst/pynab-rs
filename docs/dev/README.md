[English](../en/dev/README.md) · **Français**

# Documentation des contributeurs

Pour qui veut modifier nabz, le relire ou en publier une version. La documentation des
propriétaires de lapins est dans [docs/](../README.md). Pour proposer un changement, commencer
par [Contribuer](../../CONTRIBUTING.md).

| Page | Pour |
|---|---|
| [Architecture](architecture.md) | Les programmes du lapin, qui parle à qui, où sont les données, qui tourne en root, les journaux. |
| [Écrire un service](ecrire-un-service.md) | Ajouter un service, pas à pas, sur l'exemple du Gourou (`nab8balld`) : base, nabz, carte, traductions, tests. |
| [Modèle de sécurité](securite.md) | Ce que nabz protège, comment, et ce qu'il laisse ouvert exprès. |
| [L'environnement Docker](environnement.md) | Compiler, tester avec PostgreSQL, ouvrir l'interface sans lapin (`nabz-rs/dev/compose.yaml`). |
| [Travailler sans lapin](sans-lapin.md) | Ce qui s'essaie sans lapin, avec quoi, et ce qui demande le vrai. |
| [La batterie des essais](batterie.md) | La batterie complète des essais (hors image complète, bascules, Garenne : voir la page), avant une demande de fusion (pull request) ou une version (`nabz-rs/batterie.sh`). |
| [Fabriquer et tester l'image](image.md) | L'image de carte SD, ses pièges, et ce qu'il faudra pour l'ARMv7. |
| [Publier une version](publier.md) | Pour les mainteneurs : numéro, notes, paquet, mise à jour, signature. |
| [Le temps de démarrage](demarrage.md) | Mesurer le démarrage du lapin, et ce qui l'a raccourci, version après version, avec les gains mesurés. |
| [Déployer à la main](deployer-a-la-main.md) | Poser nabz pièce par pièce sur un lapin, régler PostgreSQL. |
| [Les livres audio de LibriVox](livres-audio.md) | Note de conception (1.13) : chercher un livre, l'écouter avec un tag, reprendre là où on l'a refermé. |
| [L'enceinte Bluetooth](enceinte-bluetooth.md) | Conception (pas encore livrée) : le lapin comme enceinte d'un téléphone, les options, l'accueil, la sécurité, les décisions ; et [son essai sur un vrai lapin](essai-enceinte-bluetooth.md). |

Ailleurs dans le dépôt :

- [Compiler nabz](../compilation.md) : ARMv6, et ce qui serait possible au-delà ;
- [nabz-rs/README.md](../../nabz-rs/README.md) : les crates, les services, nabd-rs, nabzctl ;
- [nabz-rs/nabweb-rs/README.md](../../nabz-rs/nabweb-rs/README.md) : l'interface, le schéma de
  la base, les différences voulues avec Django ;
- [PROTOCOL.md](../../PROTOCOL.md) : le protocole de nabd ;
- [Les applications tierces](../applications-tierces.md) : le contrat des programmes ajoutés ;
- [nabz-rs/image/README.md](../../nabz-rs/image/README.md) : l'image de carte SD en détail.
