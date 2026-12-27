[English](../en/dev/livres-audio.md) · **Français**

# Les livres audio de LibriVox (note de conception)

**État : les trois étapes sont faites (nabz 1.13, voir [l'étape 1](#létape-1-telle-quelle-est-faite),
[l'étape 2](#létape-2-telle-quelle-est-faite) et [l'étape 3](#létape-3-telle-quelle-est-faite)) ;
la minuterie attend d'être validée, et rien n'a encore été essayé sur un vrai lapin.** Cette note décrit un service de livres audio pour le
lapin, à partir de [LibriVox](https://librivox.org/) : des livres du domaine public lus par des
bénévoles. Le lapin lit un livre choisi dans l'interface, retient où il a été refermé et reprend
là. Il s'adresse d'abord à ceux qui ne peuvent pas lire un livre imprimé ou le tenir
(malvoyants, personnes âgées, alitées) : une fois les livres préparés par un proche, tout se fait
avec le lapin seul, un tag et le bouton de la tête. Les remarques sont bienvenues dans une issue.
La page pour les utilisateurs : [Livres audio](../livres-audio.md).

[Retour au sommaire](README.md)

- [Pourquoi LibriVox, et ce qu'il permet](#pourquoi-librivox-et-ce-quil-permet)
- [Ce qui a été mesuré](#ce-qui-a-été-mesuré)
- [Ce que nabz a déjà](#ce-que-nabz-a-déjà)
- [Un service de nabz, pas une application tierce](#un-service-de-nabz-pas-une-application-tierce)
- [Le catalogue sur le lapin](#le-catalogue-sur-le-lapin)
- [La page : choisir un livre](#la-page--choisir-un-livre)
- [Écouter sans écran](#écouter-sans-écran)
- [Reprendre là où le livre a été refermé](#reprendre-là-où-le-livre-a-été-refermé)
- [Le cache dans nabd-rs](#le-cache-dans-nabd-rs)
- [La voix du lapin](#la-voix-du-lapin)
- [Vie privée et réseau](#vie-privée-et-réseau)
- [Ce qui change dans le code](#ce-qui-change-dans-le-code)
- [Les étapes](#les-étapes)
- [L'étape 1, telle qu'elle est faite](#létape-1-telle-quelle-est-faite)
- [L'étape 2, telle qu'elle est faite](#létape-2-telle-quelle-est-faite)
- [L'étape 3, telle qu'elle est faite](#létape-3-telle-quelle-est-faite)
- [Questions ouvertes](#questions-ouvertes)

## Pourquoi LibriVox, et ce qu'il permet

LibriVox propose environ 22 600 livres, chacun découpé en chapitres (« sections »), en fichiers
MP3 hébergés par l'Internet Archive (archive.org). Son API (`https://librivox.org/api/info`) ne
demande pas de compte.

Ce que dit LibriVox, lu le 21/12/2026 :

- **Les enregistrements sont dans le domaine public** aux États-Unis ; chacun peut les reprendre
  sans demander, applications comprises. Les citer n'est pas obligatoire, mais apprécié, avec un
  lien vers le site ([page domaine public](https://librivox.org/pages/public-domain/)). LibriVox
  conseille de vérifier le statut de l'œuvre dans son pays ; pour les classiques français du
  catalogue (La Fontaine, Hugo, Verne, Balzac…), il n'y a pas de doute.
- **Les applications tierces sont les bienvenues**, avec des règles posées par la
  [mise à jour de l'API du 16/09/2026](https://librivox.org/category/news/feed/) : 500 livres
  par requête au plus ; plusieurs secondes entre deux requêtes ; `since` pour ne récupérer que
  les nouveautés quand on garde une copie complète du catalogue ; pas à minuit UTC pile ; une
  limite par client (HTTP 429) pourra venir. Le forum a un fil « LibriVox API Discussion » pour
  les questions.

**À faire avant de publier** : annoncer le service sur ce fil (à quel rythme un lapin appelle
l'API, le user agent qu'il envoie), et demander si LibriVox préfère que les lapins prennent une
copie du catalogue préparée une fois par nabz plutôt que chaque lapin passe par l'API (voir les
[questions ouvertes](#questions-ouvertes)). L'interface cite LibriVox et les lecteurs, avec un
lien.

## Ce qui a été mesuré

Le 21/12/2026, depuis un PC, avec cinq secondes entre deux requêtes :

- **Le catalogue entier** (identifiant, titre, auteurs, langue, durée totale, nombre de
  chapitres, genres) : 46 requêtes de 500 livres, 6,4 Mo de JSON, une dizaine de minutes avec les
  pauses (les requêtes avec les genres, qui demandent `extended=1`, sont lentes à produire).
  22 589 livres.
- **Les langues** : anglais 19 734, allemand 878, espagnol 597, **français 324** (environ
  2 450 heures), néerlandais 214. L'API ne filtre pas par langue : la langue est un champ du
  résultat.
- **En français** : La Fontaine (24 livres), Balzac (15), Jules Verne (13), Victor Hugo (11),
  Chateaubriand (11), Maurice Leblanc (8), Maupassant, Féval, George Sand, Verlaine, Dumas ;
  30 recueils (« Various »). Genres : mythes, légendes et contes (74), poésie (47), romans.
- **Les chapitres** (`audiotracks?project_id=…`) : titre, `listen_url` (un MP3 sur archive.org,
  atteint par une ou deux redirections), `playtime` en secondes. Vérifié le 26/12/2026 : sans
  les lecteurs ; `audiobooks/?id=…&extended=1&fields={id,sections}` donne les mêmes chapitres
  avec leurs lecteurs (`readers`, `display_name`), environ 40 Ko pour 117 chapitres. Dans les
  réponses, les identifiants et le nombre de chapitres sont des chaînes, la durée totale un
  nombre.
- **Les fichiers MP3** : 12 chapitres de 6 livres (projets 47 à 20 000, en anglais, néerlandais,
  espagnol) sont tous à **64 kbit/s constants**, en 22 050 Hz, avec l'en-tête `Info` de LAME
  (débit constant), et leur taille correspond à leur durée (rapport de 1,000 à 1,001). Ce sont des
  copies fabriquées par archive.org avec des réglages fixes, mais 12 fichiers ne prouvent rien
  pour 22 000 livres : **la conception ne compte pas sur un débit constant** (voir
  [reprendre](#reprendre-là-où-le-livre-a-été-refermé)).

## Ce que nabz a déjà

- **Les flux** : un son d'une `command` peut être une adresse `http://` ou `https://` ; nabd-rs
  la lit par curl (`--proto =http,https`, trois redirections au plus) dans son décodeur confiné
  (`nabd-rs/src/hw/sound.rs`). Un chapitre peut être lu aujourd'hui, sans rien changer à nabd-rs.
- **La fin d'une commande** : nabd répond `ok` à la fin, `canceled` quand le bouton l'a coupée.
- **Les signets** : les « Livres interactifs » (livres ztamp, `src/services/interactive.rs`,
  table `nabbookd_bookmark`) reprennent déjà au début du chapitre où le livre a été laissé, avec
  l'introduction « signet » de pynab ; un appui pendant l'annonce repart du chapitre 1. C'est le
  comportement naturel ici aussi.
- **Les tags NFC** : des applications avec un réglage (« Podcast » : le podcast), des tags écrits
  ou retenus par le lapin d'après leur identifiant ([Tags NFC](../tags-nfc.md)) : n'importe quel
  tag fait l'affaire.
- **Les téléchargements de nabz** : les podcasts (`src/podcasts/`) téléchargent les épisodes avec
  des tailles bornées et une règle d'espace libre ; une vérification écrit sur la carte le code
  du problème rencontré.
- **Les voix préparées** (`nabvoices`) : de courtes phrases synthétisées une fois par le serveur
  de messages, gardées en fichiers MP3.

## Un service de nabz, pas une application tierce

Une application installée depuis une adresse est un service **sans page**, sans accès à la base
(voir [Les applications tierces](../applications-tierces.md#sécurité)) : nulle part où chercher un
livre, nulle part où garder un catalogue. Le service est donc un **service de nabz**, livré avec
lui, comme les podcasts : une carte et une page dans nabweb-rs, des tables dans PostgreSQL, une
tâche dans nabz. Sa taille est celle des podcasts (environ 1 900 lignes avec l'analyse des flux et
la page), plus le travail sur nabd-rs.

## Le catalogue sur le lapin

Une table (`nablibrivox_book` : identifiant, titre, auteurs, langue, durée, nombre de chapitres,
genres, date d'ajout) garde la copie du catalogue. Y chercher est une requête SQL avec un index,
rapide même sur un Pi Zero ; **aucune recherche ne part chez LibriVox**.

- **La première copie** : quand on active le service, en arrière-plan, une requête toutes les
  cinq secondes ou plus, une dizaine de minutes ; la carte montre l'avancement. Interrompue
  (coupure de courant), elle reprend à la dernière page reçue.
- **Ensuite** : une fois par semaine, à une heure tirée au hasard (jamais à minuit UTC), avec
  `since` à minuit UTC du jour de la dernière copie, comme le conseille LibriVox : quelques
  requêtes.
- **Les langues gardées** : un réglage, par défaut la langue de l'interface. Tous les livres sont
  lus pendant la copie (pas de filtre dans l'API), mais seuls ceux des langues choisies sont
  gardés.
- **Les chapitres** d'un livre sont récupérés quand on le met dans la bibliothèque (une requête),
  et gardés avec lui.
- **Les livres retirés** : un livre qui disparaît de LibriVox reste dans la bibliothèque tant que
  ses fichiers sont accessibles ; la carte dit quand un chapitre ne peut plus être récupéré.

## La page : choisir un livre

La page est pour le proche qui prépare les livres, sur un téléphone ou un ordinateur :

- **Chercher** : mots du titre, auteur, langue (une liste), genre (une liste, les noms de
  LibriVox traduits), durée (court, quelques heures, long). Les résultats par pertinence puis par
  titre, 20 par page, avec titre, auteur, durée, nombre de chapitres, langue, un lien vers la page
  de LibriVox.
- **Un livre** : ses chapitres avec leur durée, **Écouter maintenant** (sur le lapin),
  **Ajouter à la bibliothèque**.
- **La bibliothèque** : les livres ajoutés, chacun avec l'endroit où il a été laissé (chapitre,
  minute), **Recommencer**, **Retirer** et **Associer un tag** (la page des tags NFC, le livre
  déjà choisi).
- **Les crédits** : LibriVox et les lecteurs nommés sur la page du livre, avec un lien.

## Écouter sans écran

- **Un tag par livre** : posé sur le nez, le lapin annonce le livre et reprend là où il a été
  laissé. C'est l'entrée principale, faite pour ceux qui ne peuvent pas se servir d'un écran.
- **Le bouton de la tête** : un clic referme le livre ; l'endroit est gardé. Un appui pendant
  l'annonce recommence le livre depuis le début, comme pour les livres interactifs.
- **Les oreilles** : la gauche revient au chapitre précédent, la droite passe au suivant, comme
  pour les livres interactifs.
- **Les gestes** (accéléromètre, 1.12), en plus des oreilles : pencher le lapin vers votre droite
  (face à lui) passe au chapitre suivant, vers votre gauche revient au début du chapitre (ou au
  précédent dans ses premières secondes). Pendant un livre, le service reçoit les gestes
  lui-même et choisit ce qu'ils font. Les cartes récentes n'ont pas d'accéléromètre : les
  oreilles restent pour elles.
- **Le sommeil** : un livre ne démarre pas pendant que le lapin dort ; un livre en cours quand le
  lapin s'endort est refermé à son endroit.
- **Une minuterie** pour le soir (arrêter à la fin du chapitre, ou après 30 minutes) est une
  question ouverte.
- Les appuis déjà pris (appui long, triple clic, le double clic de
  [Quel est ce morceau ?](../morceau.md)) ne sont pas touchés.

## Reprendre là où le livre a été refermé

**Étape 1, sans changer nabd-rs** : reprendre au **début du chapitre**, comme les livres
interactifs. Les chapitres de LibriVox durent souvent de 10 à 30 minutes : utile tout de suite, et
le même comportement que connaissent les utilisateurs des livres interactifs.

**Étape 2, à la seconde** : deux changements de nabd-rs, propres à lui comme son `SoundError`
(voir [PROTOCOL.md](../../PROTOCOL.md#paquets-response)) :

1. **Une position de départ** : un élément de `sequence` peut porter `"start": <secondes>` pour
   son premier son. Le décodeur s'y place avant de jouer.
2. **La position atteinte** : la réponse `canceled` donne le rang du son en cours et les secondes
   jouées dedans. Le service n'a plus à la deviner avec l'horloge.

Le déplacement est fait par symphonia dans son **mode précis** (`SeekMode::Accurate`, lu dans
symphonia-bundle-mp3 0.5.5, `demuxer.rs`) : il lit les trames depuis le début du fichier jusqu'au
temps demandé, sans les décoder. Il est exact quel que soit le débit, constant ou variable, mais
demande un **fichier qu'on peut relire**, pas un flux : d'où le cache ci-dessous. Le prix, relire
jusqu'à 15 Mo d'en-têtes sur la carte SD pour un chapitre de 30 minutes, est estimé à une ou deux
secondes sur un Pi Zero ; mesuré à l'étape 2 (voir [plus bas](#létape-2-telle-quelle-est-faite)).
Son mode approximatif, qui saute en proportion de la durée et
suppose un débit à peu près constant, n'est pas utilisé.

Un saut en octets sur le réseau (`curl -r`, N secondes x 8 000 octets à 64 kbit/s) éviterait le
cache, mais dépend d'un débit constant : au mieux une optimisation, seulement pour un fichier dont
l'en-tête `Info` et la taille s'accordent avec la durée ; pas dans la première version.

## Le cache dans nabd-rs

Pour un son marqué comme à garder (un nouveau champ de l'élément, ou une adresse du service) :

1. curl écrit le chapitre dans un fichier de `/var/cache/nabz/livres/` pendant que le décodeur le
   lit à mesure qu'il grandit : la lecture démarre tout de suite, comme pour un flux.
2. Sur une coupure du Wi-Fi, curl reprend le téléchargement (`-C -`) là où il s'était arrêté ; la
   lecture continue tant que le fichier a de l'avance.
3. Le chapitre suivant est téléchargé pendant la fin du chapitre en cours.
4. Le cache est borné (le chapitre en cours et le suivant, 50 Mo au plus) et respecte la règle
   d'espace libre des podcasts. Un chapitre fait environ 0,5 Mo par minute (15 Mo pour
   30 minutes) : l'usure de la carte SD est négligeable.

La mémoire de nabd-rs ne grandit pas : le chapitre va dans un fichier, pas en mémoire (le
`MemoryMax` de 64 Mo du service couvre déjà nabd-rs, nabz-kws, aplay, curl et le décodeur). Pas de
nouveau programme : ni ffmpeg ni VLC, qui ajouteraient un gros paquet, une surface d'attaque plus
grande pour des fichiers venus d'Internet, et dépasseraient probablement ce `MemoryMax`.

## La voix du lapin

Les livres sont lus par les bénévoles de LibriVox, pas par le lapin : synthétiser des heures de
texte sur un Pi Zero serait lourd et de qualité médiocre. La voix du lapin (les voix préparées)
sert pour le cadre : « Le Comte de Monte-Cristo, chapitre 12, je reprends », puis
l'enregistrement du lecteur, dans la même commande. Préparée une fois par livre et par numéro de
chapitre, gardée avec les autres voix préparées ; sans le serveur de messages, les sons de pynab
ou un court signal.

## Vie privée et réseau

- Le lapin contacte **librivox.org** pour le catalogue (chaque semaine) et les chapitres d'un
  livre ajouté, et **archive.org** pour le son. Aucun compte, aucun identifiant, aucune écoute
  envoyée nulle part.
- Son user agent nomme nabz et l'adresse du projet (ni le lapin ni son propriétaire), pour que
  LibriVox voie le trafic et puisse joindre le projet. Aucun ne le fait encore (nabweb-rs envoie
  seulement `nabweb-rs/<version>`) : un user agent de nabz, avec l'adresse, est à ajouter.
- La page le dit, en une phrase sous le réglage qui active le service (désactivé par défaut).

## Ce qui change dans le code

| Où | Quoi |
|---|---|
| `nabweb-rs/migrations/` | Les tables : le catalogue, la bibliothèque (livres, chapitres, position, tag), l'état de la copie. |
| `src/librivox/` (nabz, nouveau) | La copie du catalogue (pages, pauses, `since`, reprise), les chapitres d'un livre, la lecture (annonce, chapitres, position), l'application des tags. |
| `nabweb-rs/src/pages/` | La carte (activation, langues, avancement), la page de recherche, le livre, la bibliothèque ; les textes français dans le `.po`. |
| `nabtags` | L'application « Livre audio », avec le livre en réglage. |
| `nabd-rs/src/hw/sound.rs`, `nabd.rs` | Étape 2 : le cache, `start`, la position dans `canceled` ; [PROTOCOL.md](../../PROTOCOL.md). |
| docs | Une page pour les utilisateurs (français et anglais), [Tags NFC](../tags-nfc.md), les remerciements dans le README. |

## Les étapes

1. **Catalogue, page, bibliothèque, tags**, reprise au début du chapitre, annonce par les sons de
   pynab. Annoncer le service sur le forum de LibriVox.
2. **nabd-rs** : cache, position de départ, position atteinte ; reprise à la seconde.
3. **La voix du lapin** pour les annonces ; les gestes pour les chapitres ; la minuterie.

## L'étape 1, telle qu'elle est faite

Les choix pris quand la note laissait la question ouverte, chaque fois le plus simple :

- **Le code** : `src/librivox/` (nabz) fait tout ce qui demande LibriVox, une requête à la fois,
  cinq secondes au moins entre deux, jamais à deux minutes près de minuit UTC (`api.rs`) ;
  nabweb-rs ne contacte jamais LibriVox. La lecture est celle des livres interactifs
  (`src/services/interactive.rs`), partagée : une `Library` (les ztamps ou LibriVox) et les
  mêmes signets, la même annonce, le même bouton, les mêmes oreilles.
- **La copie** : entière au premier passage et quand les langues changent ; ensuite, une mise à
  jour par semaine, `since` à minuit UTC du jour de la dernière copie, à une heure tirée entre
  00:10 et 23:50 UTC. La fin d'une copie entière retire du catalogue les livres qu'elle n'a pas
  vus. Les chapitres d'un livre ajouté passent avant la copie (quelqu'un les attend).
- **Les langues** : les noms de LibriVox des sept langues de l'interface, la langue de
  l'interface par défaut.
- **Le nom** : « Livres audio » ; l'application des tags : « Livre audio ».
- **Les genres** : gardés en anglais, tels que LibriVox les nomme (la page le dit).
- **Les descriptions** : pas copiées, pas cherchées. La recherche porte sur les mots du titre,
  des auteurs et des genres, sans accents ni majuscules, au début des mots.
- **Plusieurs versions** d'un livre : listées séparément, chacune avec sa durée ; les lecteurs ne
  sont connus qu'une fois le livre ajouté (le catalogue ne les donne pas).
- **Avant l'ajout**, la page d'un livre montre ce que dit le catalogue ; ses chapitres sont
  listés une fois le livre dans la bibliothèque, et **Écouter** n'est offert qu'alors.
- **La bibliothèque** garde sa propre copie du titre, des auteurs et de la durée : un livre qui
  quitte le catalogue y reste. 100 livres au plus.
- **Les oreilles** changent de chapitre, comme pour les livres interactifs (les gestes s'y
  ajoutent à l'étape 3).
- **Le sommeil** : nabd met le coucher en attente pendant le mode interactif ; la lecture
  demande donc chaque minute si le lapin doit dormir (`clock::bedtime`) et referme le livre,
  après quoi nabd l'endort.
- **Un chapitre injoignable** : le livre est refermé avec le son d'échec, l'endroit gardé ; la
  bibliothèque nomme le chapitre.
- **Le bouton Écouter** écrit sa demande sur la ligne du service (comme la reconnaissance de
  morceau), puis SIGUSR1 ; nabz la prend dans la minute, comme un tag. Refusé quand le lapin dort
  ou est occupé.
- **Reste à faire hors du code** : annoncer le service sur le forum de LibriVox.

## L'étape 2, telle qu'elle est faite

- **Le protocole** ([PROTOCOL.md](../../PROTOCOL.md)) : trois slots d'un élément de `sequence`,
  `"start"` (des secondes), `"cache"` (`true`) et `"preload"` (l'adresse du chapitre suivant) ;
  les réponses `"canceled"` et `SoundError` portent `"position"`, le rang du son et les secondes
  atteintes. `SoundError` aussi : un chapitre coupé par le Wi-Fi reprend là où il s'est arrêté.
  nabclient lit `"position"` (`Position`, dans `Event::Response`). Un nabd qui ne le dit pas
  (celui de pynab) : le livre reprend au début du chapitre, comme à l'étape 1.
- **Le départ** : le décodeur reçoit `--start` et fait le saut précis de symphonia
  (`SeekMode::Accurate`) avant de jouer. Ce saut va seulement en avant : il marche donc aussi sur
  un tube (un flux, un chapitre en cours de téléchargement), sans cache. Au-delà de la fin, rien
  n'est joué et le son compte comme joué : le livre passe au chapitre suivant.
- **Le temps joué** : compté sur ce qu'aplay a pris, c'est-à-dire ce que nabd-rs lui a écrit
  moins ce qui attend encore dans le tube (`FIONREAD`, après chaque morceau). Le tube garde sa
  taille par défaut, 64 Ko (1,5 s de 22 kHz mono) : sur un Pi Zero à un cœur, une réserve plus
  petite ferait des coupures, pour tous les sons. Le temps dit n'a d'avance que le tampon
  d'aplay, une demi-seconde au plus. Le lapin reprend cinq secondes avant l'endroit dit (les
  derniers mots réentendus).
- **Le cache** (`nabd-rs/src/hw/cache.rs`) : curl (nobody) écrit sur sa sortie, nabd-rs écrit
  le fichier ; ni curl ni le décodeur ne peuvent écrire dans le cache. Un fil lit le fichier qui
  grandit et le donne au décodeur par un tube. Coupé, le téléchargement reprend avec `curl -C`
  (un nombre d'octets : curl écrit sur sa sortie, `-C -` demande un fichier), aussitôt s'il avait
  reçu quelque chose, sinon toutes les 10 secondes, six fois ; curl abandonne un transfert
  immobile depuis 30 s. Un serveur qui refuse la reprise (le fichier a changé) : une fois depuis
  le début. Les octets d'un `.part` laissé par un nabd-rs arrêté ne sont lus qu'une fois la
  reprise acceptée par le serveur.
- **Le chapitre suivant** est téléchargé dès que le chapitre en cours est complet, pas seulement
  à sa fin : plus simple, et plus d'avance pour une coupure.
- **Les bornes** : le chapitre en cours et le suivant, rien d'autre (tout autre fichier part
  quand un chapitre commence) ; 50 Mo à eux deux, 100 Mo toujours libres. Sans place, ou un
  téléchargement refusé avant son premier octet (un chapitre de plus de 50 Mo, soit plus de
  100 minutes à 64 kbit/s), le chapitre est lu en flux, comme à l'étape 1.
- **La base** : `chapter_seconds` à côté de `chapter` dans `nablibrivox_library` (migration 0015,
  pas encore publiée, changée sur place) ; un livre peut maintenant être laissé au chapitre 1.
  La bibliothèque dit « Arrêté au chapitre 3 sur 12, après 12 minutes. ». Les livres
  interactifs gardent leurs signets au début du chapitre.
- **Mesuré sur le PC** (nabd-rs en release, x86-64), un chapitre de 30 minutes à 64 kbit/s,
  22 050 Hz mono (13,7 Mo) : aller à 29 min 50 s prend 0,02 s, d'un fichier comme d'un tube ;
  décoder le chapitre entier, 2,7 s. Le décodeur reste à 5,7 Mo de mémoire (RSS), avec ou sans
  saut. Sur un Pi Zero, une vingtaine à une quarantaine de fois plus lent, le saut devrait rester
  sous la seconde, plus la lecture de 14 Mo sur la carte SD : à vérifier sur un vrai lapin.
  Le cache ajoute deux fils à nabd-rs (le téléchargement, la lecture du fichier) et deux tampons
  de 64 Ko ; le chapitre va sur la carte, pas en mémoire.

## L'étape 3, telle qu'elle est faite

- **La voix du lapin** : « <titre>, chapitre N, je reprends. » (« <title>, chapter N,
  resuming. » sur un lapin qui n'est pas en français), titre coupé à 200 caractères. Une voix
  par livre laissé en chemin, préparée par le service des voix préparées
  (`src/messages/prepare.rs`, comme les vœux et les messages programmés), qui est réveillé quand
  un signet change. L'annonce donne la voix puis les sons de pynab, séparés par « ; » : nabd joue
  la première trouvée, et la voix n'est là qu'une fois préparée. L'annonce reste une commande à
  part, avant le chapitre : le clic pendant l'annonce recommence toujours le livre.
- **Les gestes** : pendant un livre de LibriVox, le mode interactif demande `"gesture"` en plus
  de `"ears"` (nabd-rs envoie les gestes au service interactif qui les demande, et ne fait pas les
  actions de la rubrique Gestes pendant ce temps, ni n'y compte la pause de 5 secondes).
  `tilt_left` (penché vers votre droite, face à lui) : le chapitre suivant ; `tilt_right` (vers
  votre gauche) : le début du chapitre, ou le précédent dans ses dix premières secondes (la
  position dite par nabd-rs). Les autres gestes ne font rien. Les oreilles gardent leur rôle :
  les cartes récentes n'ont pas d'accéléromètre. Les livres interactifs n'ont que les oreilles,
  comme dans pynab.
- **La minuterie, à valider** : la case « S'arrêter à la fin de chaque chapitre » de la ligne
  Livres audio (`stop_after_chapter`). Le lapin s'arrête à la fin du chapitre avec le son d'un
  livre refermé ; la fois suivante, il commence au chapitre suivant. Le plus simple : aucun geste
  ni bouton de plus, réglé une fois par le proche. Pas d'arrêt après 30 minutes.

## Questions ouvertes

- **Une copie par lapin, ou une pour tous ?** Chaque lapin qui copie le catalogue, c'est
  46 requêtes à son premier démarrage et quelques-unes par semaine. Une copie préparée une fois
  (par une GitHub Action du projet, chaque semaine, gardée dans une release) ne coûterait à
  LibriVox qu'une copie pour tous les lapins ; à demander à LibriVox.
- **Les descriptions** : chercher aussi dans les descriptions rendrait la copie plusieurs fois
  plus lourde ; les titres, auteurs et genres suffisent peut-être.
- **Plusieurs versions** d'un même livre (plusieurs lecteurs, en solo ou à plusieurs) : les
  montrer ensemble, avec le lecteur et la durée ?
- **Les genres** : traduire les noms de LibriVox en français dans le `.po`, ou les garder tels
  quels ?
- **Les gestes** : pencher change de chapitre ; tapoter pour mettre en pause, ou pour refermer ?
- **La minuterie** : la case « S'arrêter à la fin de chaque chapitre » suffit-elle, ou faut-il
  un arrêt après 30 minutes, ou seulement le soir ?
- **Une coupure de courant** : le livre reprend au début du chapitre (ou au dernier endroit
  dit par nabd-rs), faute de position. Garder la position chaque minute, devinée avec l'horloge ?
- **Le nom** du service dans l'interface : « Livres audio », « LibriVox », « Bibliothèque » ?
