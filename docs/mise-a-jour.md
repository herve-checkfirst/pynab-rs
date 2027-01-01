[English](en/mise-a-jour.md) · **Français**

# Les mises à jour

La section **Mise à jour** de la page **Système** de l'interface web installe la dernière
version publiée de nabz. Elle remplace la page de pynab, qui mettait à jour des dépôts git sur
le lapin : il n'y a plus ni git ni Python sur le lapin, seulement des versions publiées, signées
et vérifiées.

[Retour au sommaire](README.md)

## La mise à jour dans l'interface

Page **Système**, section **Mise à jour** (l'ancienne adresse `/upgrade/` y mène). Elle
affiche :

- la « Version installée » ;
- la dernière version publiée (« La version … est disponible »), ou « À jour » ;
- la date de la dernière vérification ;
- le « Journal de la dernière mise à jour », s'il y en a eu une.

La dernière version publiée est vérifiée au plus une fois par jour (toutes les dix minutes après
une erreur). **Vérifier maintenant** redemande tout de suite. Sans accès à Internet, la page le
dit : « Les versions publiées ne peuvent pas être lues. Pas de connexion à internet ? »

Dans le menu, une pastille sur « Système » signale une nouvelle version (son numéro), sur toutes
les pages. La date de vérification dit « à l'instant » dans la première minute.

**Pendant l'installation d'un lapin neuf** (l'image de carte SD, tant que DietPi s'installe),
rien n'est vérifié ni proposé : les boutons sont grisés, la page dit « Les mises à jour seront
possibles quand le lapin aura fini son installation. »

## Mettre à jour

1. Cliquez sur **Mettre à jour** (le bouton n'apparaît que si une version plus récente est
   publiée), puis confirmez.
2. La fenêtre « Mise à jour en cours » montre l'étape en cours, sur sept, dans la langue de
   l'interface :
   1. « Recherche de la dernière version » ;
   2. « Téléchargement de la nouvelle version » ;
   3. « Vérification de la nouvelle version » (sa signature, ses sommes, et qu'elle reconnaît la
      base de données) ;
   4. « Sauvegarde de la version actuelle » ;
   5. « Installation de la nouvelle version » ;
   6. « Redémarrage des programmes du lapin » ;
   7. « Presque fini : le lapin reconstruit ses pilotes (son, oreilles, lecteur de tags). Cela
      peut prendre jusqu'à 30 minutes : ne le débranchez pas. » La nouvelle version est déjà en
      place. Sous Debian 13 (l'image), si les pilotes de la carte changent, le lapin les
      recompile pour le prochain démarrage ; sinon, l'étape passe en un instant.

   Si la nouvelle version a besoin d'un paquet du système en plus (espeak-ng pour la 1.23.0,
   dès la mise à jour depuis la 1.22), le lapin l'installe juste après la fin de la mise à jour,
   sans la faire attendre : quelques minutes, une seule fois. S'il n'y arrive pas (pas
   d'Internet), la mise à jour reste faite, et il réessaie tout seul plus tard, avec Internet.

   Si l'installation échoue, la fenêtre dit « Retour à la version précédente » le temps de
   remettre l'ancienne (voir [Le retour arrière automatique](#le-retour-arrière-automatique)).
3. Pendant le redémarrage, la page affiche « Redémarrage du serveur web », puis se recharge
   d'elle-même : « Mise à jour terminée, rechargement de la page ».

Comptez quelques minutes. Le lapin reste branché pendant ce temps ; si le courant est coupé,
voir [Reprise après une coupure](#reprise-après-une-coupure).

La mise à jour remplace les programmes, l'interface, le modèle des commandes vocales, nabz-wifi et
nabz-bt (le Bluetooth de l'[accueil au retour à la maison](accueil.md) : elle ne l'active
jamais, voir la préparation du Bluetooth). Elle ne touche ni aux réglages (gardés dans la
base), ni aux chorégraphies, ni aux sons déjà sur le lapin, sauf les quelques sons ajoutés depuis
l'installation (par exemple les sons d'erreur de la météo, voir [Les sons ajoutés](sons.md)).
Seule exception : la mise à jour qui suit la 0.1.3 déménage les données de `/opt/pynab` dans
`/opt/nabz/donnees` (voir [plus bas](#le-déménagement-des-données)).

Les [applications tierces](applications-tierces.md) livrées avec nabz (le Sudoku) sont posées
ou mises à jour sans être démarrées : une application arrêtée le reste, une application démarrée
voit son programme relancé sur la nouvelle version.

## La mise à jour du système du lapin

Sous Debian 13 Trixie (l'image de carte SD, depuis la 1.10.0), le noyau du Raspberry Pi ne se
met plus à jour tout seul : ses pilotes (son, oreilles, lecteur de tags) se compilent pour un
noyau précis, et un noyau d'une série qu'ils ne connaissent pas laisserait le lapin muet. Le
reste du système (apt, DietPi) se met à jour comme avant.

La section **Mise à jour** de la page **Système** le dit, sous la mise à jour de nabz :

- rien, quand le système est à jour (et sur un lapin sous Raspbian 11, qui n'est pas concerné) ;
- « Mise à jour du système du lapin disponible », avec le bouton **Mise à jour du système du
  lapin**, pour un correctif d'une série que cette version de nabz connaît ;
- « Mise à jour du système du lapin : en attente d'une prochaine version de nabz. », sans
  bouton, pour une nouvelle série : c'est une version de nabz qui l'ouvrira, une fois ses
  pilotes vérifiés ;
- « Mise à jour du système du lapin installée : redémarrez le lapin pour terminer. », avec
  **Redémarrer maintenant**.

La disponibilité vient des listes d'apt, que DietPi rafraîchit chaque jour : la page ne
télécharge rien.

**Mettre à jour le système.** Cliquez sur **Mise à jour du système du lapin**, confirmez, et
comptez 10 à 15 minutes sur un Pi Zero W. La fenêtre « Mise à jour du système du lapin en
cours » montre l'étape, sur six :

1. « Recherche de la mise à jour » ;
2. « Téléchargement de la mise à jour » (tout est téléchargé d'abord) ;
3. « Préparation des pilotes » ;
4. « Vérification des pilotes (son, oreilles, lecteur de tags) avec le nouveau système. Cela
   prend 10 à 15 minutes : ne débranchez pas le lapin. » Les pilotes sont compilés pour le
   nouveau noyau **avant** de l'installer ;
5. « Installation de la mise à jour » ;
6. « Mise à jour installée : elle servira au prochain redémarrage du lapin ».

La page se recharge et propose **Redémarrer maintenant** : le nouveau noyau sert au démarrage
suivant.

**Si les pilotes ne compilent pas**, rien n'est installé : la fenêtre dit « Pas possible pour
l'instant : le lapin revient comme avant », et la page « Pas possible pour l'instant : les
pilotes du lapin (son, oreilles, lecteur de tags) ne sont pas prêts pour cette mise à jour de
son système. Le lapin reste tel quel, rien n'a changé. Une prochaine version de nabz la
permettra. » Le bouton n'est plus proposé pour ce noyau ; il revient pour le correctif suivant.

Les autres échecs se disent aussi en clair, avec **Réessayer** : le téléchargement a échoué
(vérifiez la box), apt était déjà occupé par une autre installation (réessayez dans quelques
minutes), ou la mise à jour a été coupée.

**Une à la fois.** La mise à jour du système et celle de nabz ne tournent jamais ensemble, ni
pendant une restauration ou le téléchargement d'une sauvegarde : la page refuse et dit pourquoi.

**Coupure de courant.** Une coupure pendant les étapes 3 ou 4 est défaite au démarrage suivant
(le lapin revient comme avant, la page le dit) ; pendant l'étape 5, l'installation est finie au
démarrage, sans réseau (tout était téléchargé). Si ce n'est pas encore possible, la page dit
« La mise à jour du système du lapin n'est pas finie : redémarrez le lapin, elle se finira
d'elle-même. »

**En ligne de commande**, en SSH :

```sh
/opt/nabz/bin/nabz-systeme verifier    # état (sans root) : etat=a-jour, disponible, attente, redemarrer ou absent
/opt/nabz/bin/nabz-systeme installer   # la mise à jour (en root)
```

Le journal est dans `/var/lib/nabz/nabz-systeme.log`. Le blocage est un `apt-mark hold` des
métapaquets du noyau (`linux-image-rpi-v6` et `linux-headers-rpi-v6` sur un Pi Zero W,
`-rpi-v7` sur un Zero 2 W) : `apt-mark showhold` les montre. Ne le levez pas à la main.

## Des versions signées

Chaque version publiée est signée par son auteur, sur son propre ordinateur. Le lapin vérifie
cette signature avec la clé publique **déjà installée** chez lui, jamais avec celle de
l'archive téléchargée : une archive modifiée en route, ou publiée par quelqu'un d'autre, est
refusée avant d'être déballée.

Le lapin vérifie ensuite :

- la somme de contrôle de l'archive, puis celle de chaque fichier qu'elle contient ;
- que l'archive ne contient rien qui puisse écrire ailleurs que prévu (lien, chemin absolu,
  `..`) ;
- que la version annoncée est bien celle de l'archive.

Les adresses de téléchargement sont toujours en HTTPS.

## Le retour arrière automatique

Avant d'installer, le lapin garde une copie de la version en place (les deux dernières copies
sont conservées, dans `/var/backups/`). Après l'installation, il redémarre ses services et les
surveille pendant 20 secondes : chaque service doit rester actif sans redémarrer en boucle, et
l'interface web doit répondre (sa page de connexion, ouverte même quand un mot de passe protège
l'interface).

Si quelque chose ne va pas, le lapin **revient tout seul** à la version d'avant. La page le dit
en clair (le détail reste dans le journal, « Échec à l'étape n : … ») :

- après un refus aux contrôles (étape 3 et 4) : « La mise à jour vers la version 1.24.0 n'a pas
  pu se faire : le lapin est resté en version 1.4.0, rien n'est perdu. » ;
- après l'installation défaite : « … le lapin est revenu à la version 1.4.0, rien n'est
  perdu. » ;
- si le retour lui-même n'a pas pu finir : « … et le retour à la version 1.4.0 n'est pas fini :
  il se fera tout seul au prochain démarrage du lapin. »

Cette version n'est plus annoncée comme nouvelle (pas de pastille) ; le bouton devient
**Réessayer**. Une mise à jour réussie, une version plus récente publiée, ou cette version
installée autrement (à la main) efface ce message.

Sans Internet (étapes 1 et 2 : la box éteinte, un téléchargement coupé), rien n'est noté : la
page dit « Le lapin n'arrive pas à joindre Internet : vérifiez que la box est allumée et
connectée, puis réessayez. », et la version reste annoncée.

Avant même d'installer, le lapin demande à la nouvelle version si elle reconnaît sa base de
données (`nabweb-rs migrate --check`, sans rien changer) : voir [Base refusée](#base-refusée).
Si ce contrôle n'a pas pu se faire (la base injoignable pour l'instant), rien n'est installé ni
noté : la page dit « La mise à jour n'a pas pu se faire. Réessayez plus tard ; le journal de la
dernière mise à jour, sur cette page, dit pourquoi. »

### Base refusée

« La version 1.24.0 ne reconnaît pas la base de données de ce lapin : rien n'a été installé, le
lapin est resté en version 1.4.0. » La base de ce lapin a des migrations que la nouvelle version
ne connaît pas (le même numéro pour une autre) : c'est le cas d'un lapin passé par une version
d'essai. Rien n'est perdu, le lapin continue avec sa version. Réessayer ne changera rien :
signalez-le sur le dépôt (page « Issues »), avec le journal de la mise à jour (page Système,
section Mise à jour).

Le schéma de la base de données, lui, reste à jour : chaque version garde un schéma que la
précédente sait lire.

Le dossier des données (`/opt/nabz/donnees` : sons, chorégraphies, tags retenus, épisodes des
podcasts) n'est ni copié dans la sauvegarde ni touché par le retour arrière : seuls les sons
ajoutés par la version défaite en sont retirés. Une exception, une seule fois : le
[déménagement des données](#le-déménagement-des-données), dont la 0.1.3 copie les données et
qu'elle défait en cas d'échec.

## Le déménagement des données

Jusqu'à la 0.1.3, les données du lapin étaient dans `/opt/pynab`, mêlées au code Python de
pynab. La mise à jour qui suit la 0.1.3 les déménage dans `/opt/nabz/donnees`, une fois pour
toutes, au début de l'installation (étape 5) : les sons et chorégraphies de chaque service, les
chorégraphies enregistrées, les tags retenus, les épisodes des podcasts, et NabBlockly (dont
l'unité est surchargée pour le nouveau chemin). Rien ne change à l'usage : les mêmes sons, les
mêmes chorégraphies, les mêmes réglages.

- Chaque dossier est **déplacé**, pas copié (même carte SD : un simple renommage), avec ses
  droits. Les sons et chorégraphies des services passent à root, comme sur un lapin neuf ;
  les dossiers de nabz et nabweb (messages reçus, vœux, épisodes, chorégraphies enregistrées,
  tags retenus) et NabBlockly gardent leur propriétaire. Le code Python reste dans
  `/opt/pynab`, jusqu'au [retrait de Python](installation.md#retirer-python).
- Avant de rien changer, l'installation vérifie que chaque destination est libre, que
  `/opt/pynab` et `/opt/nabz` sont sur le même système de fichiers et que personne d'autre que
  root et le propriétaire de `/opt/pynab` (dietpi) ne peut modifier les dossiers à déménager
  (ceux de nabz et nabweb exceptés), NabBlockly compris. Un refus arrête la mise à jour sans
  rien changer, et le journal dit pourquoi ; avant, `find /opt/pynab/nab*/sounds
  /opt/pynab/nab*/choreographies /opt/pynab/nabblockly -type d -perm /022` doit être vide.
- Pendant le déménagement, nabz et l'interface web sont arrêtés (la page Système ne
  répond plus quelques secondes), NabBlockly aussi s'il tournait. L'interface repart à la fin
  de l'installation, nabz à l'étape 6, NabBlockly une fois la mise à jour finie, réussie ou
  revenue en arrière : il part alors du bon dossier.
- Le journal signale, sans échouer, un lien qui ne mène plus nulle part dans
  `/opt/nabz/donnees`, un lien laissé à la place d'un dossier de données (jamais déménagé : à
  ranger à la main), et `/opt/pynab` encore écrit dans NabBlockly ou dans son unité.

### La sauvegarde de la 0.1.3, et la place qu'elle demande

C'est la version d'avant (0.1.3 ou antérieure) qui fait la sauvegarde et, si besoin, le retour
arrière : sa sauvegarde **copie** les données à déménager, et son retour arrière (qui vide
`/opt/nabz`) les remet dans `/opt/pynab` depuis cette copie. Il faut donc de la place libre dans
`/var/backups` : la taille de ces données et de `/opt/nabz`, plus 64 Mio de marge, souvent
300 Mo ou plus. Pour mesurer avant de lancer la mise à jour :

```sh
du -shc /opt/pynab/nab*/sounds /opt/pynab/nab*/choreographies /opt/pynab/nab*/etat \
  /opt/pynab/nabblockly /opt/nabz 2>/dev/null | tail -n 1
df -h /var/backups
```

S'il manque de la place, la mise à jour s'arrête à l'étape 4 sans rien changer (« place
insuffisante dans /var/backups… » dans le journal) : faire de la place, puis la relancer. La
copie reste dans `/var/backups/nabz-0.1.3` (le nom porte la version d'avant) : elle part avec la
rotation des sauvegardes (deux gardées, donc après deux autres mises à jour), ou à la main une
fois la nouvelle version validée (`rm -rf /var/backups/nabz-0.1.3`).

### Si la mise à jour échoue

- **Une destination déjà prise** (« déménagement refusé : /opt/nabz/donnees/… existe déjà ») :
  rien n'a bougé. Comparer les deux dossiers (`diff -r /opt/pynab/X /opt/nabz/donnees/X`),
  garder le bon à l'ancien endroit, ranger l'autre hors de `/opt/nabz/donnees` (par exemple
  dans `/root`), puis relancer la mise à jour.
- **« pas sur le même système de fichiers »** : `/opt/nabz` est sur un autre disque ou une autre
  partition que `/opt/pynab` (un montage fait à la main). Le déménagement n'y copie jamais rien
  (une copie interrompue serait dangereuse) : remettre `/opt/nabz` sur la même partition, puis
  relancer.
- **Un autre échec** (services qui ne repartent pas…) : le lapin revient tout seul à la 0.1.3,
  données comprises. Pendant ce retour, le journal dit « chemin hors des dossiers de nabz, non
  retiré » pour chaque dossier de données : c'est attendu (ils sont remis depuis la copie).
  NabBlockly, s'il tournait, repart ensuite de son ancien dossier.

**Ce qui peut être perdu** : ce qui est écrit dans les données entre la fin de l'installation et
la fin du contrôle des services (étape 6, une trentaine de secondes : un épisode de podcast
téléchargé, une chorégraphie enregistrée, un tag retenu), si la mise à jour échoue à ce
moment-là : le retour arrière de la 0.1.3 remet la copie faite à l'étape 4. Avant, la fenêtre
se réduit aux quelques secondes entre la fin de cette copie et l'arrêt de nabz et de
l'interface, au début de l'installation.

## Reprise après une coupure

Si le courant est coupé, ou le programme interrompu, au milieu d'une installation, le lapin le
sait (un témoin reste en place). Au démarrage suivant, avant de lancer ses services, il remet la
sauvegarde de la version d'avant (sans toucher aux pilotes : le démarrage n'attend pas), et la
page dit que la mise à jour n'a pas pu se faire. Il suffit ensuite de la relancer.

Pendant le déménagement des données, c'est pareil : la reprise remet les données à leur ancien
endroit avec le reste (par la copie de la 0.1.3, ou en les déplaçant de nouveau si la nouvelle
version était déjà posée).

Un défaut de la 0.1.3 : son unité de reprise (`nabz-upgrade-reprise.service`) forme un cycle
d'ordre avec la socket de l'interface, et systemd en retire alors une tâche au hasard, parfois
la reprise elle-même (environ une fois sur trois). La version qui suit la 0.1.3 pose une unité
corrigée ; une coupure avant qu'elle soit posée, au tout début de l'installation, peut encore
laisser le lapin démarrer sans reprise. Si, après une coupure, la page affiche une étape en
cours qui n'avance plus, ou si `/var/lib/nabz/upgrade-en-cours` existe encore, lancer la
reprise à la main, en SSH, en root, puis redémarrer :

```sh
/opt/nabz/bin/nabz-upgrade reprendre
reboot
```

### Dépannage : une coupure pendant le retour arrière de la 0.1.3

Seul cas que le lapin ne sait pas reprendre seul : une coupure **pendant le retour arrière de la
0.1.3**, entre l'effacement de `/opt/nabz` et la fin de la remise de la sauvegarde. Au
démarrage, `/opt/nabz/bin/nabz-upgrade` n'existe plus et les services ne partent pas. La
sauvegarde, elle, est intacte. En SSH, en root :

```sh
cat /var/lib/nabz/upgrade-en-cours     # le dossier de la sauvegarde, /var/backups/nabz-0.1.3
tar -C / -xpf /var/backups/nabz-0.1.3/fichiers.tar opt/nabz/bin/nabz-upgrade
/opt/nabz/bin/nabz-upgrade reprendre   # remet toute la sauvegarde, données comprises
reboot
```

## En ligne de commande

En SSH sur le lapin :

```sh
/opt/nabz/bin/nabz-upgrade verifier     # version installée et dernière publiée (sans root)
/opt/nabz/bin/nabz-upgrade installer    # la mise à jour (en root)
```

Le journal complet est dans `/var/lib/nabz/nabz-upgrade.log` (`/var/log/nabz-upgrade.log`
jusqu'à la 0.1.1). Une seule mise à jour tourne à la fois, et l'interface la refuse pendant
qu'une sauvegarde se télécharge.

Par défaut, le lapin cherche les versions du dépôt public (github.com/herve-checkfirst/pynab-rs).
Une autre source, en HTTPS, se règle dans `/etc/nabz/upgrade.conf`, par une ligne
`releases_url=…` ; elle doit publier des versions signées par la même clé.

## La première version signée

Un lapin passé de pynab à nabz avant l'arrivée des versions signées doit installer la première
à la main ; les suivantes passent par la page Système. La marche à suivre est dans
[Déployer à la main](dev/deployer-a-la-main.md#première-mise-en-place-sur-le-lapin).

Le détail technique (contenu de l'archive, publication et signature d'une version) est dans
[Publier une version](dev/publier.md).
