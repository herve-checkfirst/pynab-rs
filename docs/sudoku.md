[English](en/sudoku.md) · **Français**

# Le Sudoku

Un jeu de sudoku dans le navigateur, sur téléphone comme sur ordinateur, auquel le lapin joue
avec vous. C'est la première [application tierce](applications-tierces.md) de nabz : livrée avec
nabz, arrêtée par défaut.

[Retour au sommaire](README.md)

## Démarrer

Page **Services**, rubrique **Jeux et surprises**, ligne **Sudoku**, bouton **Démarrer**, puis
**Ouvrir Sudoku** (ou directement `http://<lapin>/applis/sudoku/`). La page demande le mot de
passe de l'interface. Le programme ne se lance qu'à la première visite et s'arrête après
20 minutes sans action sur la page ;
**Arrêter** le retire tout à fait (et il ne démarre plus avec le lapin).

## Le jeu

- **Grilles à solution unique**, tirées au hasard par le lapin, symétriques, sur trois niveaux
  réglés par le nombre de chiffres donnés : *Facile* (une quarantaine), *Moyen* (une trentaine),
  *Difficile* (environ 25).
- **Jouer** : toucher une case, puis un chiffre du pavé (ou les touches 1 à 9 ; les flèches pour
  se déplacer, Retour arrière, Suppr ou 0 pour effacer, N pour les notes, Échap pour
  désélectionner). La ligne, la colonne et le bloc de la case choisie sont surlignés, et les
  mêmes chiffres partout dans la grille. Chaque touche du pavé dit combien de ce chiffre il reste
  à placer.
- **Notes** : l'interrupteur *Notes* fait écrire de petits chiffres candidats ; un chiffre placé
  (ou révélé par un indice) les retire de sa ligne, sa colonne et son bloc. *Effacer* sur une
  case vide efface ses notes.
- **Conflits** : un chiffre déjà présent dans sa ligne, sa colonne ou son bloc s'affiche en rouge
  (le jeu ne dit pas si un chiffre est faux, seulement s'il en contredit un autre).
- **Indice** : le bouton *Indice*, ou un appui sur **la tête du lapin** (le vrai), révèle une
  case (en orange, avec une petite animation) ; une fois la grille pleine, un indice corrige une
  case fausse.
- **Chronomètre** : il ne compte que le temps de jeu. Entre deux actions (chiffre, note,
  indice), au plus 5 minutes comptent : une partie laissée de côté une heure ou une nuit ne
  compte pas la pause. Il s'arrête à la victoire.
- **Barre d'état** : niveau, chronomètre, progression (en écho aux LED du lapin), et la présence
  du lapin.
- **Victoire** : confettis, temps et nombre d'indices ; *Nouvelle partie* propose les trois
  niveaux.
- La partie est **gardée par le lapin** : recharger la page, changer d'appareil ou redémarrer le
  lapin la retrouve telle quelle (chiffres, notes, indices, chronomètre).
- Langue : celle de l'interface (français, sinon anglais). Thème : clair ou sombre selon le
  réglage de l'appareil, ou le choix *Jour* / *Nuit* de l'interface.

## Ce que fait le lapin

| Moment | Le lapin |
|---|---|
| Pendant la partie | Les trois LED de son ventre se remplissent de vert, de gauche à droite, avec la progression (cases remplies sur cases à remplir) : une « info », affichée en alternance avec les autres (météo…) quand il est au repos. |
| Chiffre en conflit | Oreilles baissées et toutes les LED rouges une seconde. |
| Victoire | Un petit air (deux arpèges de `nabd/sounds/choreographies`, sons déjà présents) et une danse : LED aux couleurs du thème, oreilles qui s'agitent. Puis l'info de progression disparaît. |
| Appui sur sa tête (clic) | Une case est révélée dans la page, qui l'apprend aussitôt (flux d'événements) ; seulement si une page du jeu est ouverte et si le lapin est au repos (un clic qui le réveille, ou pendant qu'un autre service l'occupe, ne donne pas d'indice). |

La page marche sans lapin (nabd arrêté, absent, ou qui redémarre) : la pastille de la barre de
titre passe à *Lapin absent*, et le Sudoku se reconnecte de lui-même quand nabd revient.

### Pourquoi le mode « idle » et pas le mode interactif

nabd offre deux façons de recevoir le bouton ([PROTOCOL.md](../PROTOCOL.md), paquet `mode`) :

- le **mode interactif** donne le lapin à un seul service : il cache les infos, met en attente
  les commandes des autres et l'empêche de s'endormir, jusqu'à ce que le service le rende ;
- le **mode idle avec `events: ["button"]`** reçoit les clics sans rien prendre aux autres.

Une partie de sudoku dure de longues minutes, avec des pauses : en mode interactif, l'horloge ne
sonnerait plus, les messages attendraient, le lapin ne s'endormirait pas, et il faudrait deviner
quand le rendre. Le Sudoku reste donc en **mode idle**, abonné au bouton, et montre sa progression
par une **info**. Ce que cela implique, vérifié dans nabd-rs (`nabz-rs/nabd-rs/src/nabd.rs` et
`perform.rs`) :

- un **clic** va à tous les services abonnés : nabz s'en sert aussi (l'horloge le prend pour
  « rester éveillé », ce qui ne change rien quand le lapin est déjà éveillé ; MQTT le publie) ;
- un clic pendant une commande annulable l'annule et n'est pas transmis : les commandes du Sudoku
  sont donc **non annulables**, pour qu'un clic pendant la danse donne quand même un indice ;
- **maintenir** le bouton déclenche une commande vocale (avec `nabz-kws`) : le Sudoku n'emploie
  que le clic ;
- le triple clic éteint toujours le lapin ;
- l'info est jouée en alternance avec celles des autres services, 15 secondes chacune
  (`INFO_LOOP_LENGTH` de `perform.rs`) ; à la fin d'une chorégraphie, nabd remet ses LED et ses
  oreilles comme avant ;
- nabd met en attente les commandes quand le lapin dort ou qu'un autre service est en mode
  interactif : le Sudoku n'envoie ses réactions (erreur, victoire) **que si le lapin est au
  repos**, pour qu'il ne danse pas au réveil pour une partie finie la veille ;
- nabd garde une info après la fermeture de la connexion qui l'a posée (comme celui de pynab) :
  le Sudoku retire la sienne en s'arrêtant ; s'il meurt sans le faire, systemd le relance et il
  la repose ou la retire en se reconnectant.

## Sous le capot

| | |
|---|---|
| Crate | `nabz-sudoku` (`nabz-rs/applis/sudoku`), programme `/opt/nabz/applis/sudoku/nabz-sudoku`. |
| Unités | `nabz-appli-sudoku.socket` (`/run/nabz-appli-sudoku.sock`) et `nabz-appli-sudoku.service` (`DynamicUser`, arrêt après `NABZ_SUDOKU_IDLE_EXIT_S` = 1200 s sans requête de la page). |
| Partie | `/var/lib/nabz-appli-sudoku/partie.json` (en réalité sous `/var/lib/private`, à cause de `DynamicUser`) : grille, solution, chiffres, notes, indices, temps de jeu. Réécrit en entier après chaque changement, par une tâche à part qui regroupe les changements rapprochés, et une dernière fois à l'arrêt. |
| Générateur | Écrit pour nabz (la crate `sudoku` est sous AGPL) : une grille pleine (solution de la grille vide par un solveur à masques de bits, case la moins libre d'abord, puis mélangée : lignes et colonnes dans leurs bandes, bandes, piles, transposition, chiffres), puis cases retirées deux par deux, symétriques, tant que la solution reste unique (comptage des solutions arrêté à 2). |
| Mesures | Binaire ARMv6 statique de 2,0 Mo. Génération sous qemu (processeur arm1176 du Pi Zero, sur le serveur, `test-armv6.sh`) : 7 ms en moyenne pour une grille difficile (sur 10), moins pour les autres niveaux ; le vrai Pi Zero est plus lent, mais reste bien sous la seconde. Mémoire : quelques Mo (8 Mo mesurés sur une machine de développement, en x86 sans optimisation, +0,8 Mo après cinq grilles difficiles), plafond `MemoryMax=32M` ; rien quand le programme est arrêté. |
| API | `GET api/game`, `POST api/cell`, `api/note`, `api/hint`, `api/new` (JSON), `GET api/events` (SSE : 8 flux ouverts au plus, chacun renouvelé au bout de 30 minutes). La solution ne quitte jamais le lapin. |

Les tests (`cargo test -p nabz-sudoku`) couvrent le solveur (grilles connues, grille à deux
solutions, sans solution, conflits), l'unicité, la symétrie et la variété des grilles générées,
les coups refusés (sans effet), les notes, les indices (et les notes des voisines), la victoire, le
chronomètre, la sauvegarde (fichiers abîmés ou incohérents ignorés, échec d'écriture, écriture en
tâche), l'API, les requêtes d'un autre site, le flux d'événements, sa limite et son
renouvellement, le clic hors partie, les paquets envoyés au lapin. Ce qui demande le vrai lapin
n'est pas testé automatiquement (la danse et le son, les oreilles, le rendu des LED, le clic,
l'unité sous le systemd du lapin) : tout cela a été essayé à la main sur un lapin, le 6 décembre
2026.
