[English](en/interface-web.md) · **Français**

# L'interface web

L'interface web sert à régler le lapin depuis un navigateur : langue, services, tags NFC,
micro, chorégraphies, mise à jour. Elle reprend les pages et les cartes de pynab, réécrites en
Rust (`nabweb-rs`), avec quelques nouveautés : un mot de passe, la page Micro, la page
Chorégraphies, la page Mise à jour refaite, et les cartes des nouveaux services.

[Retour au sommaire](README.md)

## S'y rendre

Depuis un ordinateur ou un téléphone sur le même réseau que le lapin, ouvrez
`http://nabaztag.local/` (le nom d'hôte du lapin suivi de `.local`), ou son adresse IP, que
la box indique dans la liste des appareils.

L'interface démarre à la première requête et s'arrête d'elle-même après 15 minutes sans
visite, pour libérer la mémoire : la première page peut mettre un instant à s'afficher.

## Le mot de passe

C'est la grande nouveauté par rapport à pynab, dont l'interface était ouverte à tout le réseau.

### Le premier mot de passe

Sans mot de passe enregistré, aucune page n'est accessible : la page de connexion l'indique et
donne la commande à lancer. C'est voulu, pour que personne ne puisse choisir le premier mot de
passe depuis le réseau. En SSH sur le lapin, en root :

```sh
/opt/nabz/bin/nabweb-rs password
```

La commande demande le mot de passe deux fois, sans l'afficher. Il doit faire de 8 à 1024
caractères.

### Se connecter

La page « Connexion » demande le mot de passe. Une fois connecté, le navigateur le reste
30 jours. Après un mot de passe faux, la réponse attend une seconde, ce qui freine les essais
au hasard. Le bouton « Déconnexion » est en haut à droite.

### Changer le mot de passe

Sur l'accueil, carte **Langue et mot de passe** :

1. « Mot de passe actuel » : le mot de passe en usage ;
2. « Nouveau mot de passe » et « Confirmez le nouveau mot de passe » : deux fois le nouveau ;
3. **Enregistrer**.

Laissez ces champs vides pour garder le mot de passe : la même carte règle la langue, et le
navigateur remplit parfois tout seul le mot de passe actuel, qui est alors ignoré.

Les refus s'affichent dans la carte : « Le mot de passe actuel est faux. », « Le nouveau mot de
passe et sa confirmation diffèrent. », ou un mot de passe trop court ou trop long. Le
changement ferme toutes les sessions ouvertes, sur tous les appareils : la page de connexion
s'ouvre avec le message « Le mot de passe a été changé : connectez-vous avec le nouveau. »

### Mot de passe oublié

Relancez en root sur le lapin la commande du premier mot de passe,
`/opt/nabz/bin/nabweb-rs password` : elle remplace l'ancien.

## Les pages

| Page (menu) | Contenu |
|---|---|
| Accueil | La configuration générale du lapin : « Langue et mot de passe », Horloge (fuseau, coucher, réveil), et ses liens avec l'extérieur : Messages (inscription au serveur de messages), Telegram, MQTT et Home Assistant. |
| Services | Ce que fait le lapin, une carte par service : météo, qualité de l'air, tai chi, humeurs, boule magique, livres, IFTTT, podcasts, anniversaires, Mastodon (mariage de lapins), nabblockly, puis une carte par [application tierce](applications-tierces.md) installée (le Sudoku), et la carte **Installer depuis une adresse** (interdite par défaut). La radio et le webhook se règlent tag par tag, dans la page NFC. |
| NFC | Lire et écrire les tags NFC, ou les faire retenir par le lapin (voir [Tags NFC](tags-nfc.md)). |
| Chorégraphies | Composer une danse des LED et des oreilles, la voir dans la page et la jouer sur le lapin. |
| Information système | Le lapin, son système et son matériel ; la carte **SSH** (état du serveur SSH, **Activer SSH**, **Désactiver SSH**) ; tests des LED et des oreilles ; boutons **Redémarrer** et **Arrêter** ; le lien vers la page Micro. |
| Mise à jour | La version installée, la dernière publiée, et le bouton pour mettre à jour. |
| Aide | Les animations de la météo et de la qualité de l'air, les commandes vocales, éteindre et redémarrer le lapin, la couleur de la LED du bas, et les liens vers la documentation et le dépôt. |

Pages et cartes nouvelles ou refaites, chacune décrite à part :

- **Chorégraphies** : voir [Chorégraphies](choregraphies.md).
- **SSH** (page Information système) : l'état du serveur SSH du lapin (**Démarré** ou
  **Arrêté**, démarre ou non avec le lapin), à partir des unités que systemd charge :
  `dropbear.service` (sur le lapin, un script SysV, dont `systemctl is-enabled` dit s'il démarre
  avec le lapin), ou OpenSSH (`ssh.socket`, `ssh.service`) ; une unité masquée est laissée de
  côté. Les boutons **Activer SSH** (démarré, et au démarrage du lapin ; le mot de passe de
  l'interface est redemandé) et **Désactiver SSH** (arrêté, et plus au démarrage) passent par
  l'outil `nabweb-appli` (sudo) ; la carte montre la fin de son journal. Sans SSH, l'interface
  est le seul accès au lapin. Désactiver alors qu'une connexion SSH est ouverte (port 22)
  demande confirmation : elle reste peut-être ouverte, mais personne ne pourra se reconnecter
  avant de réactiver SSH ici.
- **Installer depuis une adresse** (page Services) : voir [Applications
  tierces](applications-tierces.md#installer-depuis-une-adresse).
- **Micro** : depuis « Information système », carte « Matériel », bouton **Vérifier et régler
  le micro** (affiché seulement si la carte son a une entrée). Voir [Micro](micro.md).
- **Mise à jour** : voir [Mises à jour](mise-a-jour.md). Un badge dans le menu signale une
  nouvelle version.
- **Carte Telegram** : voir [Telegram](telegram.md).
- **Carte Messages** : voir [Messages](messages.md). Des dix derniers messages reçus, la carte
  montre les trois plus récents ; les autres sont repliés sous « Messages plus anciens », qui
  s'ouvre d'un clic.
- **Carte Anniversaires** : voir [Anniversaires](anniversaires.md).
- **Carte Podcasts** : voir [Podcasts](podcasts.md).
- **Carte MQTT et Home Assistant** : voir [MQTT](mqtt.md).
- **Carte nabblockly** : voir ci-dessous.
- **Cartes des applications tierces** : voir ci-dessous.

## nabblockly

nabblockly est un jeu de programmation par blocs, comme Scratch : depuis un navigateur, on
assemble des blocs pour faire bouger les oreilles du lapin, le faire parler et allumer ses
LED. C'est une application à part (dans `/opt/nabz/donnees/nabblockly`), qui sert sa propre page sur
le port 8080 du lapin. Quand il tourne, il occupe environ 30 Mo de la mémoire du lapin, qui
n'en a que 477 Mo : c'est pourquoi **il est arrêté par défaut**, y compris au démarrage du lapin.

La carte **nabblockly**, sur la page Services, montre son état : **En marche** (le programme
tourne) ou
**Arrêté**, et s'il démarre ou non avec le lapin. Arrêté et sans démarrage avec le lapin est
l'état normal.

| Bouton | Effet |
|---|---|
| **Démarrer** | Lance nabblockly, qui démarrera aussi à chaque démarrage du lapin. Il peut mettre une minute à répondre. |
| **Arrêter** | L'arrête et ne le relance plus au démarrage du lapin : sa mémoire est libérée. |
| **Redémarrer** | Seulement s'il est en marche : le relance, par exemple s'il ne répond plus. |

Quand il est en marche, le lien **Ouvrir nabblockly** ouvre sa page dans un nouvel onglet, à la
même adresse que l'interface, port 8080 (par exemple `http://nabaztag.local:8080/`).

Si le lapin n'a pas nabblockly (une installation neuve peut ne pas l'avoir), la carte dit
« nabblockly n'est pas installé sur ce lapin » et n'a aucun bouton.

Quand le lapin ouvre son point d'accès Wi-Fi (voir [Wi-Fi](wifi.md)), nabz-wifi arrête
nabblockly ; il le relance une fois le lapin reconnecté, seulement s'il était démarré par la
carte (activé au démarrage).

## Les applications tierces

Chaque [application tierce](applications-tierces.md) installée (le [Sudoku](sudoku.md), livré
avec nabz) a sa carte sur la page Services, construite à partir de son manifeste : nom,
description et version, état, boutons **Démarrer** et **Arrêter**, et, quand elle est démarrée,
le lien **Ouvrir <nom>** (nouvel onglet). Son état se dit **Démarrée** ou **Arrêtée**, et non
« En marche » comme nabblockly : *Démarrée* veut dire que sa socket écoute, son programme ne
tournant que pendant qu'on s'en sert. Démarrer et arrêter passent par l'outil `nabweb-appli`
(sudo), qui vérifie le nom contre les applications installées.

## Les autres changements

Les cartes de pynab sont reprises telles quelles. Quelques comportements changent, tous dans le
sens de la prudence :

- une valeur invalide (une heure hors `HH:MM`, une langue hors de la liste, un champ manquant)
  est refusée sans rien enregistrer, au lieu d'une erreur ou d'un enregistrement faux ;
- l'enregistrement d'une carte ne réécrit plus les valeurs tenues par les services eux-mêmes
  (prochaine exécution, dernière relève…) ;
- dans la carte Météo, les noms de lieux avec une apostrophe ne cassent plus la recherche ;
- la liste des livres est triée.

Le détail est dans [nabz-rs/nabweb-rs/README.md](../nabz-rs/nabweb-rs/README.md), « Différences
voulues avec Django ».

## Sécurité, en bref

- Le mot de passe est conservé sous forme d'empreinte (Argon2id), jamais en clair, et ne
  passe jamais sur une ligne de commande ni dans un journal.
- Toute modification venue d'une autre origine que l'adresse du lapin est refusée (protection
  contre les requêtes intersites).
- L'interface tourne sous un utilisateur à elle, sans droits d'administration ; ses quelques
  actions privilégiées (volume, fuseau horaire, rechargement des services, mise à jour, mot de
  passe, démarrage et arrêt de nabblockly et des applications tierces) passent par des règles sudo
  limitées.
