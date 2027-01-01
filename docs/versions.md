[English](en/versions.md) · **Français**

# Les versions

Ce que change chaque version publiée de nabz, de la plus récente à la plus ancienne. Les
versions s'installent depuis la section [Mise à jour](mise-a-jour.md) de la page Système.

[Retour au sommaire](README.md)

## 1.25.0

**Les cadavres exquis** : une nouvelle ligne, **Cadavres exquis** (page Services, rubrique Jeux
et surprises, éteinte par défaut), fait inventer au lapin des phrases drôles avec des mots tirés
au hasard, comme dans le jeu du même nom (« Vends théière polie, très bavarde, cause
trampoline. »), et les lui fait dire une, deux ou trois fois par jour au plus, à des moments tirés
au hasard quand il est réveillé, après un salut des oreilles. Cinq sortes de phrases (classiques,
proverbes détournés, fausses météos, « Le saviez-vous ? », petites annonces), en français ou en
anglais selon la langue du lapin, avec les bons accords ; les prénoms de la famille et les noms
des animaux s'y glissent parfois. Un bouton **En dire une maintenant**, qui écrit aussi la phrase
dite, et une phrase d'exemple à chaque ouverture de la ligne. Les voix sont préparées d'avance,
comme celles des messages : par le serveur de messages, ou par le lapin lui-même, la nuit. Les
listes de mots, écrites pour les enfants de 6 ans (personne ni aucun animal n'y est mangé ni
vendu, rien n'y fait peur ni ne se moque), sont sous licence CC0 (domaine public). Voir
[Cadavres exquis](cadavres.md).

**/cadavre sur Telegram** (et par la Garenne) : une phrase nouvelle, écrite tout de suite. Voir
[Les cadavres exquis](telegram.md#les-cadavres-exquis-125).

**Base de données** : migration 0033 (tables `nabcadavred_config`, `nabcadavred_name`,
`nabcadavred_phrase` et `nabcadavred_voice`, aucune colonne ajoutée aux tables de pynab) ; un
retour à la 1.24 les ignore.

## 1.24.0

**La pluie dans l'heure, annoncée** : la ligne Météo résume, sous **Dans l'heure**, la pluie
prévue par Météo-France (« Sec jusqu'à 18:10, puis pluie faible jusqu'à 19:00. »). Un nouvel
interrupteur, **Annoncer la pluie à voix haute** (éteint par défaut), fait dire au lapin « Il va
pleuvoir dans 15 minutes. » ou « Il commence à pleuvoir. », 15, 30 ou 45 minutes avant, au choix
(**Prévenir de la pluie**) : une fois par averse, à son début seulement, jamais pendant son
sommeil, et seulement quand ses phrases sont prêtes. Sans ville, ou hors de France métropolitaine
où Météo-France ne la donne pas, ces réglages sont grisés, et la ligne dit pourquoi. Voir [La
pluie dans l'heure](interface-web.md#la-pluie-dans-lheure).

**/pluie sur Telegram** : la pluie dans l'heure, écrite, avec un bouton **Me prévenir quand il va
pleuvoir** ; chaque compte choisit pour lui, et le bot lui écrit « 🌧️ Pluie faible dans
15 minutes à Brest, jusqu'à 19:00. » quand la pluie approche, même si le lapin ne l'annonce pas à
voix haute. Voir [La pluie dans l'heure](telegram.md#la-pluie-dans-lheure-124).

**La lueur de la pluie** : la lueur bleue « pluie dans l'heure » pulse deux fois plus vite quand
la pluie est à 15 minutes ou moins, ou qu'elle a commencé.

**Base de données** : migration 0032 (colonnes `rain_aloud` et `rain_ahead` de la ligne Météo,
`rain_alerts` des comptes Telegram). Ce sont les premières colonnes que nabz ajoute à des tables
de pynab ; un retour à la 1.23, ou à la branche python, les ignore.

## 1.23.0

**espeak-ng sur le lapin** : pour calculer lui-même ses voix, le lapin a besoin du paquet
espeak-ng (il en tire seulement la prononciation des mots ; la voix reste celle de Piper). Un
lapin neuf l'installe avec le reste ; un lapin déjà en service l'installe juste après sa mise
à jour, dès celle qui le fait passer de la 1.22 à la 1.23, en quelques minutes et une seule
fois : sans Internet à ce moment, la mise à jour reste faite et il réessaie seul, chaque jour. La
voix du lapin se range dans `/opt/nabz/donnees/voix-piper`, hors des sauvegardes (elle se
retélécharge). L'image contient déjà espeak-ng et la voix française. Voir [Les mises à
jour](mise-a-jour.md).

**La voix locale, son moteur** : un nouveau programme, nabz-piper, fait dire un texte au lapin
avec une voix Piper, la même que celle du serveur de messages, mais calculée sur le lapin, sans
serveur. C'est lent (quelques minutes pour une phrase sur un Pi Zero W) : le lapin prépare ses
voix à l'avance. La voix de sa langue (siwis en français, sous licence CC BY 4.0) est téléchargée
une fois depuis Hugging Face et vérifiée. Le programme espeak-ng (GPLv3, lancé à part) sert
seulement à trouver les sons des mots, comme dans Piper ; le calcul de la voix est fait par rten
(MIT ou Apache), en Rust.

**La voix du lapin, sans serveur** : sans serveur de messages, ou quand le sien ne répond plus
depuis 6 heures (les pages le disent alors), le lapin prépare lui-même ses voix (vœux, messages
programmés, reprises des livres, phrases de l'accueil et de la pièce) ; il télécharge d'abord la
voix de sa langue s'il ne l'a pas, et la vérifie à chaque démarrage. Les voix urgentes (un
message à dire dès que prêt, une voix due dans les 48 heures) sont préparées tout de suite, les
autres la nuit ; un texte qu'il n'a pas pu dire est réessayé le lendemain, sans retenir les
autres. Une voix préparée par le lapin qui ne sert plus est gardée 400 jours (150 Mo au plus) :
les vœux de l'an prochain sont déjà prêts ; un changement de langue les retire. Voir [Les sons
ajoutés](sons.md).

**Écrire à son lapin sans serveur** : sans serveur de messages, écrivez à votre lapin dans la ligne
Messages, rubrique « Écrire à mon lapin », puis **Envoyer au lapin** : il prépare lui-même la voix
du message, puis le dit. La réponse annonce le délai (« Il le dira dans 10 minutes environ », en
comptant les voix urgentes qui attendent avant ; « dans un instant » si la voix est déjà prête). De
même quand le serveur ne répond plus depuis 6 heures. Le message attend dans la liste des messages
programmés, « Dès que sa voix sera prête » ; pas prête au bout de 24 heures, la ligne dit « Pas dit
: le lapin n'a pas pu préparer sa voix. » pendant un jour encore. Tant que la voix du lapin n'est
pas là, toutes les lignes qui l'attendent (messages, anniversaires, accueil, pièce) disent pourquoi,
avec les mêmes mots (en téléchargement, pas encore téléchargée, un élément qui manque encore), au
lieu de « inscrivez le lapin sur un serveur ». Sans serveur, les anniversaires, l'accueil, la pièce
et les messages programmés ne sont plus muets : le lapin prépare ces voix lui-même, la plupart la
nuit. La page Système gagne la ligne « Voix du lapin ». Avec un serveur qui répond, rien ne change ;
les messages vers d'autres lapins, par Telegram ou Nostr, et la réponse de la reconnaissance de
morceaux restent au serveur. Voir [Les messages](messages.md).

## 1.22.0

**Telegram : adresse internet et radio** : `/etat` donne aussi l'adresse du lapin sur Internet
(celle de la box), sous son adresse sur le réseau de la maison, comme la page Système : demandée au
même service STUN de Cloudflare quand on envoie `/etat`, gardée 10 minutes, sans faire attendre la
réponse plus de 2 secondes (« introuvable pour l'instant » sinon). Toute personne autorisée sur le
bot la voit, et le message passe par les serveurs de Telegram. `/radio` attend le lapin, comme le
bouton **Écouter** de la page Radios : après « Le lapin lance la radio… », le bot écrit que la
radio joue, ou pourquoi elle ne joue pas (le serveur de la radio ne répond pas, coupe la
connexion…), avec les mêmes mots que la page, et ce qu'on peut faire. Il répond aux autres
commandes pendant l'attente. Si le lapin joue déjà quelque chose, la radio attend son tour, et le
bot comme la page le disent (« Le lapin finit ce qu'il joue, puis lance la radio. ») ; avant, la
page pouvait perdre une radio demandée pendant que le lapin jouait. Voir [Telegram](telegram.md)
et [Ce que le lapin envoie](envois.md).

**Un serveur de noms muet, dit à temps** : quand la box ne répond pas à la question « où est le
serveur de cette radio ? », **Écouter**, sur la page Radios, disait « C'est parti : la radio joue. »
alors que le lapin restait muet : il attendait la réponse jusqu'à 15 secondes, la page seulement 8.
Le lapin cherche maintenant le serveur de la radio dès son jingle, et abandonne 7 secondes après le
clic : la page dit « Le lapin ne trouve pas le serveur de cette radio… ». Une radio dont le nom
n'arrive qu'au deuxième essai de la box (5 secondes) joue toujours. Les livres audio et les podcasts
gardent leur attente de 15 secondes, puis réessaient seuls. Voir
[Radios](radios.md#écouter-une-radio).

**Journée du lapin** : le lapin ne salue sa famille de la Garenne qu'une fois le jour de la Journée
internationale du lapin, même s'il redémarre ce jour-là. Si le lapin était éteint à l'heure de la
fête et la chante juste après minuit, il ne salue plus la famille ; la phrase dite le jour de la
Journée est bien celle de cette année-là. Voir [Dans la famille](garenne.md#dans-la-famille).

**Les erreurs à leur place dans le journal** : les services de nabz rangent enfin chaque ligne de
leur journal à son niveau (erreur, avertissement, information) : `journalctl -p warning` montre
leurs avertissements et leurs erreurs, qui arrivaient jusqu'ici tous en « info ». Chaque message
tient sur une seule ligne, et un service qui plante (une panique) l'écrit comme une erreur.
`/journal` dit aussi le niveau de ce que systemd écrit d'un service (« avertissement » pour un
service tombé). L'alerte « un service du lapin s'arrête sans cesse » est plus courte, une idée par
ligne. Avec l'aide à distance, elle propose `/relancer` pour relancer un service, et `/journal` pour
envoyer les dernières erreurs à la personne qui aide, avec un lien vers [L'aide à
distance](garenne.md#laide-à-distance). Voir [Les journaux](dev/architecture.md#les-journaux).

**Ménage** : la carte Météo nomme toujours la ville choisie, même quand son nom complet manque (le
nom du lieu, sinon « Ville choisie ») au lieu d'un résumé vide ; sous « Lieu utilisé », elle dit
alors comment afficher ce nom. Dans le code, nabz-wifi et `/journal` lisent les réseaux Wi-Fi connus
de NetworkManager par une seule petite crate partagée (`nabnm`) au lieu de deux copies ; rien ne
change pour le lapin.

## 1.21.0

**Le nombre de lapins sur le site** : la page d'accueil du site de nabz dit « Au moins N lapins
utilisent nabz chaque jour », sous la ligne de la dernière version. C'est la moyenne des 7 derniers
jours complets des lapins dont le propriétaire a accepté qu'ils soient comptés (1.20), calculée
chaque jour par le dépôt public à partir des relais (la médiane des relais, pour qu'un relais
menteur ne change rien) ; la phrase n'apparaît qu'à partir de 10 lapins. Le visiteur du site ne
contacte aucun relais. Voir [Ce que le lapin envoie](envois.md).

**Rien avant une ville** : un lapin neuf ne demande plus rien à Météo-France (la météo) ni à
api.waqi.info (la qualité de l'air) tant que sa ville n'est pas choisie ; il prenait jusqu'ici Paris
14. Les lignes Météo et Qualité de l'air de la page Services le disent : « Choisissez votre ville
pour que le lapin donne la météo. » Sans ville, **Dire la météo** de la page Lapin devient un lien
**Choisir la ville**, et les boutons de prévision des lignes Météo et Qualité de l'air disent de la
choisir d'abord. Un lapin déjà installé garde sa ville, Paris 14 comprise. Une animation réglée sur
« Aucune information visuelle » ne fait plus télécharger la météo toutes les 5 minutes, ni la
qualité de l'air toutes les heures : le lapin les donne encore quand on les lui demande. Voir [Ce
que le lapin envoie](envois.md).

**Adresse internet** : la page Système, section État, montre aussi l'adresse du lapin sur Internet,
celle de la box, à côté de son adresse sur le réseau de la maison (la ligne « Adresse IP » s'appelle
désormais ainsi). Elle est demandée à un service STUN de Cloudflare seulement quand on ouvre la
page, puis gardée 10 minutes (30 secondes si elle n'a pas été trouvée) ; rien ne part en tâche de
fond, et la page s'affiche sans l'attendre. Ce service voit l'adresse de la box, et elle peut
changer. Voir [Ce que le lapin envoie](envois.md).

**Sons des applications tierces** : nabd-rs reconnaît qui demande un son d'après la socket par
laquelle la demande arrive. Tout programme sur la socket des services tiers compte comme une
application tierce, reconnu ou non : jamais le réseau de la maison, ni la musique d'un téléphone. Avant, un programme non reconnu sur cette socket comptait comme le propriétaire.

**/journal masque aussi le Wi-Fi** : les noms des réseaux Wi-Fi que le lapin connaît deviennent
« [réseau] » partout où ils sont écrits dans les erreurs envoyées par `/journal`, et un nom écrit
entre guillemets après « SSID », « network », « connection » ou « réseau » aussi. La limite d'un
`/journal` par minute tient même quand la ligne Garenne est éteinte puis rallumée. Voir [L'aide à
distance](garenne.md#laide-à-distance).

**Une radio en panne, en clair** : après **Écouter**, la page Radios attend maintenant quelques
secondes pour dire si la radio marche. Quand le serveur d'une radio refuse la connexion, la coupe
ou ne répond pas, elle le dit en clair (« Le serveur de cette radio a coupé la connexion.
Réessayez plus tard, ou cherchez cette radio avec Trouver une radio. ») ; le journal du lapin
garde le détail technique. `/radio`, dans Telegram, ne dit plus « En direct ! » sans le savoir :
« C'est parti : la radio démarre dans quelques secondes. » Voir [Les radios](radios.md#écouter-une-radio).

**Le menu Telegram suit l'aide à distance** : le menu des commandes du bot ne montre
`/mettreajour`, `/relancer` et `/journal` que si l'aide à distance est allumée, et se met à jour
dès qu'elle change. Voir [Telegram](telegram.md).

## 1.20.0

**Compter les lapins** : pour savoir combien de lapins utilisent nabz, l'interface demande une
fois, en haut de la page Lapin, si ce lapin peut être compté. Ce message ne part pas sans un
oui. Avec un oui, le lapin envoie une fois par jour, à une heure tirée au hasard, un petit
message public à deux relais Nostr de la ligne Garenne (même éteinte) : sa version de nabz et le
modèle de sa carte électronique, rien d'autre, sous un numéro qui change chaque jour. Le relais
voit l'adresse IP de la box, comme pour tout envoi sur Internet. La page Système, section
**Compter les lapins**, permet de changer d'avis ; confier le lapin à quelqu'un d'autre efface la
réponse. Voir [Ce que le lapin envoie](envois.md).

**Journée internationale du lapin** : chaque année, le quatrième samedi de septembre (la
prochaine : le samedi 25 septembre 2027), le lapin fête la Journée internationale du lapin, aux
heures de chant des anniversaires : il danse aux couleurs de la carotte, dit une phrase (avec un
serveur de messages ; une nouvelle chaque année) et garde une lueur orange et verte sur ses
lumières du haut toute la journée. S'il a une famille dans la Garenne, il la salue la première
fois qu'il la fête ce jour-là : chaque lapin danse un instant, à son réveil s'il dort. C'est
allumé par défaut sur chaque lapin ; la ligne Anniversaires l'éteint, ou remplace la phrase par
un message à soi. Voir [La Journée
internationale du lapin](anniversaires.md#la-journée-internationale-du-lapin-120).

**Telegram : l'aide à distance** : `/mettreajour`, `/relancer` et `/journal` marchent aussi sur
Telegram, avec les mêmes règles que par message privé Nostr : seulement si **Permettre l'aide à
distance** est allumé (un seul interrupteur pour les deux, dans la ligne Garenne, qui doit être
allumée), pour tout compte associé (comme `/redemarrer`), `/mettreajour` et `/relancer` confirmées
par un bouton **Oui, …** dans les 2 minutes, `/journal` une fois par minute au plus, Telegram et
Nostr ensemble. Chaque action est notée dans la ligne Garenne avant d'être demandée, avec le nom du
compte suivi de « (Telegram) ». Les trois commandes entrent dans le menu du bot. Voir [L'aide à
distance](telegram.md#laide-à-distance-120).

**Recaler les oreilles par message** : la commande `/recaler` (« Remettre les oreilles droites »
dans le menu du bot) fait ce que fait le geste Recaler les oreilles : chaque oreille fait un tour
complet, comme au démarrage, puis revient à sa place de repos. Par Telegram et par message privé
Nostr, pour toute la famille, sans le droit de redémarrer, une fois par minute au plus. Le lapin
répond « Je refais un tour de chaque oreille, puis je les remets droites. » quand le tour commence
vraiment ; endormi, il demande d'abord de le réveiller (`/reveiller`) ; pendant une radio ou un son,
de l'arrêter d'un appui sur sa tête ; occupé autrement (il parle ou écoute), de réessayer plus tard.
Il faut le pilote des oreilles de nabz 1.14 : avec un plus ancien, le lapin répond qu'il ne sait pas
encore remettre ses oreilles droites à distance et demande de le mettre à jour (page Système). Voir
[Les gestes](interface-web.md#les-gestes).

## 1.19.0

**Messages** : les derniers messages reçus se retirent de la liste, un par un (**Retirer**) ou tous
ensemble (**Tout retirer**), après confirmation. Un message retiré n'est jamais redit, même si le
serveur le présente de nouveau ; son son reste dans le lapin jusqu'à deux jours, comme avant.

**Automatisations** : la ligne dit quand le lapin a envoyé un événement pour la dernière fois, et
s'il est bien arrivé (reçu, refusé par l'automatisation, adresse injoignable, pas de réponse à
temps) ; un envoi raté s'affiche en avertissement. Le bouton **Envoyer un essai** envoie tout de
suite un événement `test` et dit ce qu'il est devenu : reçu, ou l'erreur renvoyée, avec son code.

**Aide à distance** : `/journal`, envoyé au lapin en message privé Nostr (pas sur Telegram),
renvoie les dernières erreurs du lapin (les avertissements et les erreurs de ses services, sur 24
heures, les vingt plus récents, adresses IP et MAC, e-mails et jetons masqués), pour comprendre de
loin un lapin qui ne fait plus ce qu'on attend, quand personne sur place n'a de terminal. Comme
`/mettreajour` et `/relancer` : seulement si **Permettre l'aide à distance** est allumé, pour les
personnes qui peuvent redémarrer le lapin, et chaque demande est notée dans la ligne Garenne. Voir
[L'aide à distance](garenne.md#laide-à-distance). Le lapin répond d'abord qu'il lit son journal,
puis envoie les erreurs dans un second message ; une demande par minute au plus.

**Interface** : un thème de plus, **VT323**, du nom de sa police à pixels : un écran à
phosphore ambre des années 80 avec la mise en page d'un Minitel, texte ambre sur fond noir, verre
bombé et lignes de balayage, titres en double hauteur avec un curseur, boutons en touches de
clavier, le dessin du lapin en ambre (ses LED gardent leurs couleurs). Il se choisit dans le menu
**Thème**, comme Psyché (voir [L'interface web](interface-web.md#le-cadre)).

**Interface** : un autre thème, **Aqua**, inspiré de la couleur Pantone de l'année 2027, PANTONE
14-4812 Aqua Splash, dans une ambiance méditerranéenne : blanc chaulé, turquoise, terracotta,
sable. Sa version jour et sa version nuit suivent le réglage clair ou sombre de l'appareil ; tous
ses contrastes atteignent le niveau AA. Il se choisit aussi dans le menu **Thème** (voir [Le thème
Aqua](interface-web.md#le-thème-aqua)).

**Radios** : le lapin vérifie l'adresse d'une radio chaque fois qu'il la joue, plus seulement
quand elle est ajoutée. Il cherche lui-même l'adresse IP de son nom, la vérifie, et ne se connecte
qu'à elle ; il suit lui-même les redirections, vérifiées de même. Un nom de l'Internet qui
pointerait plus tard vers la maison (« rebinding DNS ») n'y mène plus le lapin. Une radio de la
maison est acceptée si son adresse le dit (une adresse IP de la maison, un nom `.local`, `.lan`,
`.home`… ou sans point) ; un nom de l'Internet mène à l'Internet seulement, même tapé à la main :
une radio de la maison ajoutée sous un nom de l'Internet est à ajouter de nouveau avec son adresse
IP ou son nom local. La même règle vaut pour les chapitres des livres audio et les sons lus à une
adresse par un service ; un son demandé par une application tierce ne mène jamais à la maison.
Voir [Radios](radios.md#quand-le-lapin-joue-une-radio).

**Son** : l'Opus se joue (crate symphonia-opus, en Rust sûr, dans le processus de décodage
confiné comme les autres formats) : les podcasts en Opus sont téléchargés, au lieu d'être
refusés.

## 1.18.0

**Horloge** : l'annonce des heures se choisit, comme sur le Nabaztag d'origine : l'heure
seulement, ou l'heure avec une petite phrase au hasard, comme pynab (le réglage par défaut). Le
bouton **Écouter** la fait entendre tout de suite, avec sa petite musique. « Quelle heure
est-il ? » suit le même choix (PR #27, merci à sgillott).

**Sons** : **Tester** le volume et **Écouter** un son disent de réveiller le lapin s'il dort, au
lieu d'annoncer un son qu'il ne jouait pas.

## 1.17.2

**Démarrage** : la carte SD est lue par morceaux de 1 Mo au lieu de 128 Ko (une règle udev,
`read_ahead_kb`). Le démarrage attend surtout la carte : 155 Mo lus, la carte occupée 65 s sur les
115 premières secondes. Mesuré sur un Pi Zero W : démarrage 52,5 s puis 48,3 s, nabz lancé 2,5 s
plus tôt, réseau en ligne 4,3 s plus tôt. Appliqué au démarrage qui suit la mise à jour. Et la
vérification du noyau disponible (page Système), lancée par DietPi juste après le démarrage, passe
au plus bas pour le processeur et la carte (`nice`, `ionice`) : environ une minute de processeur
sur un Pi Zero W.

**Telegram** : le menu des commandes est renvoyé dès que Telegram répond, s'il n'a pas pu l'être
au démarrage (nabz n'attend plus le réseau depuis la 1.17.0) ; il manquait jusqu'au démarrage
suivant.

## 1.17.1

**Lecteur de tags** : correctif de la 1.17.0. nabd-rs n'attendant plus PostgreSQL, il démarrait
avant les pilotes du lapin : la carte son et le lecteur NFC (`/dev/nfc0`) arrivaient une ou deux
secondes trop tard. Le lapin ne lisait plus ses tags, et la page Système ne donnait plus son
modèle. nabd-rs attend maintenant ce qu'annoncent les overlays du lapin (`dtoverlay=` de
config.txt) : la carte son, les oreilles, le lecteur NFC ou RFID ; jusqu'à 90 s après l'allumage au
plus, et pas du tout sur un lapin sans ces overlays (simulé, qemu). Un pilote chargé sans sa puce
(l'overlay cr14 de l'image sur une carte 2019 sans lecteur) n'est pas attendu. Le gain de démarrage
de la 1.17.0 reste : nabd est prêt dès que ses pilotes le sont.

**Image Zero W** : l'image Zero W de la 1.17.0, retirée (rien ne s'allumait sur un vrai lapin), est
refaite. La partition de démarrage y est de nouveau montée avant `local-fs.target`, comme en 1.16.3 :
le montage à la demande (`x-systemd.automount`) est retiré, c'est le seul changement de la 1.17.0
qui touchait l'ordre de démarrage de nabboot (les LED du démarrage). Il ne concernait que les
images, pas les lapins mis à jour.

## 1.17.0

**Le mariage dans la Garenne** : la famille a des rôles, voir [La Garenne](garenne.md#se-marier).

- **Un couple et ses lapereaux** : **Demander en mariage** forme un couple, dans un nouveau
  terrier, avec un nom de famille tiré au hasard (« des Carottes », « du Trèfle »…) ;
  **Accueillir un lapereau** donne un code à recopier sur un autre lapin, sans famille ni
  conjoint : ce lapin naît dans la famille, qui joue une berceuse. Huit lapins au plus, le couple
  compris. Un lapereau qui se marie quitte le terrier de ses parents et reste leur lapereau dans
  l'arbre de la famille.
- **Un seul champ « Accepter un code »** pour le mariage, la naissance et le béguin : le lapin qui
  donne le code a choisi, celui qui l'accepte apprend pourquoi s'il ne peut pas.
- La rubrique Famille de la ligne Garenne suit la situation du lapin (sans famille, en couple,
  parent seul, lapereau, famille d'avant), avec une colonne **Rôle**, **Changer le nom ou la
  date**, **Divorcer** (celui qui divorce quitte le terrier, l'autre garde le terrier, le nom et
  les lapereaux), **Quitter le terrier**, et **Ne plus l'attendre** pour un lapin sans nouvelles
  depuis trois mois (il revient s'il écrit de nouveau).
- **L'arbre de la famille** (replié, en listes) : grands-parents, parents, lapereaux, et les
  lapereaux de ceux qui ont fondé leur famille. Des noms seulement.
- **Au fond du pré**, rubrique repliée : jusqu'à trois **béguins** avec des lapins d'autres
  familles ; chaque soir, vers le coucher du soleil (l'heure décalée au hasard, jusqu'à une
  demi-heure, pour ne pas dire la ville), une oreille du béguin frémit, sans un son. L'interface
  et les messages de la famille ne les montrent jamais, ni aux personnes autorisées.
- **Les noces** : chaque année, le jour du mariage, le lapin les fête par la ligne
  [Anniversaires](anniversaires.md#les-noces-117), qui les montre avec le vœu (noces de trèfle,
  de luzerne…) ; la ligne Garenne dit les prochaines. Un mariage Mastodon a ses noces s'il est
  fait depuis la 1.17.
- **Un seul conjoint** : un lapin marié sur Mastodon ne se marie pas dans la Garenne, et un lapin
  marié dans la Garenne ne répond pas aux demandes Mastodon (le silence vaut refus ; voir
  [Le protocole Mastodon](protocole-mastodon.md#avec-la-garenne-117)). Chaque ligne dit où
  divorcer d'abord.
- Nouvelle commande `/famille` ; `/pense`, `/fairedanser` et `/partager` nomment le rôle de chacun.
- **Compatibilité** : un lapin en 1.16 se marie toujours avec un lapin en 1.17 (il voit une
  famille d'avant). Une famille d'avant de deux lapins passés en 1.17 devient un couple ; à trois ou
  plus, elle reste comme avant. Le protocole gagne le livret de famille (kind 10935) et des
  messages d'appairage qu'un lapin 1.16 ignore : voir [Le protocole de la Garenne](protocole-garenne.md).
- Base : migration `0022_kin` (ses dates en millisecondes ; le nom et la date du mariage écrits
  par nabz seul, sur demande de la ligne) ; au retour à la 1.16.3, rôles, arbre et béguins sont
  ignorés (et retrouvés au retour en 1.17), le lapin redevient une famille d'avant.
- **Donner le lapin** (« Oublier le Wi-Fi et éteindre ») : la note dit que la famille de la
  Garenne suit le lapin.

**Un démarrage plus court.** Le lapin ne fait plus attendre son démarrage par ce qui ne lui sert
pas à ce moment-là ; d'après les mesures de la 1.16.3, nabd-rs devrait être prêt une quinzaine de
secondes plus tôt. Le détail, les mesures et les raisons sont dans
[Le temps de démarrage](dev/demarrage.md#1170).

- **PostgreSQL démarre sans les scripts en Perl de Debian** : il était prêt en 0,4 s, mais
  `pg_ctlcluster` faisait durer son démarrage 14 à 15 s sur un Pi Zero W. Un générateur systemd
  du paquet lance directement le serveur de chaque cluster ; il suit seul un changement de version
  de PostgreSQL ou un cluster recréé, et laisse à `pg_ctlcluster` tout cluster qui n'est pas fait
  comme d'habitude. `pg_ctlcluster` marche comme avant ; le journal de PostgreSQL est maintenant
  dans `journalctl -u postgresql@17-main`.
- **nabd-rs n'attend plus la base** : il démarre avec ses réglages par défaut et prend la langue,
  la couleur du battement et les autres réglages dès que PostgreSQL répond.
- **nabz n'attend plus le réseau** : chaque service qui en a besoin réessaie seul, comme quand le
  Wi-Fi est coupé.
- **nabzctl appelle directement le psql de PostgreSQL**, sans le programme intermédiaire de Debian
  (1,4 s par appel sur un Pi Zero W, contre 0,1 s).
- **Un processus de PostgreSQL en moins** (la réplication logique, inutile sur le lapin), pour un
  lapin neuf (image 1.17.0 ou `install.sh`) ; le paquet ne change pas les réglages de PostgreSQL
  d'un lapin mis à jour (voir
  [Déployer à la main](dev/deployer-a-la-main.md#postgresql--réglages-pour-le-pi-zero)).
- **Image** : la partition `/boot/firmware` est montée à la première lecture au lieu de retenir
  tout le démarrage ; la bannière SSH de DietPi (`dietpi-motd`) et `epmd` (NabBlockly) ne se
  lancent plus au démarrage. Sur un lapin mis à jour, la bannière passe seulement à la priorité
  la plus basse.
- **Plafonds de mémoire retirés** : les `MemoryMax=` des unités de nabz et des applications
  tierces n'avaient aucun effet sur un Pi Zero W (son microprogramme coupe ce contrôle du noyau).
  Ils sont retirés, Zero 2 W compris, et le contrat des
  [applications tierces](applications-tierces.md) ne les demande plus.

## 1.16.3

**Les images de carte SD** : deux images neuves, sur la base de la 1.16.2 (même code) : celle du
Raspberry Pi Zero W (`nabz-1.16.3-dietpi-trixie-armv6-….img.xz`) et celle du Raspberry Pi Zero 2 W
(`nabz-1.16.3-dietpi-trixie-armv7-….img.xz`). Un lapin installé avec l'une d'elles démarre
directement en 1.16.3, sans passer par une longue mise à jour depuis la 1.5.0 ou la 1.9.2. L'image
du Zero 2 W est validée par des propriétaires de lapins qui la font tourner ; la documentation et
les README pointent maintenant vers ces images. Rien ne change pour un lapin déjà installé.

## 1.16.2

**Radios** : les radios qui envoient leur AAC en trames ADTS de MPEG-2 (Catalunya Ràdio, Catalunya
Informació et les autres radios de la CCMA, entre autres) jouent enfin : le lapin n'en tirait que
des bribes, puis s'arrêtait. Le décodeur symphonia passe de la 0.5 à la 0.6.1, qui reconnaît
toutes les variantes de ces trames. Un HE-AAC reste joué sans sa partie SBR (son un peu étouffé),
comme avant.

## 1.16.1

**Lecteur NFC** : le pilote st25r391x (notre fork, branche nabz) reçoit quatre corrections, essayées
sur un lapin : l'oscillateur du lecteur est jugé sur son état réel (plus les dizaines de « Failed
to turn oscillator on » par heure dans le journal du noyau), les interruptions sont relues avant
d'abandonner une attente, l'attente de la réponse d'un tag passe de 5 à 1 ms, et la parité est
rétablie après une trame envoyée sans elle. Rien ne change dans l'interface ; la mise à jour
recompile le pilote sur le lapin.

## 1.16.0

**Les radios du monde entier et les radios favorites** : voir [Radios](radios.md).

- Nouvelle page **Trouver une radio** (lien sous la liste de la ligne Radio) : des milliers de
  radios du monde entier, de l'annuaire IPRD, à chercher par nom ou genre, par thème (quatorze
  thèmes, d'Actualités et débats à Radios locales) et par pays ; **Écouter** la fait jouer au
  lapin, **Ajouter** la met dans la liste. Le lapin essaie chaque radio avant de la jouer ou de
  l'ajouter, jamais sur le réseau de la maison ; un nom déjà pris est numéroté (« FIP 2 »).
- Le lapin garde une copie de l'annuaire (environ 5 Mo), faite à la première visite de la page,
  pays par pays (celui de l'interface d'abord), puis une fois par mois ; **Mettre à jour
  l'annuaire** la refait tout de suite. L'annuaire d'avant reste entier pendant une copie et si
  elle échoue.
- **Favorite**, à côté d'une radio : autant de favorites que vous voulez, en tête de la liste, de
  `/radio` et des tags NFC ; la voix et le geste « radio » jouent la première favorite.
- Base : migration `0020_radio_directory` ; au retour à la 1.15.2, les favorites et l'annuaire
  sont ignorés, les radios reprennent l'ordre de leur ajout.

**Partager un tag dans la Garenne** : voir [Partager un tag](garenne.md#partager-un-tag-116).

- Une radio, un podcast, un livre audio ou une chorégraphie se partage avec un lapin de la
  famille, ou avec toute la famille : bouton **Partager avec la famille** sous un tag lu dans la
  page Tags NFC, ou commande `/partager` par message privé (quoi, lequel, à quel lapin ; une
  question à une seule réponse n'est pas posée, `/partager fip` cherche dans les quatre listes).
- Le lapin qui reçoit fait un clin d'œil rose, sans son (rien s'il dort) ; la page Lapin le
  signale, et la rubrique **Reçu de la famille** de la page Tags NFC le met sur un tag, retenu
  par le lapin, après une question si le tag sert déjà ; sans lecteur NFC, **Ajouter à mes
  radios** (podcasts, livres audio, chorégraphies). Un nom déjà pris propose « FIP (Léo) » ; un
  livre absent du catalogue dit quoi faire et attend.
- Rien d'autre ne voyage (ni webhook, ni IFTTT, ni extinction) ; une adresse du réseau de la
  maison n'est ni envoyée ni acceptée, une adresse de podcast avec un mot de passe n'est pas
  envoyée. Une radio ou un podcast reçu de la famille est lu par Internet seulement, jamais sur
  le réseau de la maison, ni par un nom, ni par une redirection.
- Base : migration `0021_tag_offers` (table `nabwarrend_offer`, trois colonnes de
  `nabwarrend_config`, et la colonne `elsewhere` de `nabpodcastd_feed`, qui marque un podcast
  reçu de la famille) ; revenir à la 1.15.2 reste possible, la migration inconnue est seulement
  signalée.

**Corrections**

- Un cadeau (« je pense à toi », chorégraphie, partage) au même lapin moins d'une minute après le
  précédent n'est plus envoyé pour rien : la réponse demande d'attendre une minute.
- Le flux d'un podcast tapé dans la carte, qui peut être sur le réseau de la maison, ne peut
  plus mener au lapin lui-même (`localhost`, ses propres adresses), ni directement ni par une
  redirection : la carte le dit en rouge (« Le flux mène au lapin lui-même… »).
- Pour les développeurs : une adresse sur le web n'a plus qu'une règle (`nabtags::valid_url`),
  comme un nom montré tel quel (`nabtags::valid_label`, avec la seule liste des caractères
  invisibles, `nabtags::invisible`, et `nabtags::clean_label` pour un texte venu d'ailleurs) et
  la règle réseau d'une adresse (`nabweb_settings::address::allowed`, un seul résolveur gardé,
  `nabhttp::GuardedResolver`), pour nabz et nabweb-rs. La copie de l'annuaire des radios et
  celle du catalogue de LibriVox partagent leur boucle (`services::copy`), leurs pages leur
  recherche (`pages::search`).

## 1.15.2

**Correction** (nabz #26)

- Une mise à jour pouvait encore revenir à l'ancienne version sur un Pi Zero 2 : nabd-rs,
  relancé juste avant nabz, ouvre le matériel avant d'écouter, et nabz, qui ne l'attendait pas,
  s'arrêtait une fois. nabz attend maintenant nabd-rs jusqu'à 30 secondes à son démarrage.

## 1.15.1

La 1.15.0 n'a pas été publiée : sa fabrication sur GitHub s'est arrêtée sur un test de
nabd-rs qui ne passait pas en root. La 1.15.1 contient toute la 1.15.0 ci-dessous, avec ce test
corrigé ; rien ne change sur le lapin.

## 1.15.0

**L'enceinte Bluetooth** (issue #4) : voir [Enceinte Bluetooth](enceinte-bluetooth.md).

- Un téléphone appairé joue sa musique par le lapin, comme par une enceinte Bluetooth : le son
  passe par nabd-rs, comme une radio (graves et aigus, **Arrêter**, clic sur la tête, qui met
  aussi le téléphone en pause) ; le volume du téléphone s'applique. Les alertes et le réveil
  attendent la fin de la musique ; l'heure du coucher l'arrête ; pendant le sommeil, un téléphone
  qui relance la musique réveille le lapin le temps de la musique.
- Une ligne **Enceinte Bluetooth** dans la page Services, rubrique Maison, éteinte par défaut :
  **Allumer** (BlueALSA s'installe la première fois), **Appairer un téléphone** (le lapin visible
  2 minutes, la LED du bas bleue, un son quand c'est fait), la liste des téléphones appairés (4 au
  plus) avec **Oublier**, **Éteindre**. Le nom Bluetooth est celui du lapin, « Nabaztag » par
  défaut ; le nom que donne un téléphone n'est affiché que sur la page, jamais écrit dans un
  journal.
- Le lapin redevient **invisible** après chaque fenêtre d'appairage : `nabz-bt` le vérifie auprès
  de la puce (défaut vu à l'essai : visible alors que BlueZ disait le contraire). L'accueil au
  retour à la maison et l'enceinte marchent ensemble.
- Protocole : la ressource `bluetooth:` de nabd-rs ([PROTOCOL.md](../PROTOCOL.md)), la question
  `hide` de `nabz-bt`.

**Automatisations** (n8n, Node-RED, Home Assistant sans MQTT, Make…)

- **Page Connexions**, nouvelle ligne **Automatisations** : le lapin envoie ses événements à
  l'adresse d'un webhook (appui sur la tête, tags NFC, gestes, retour à la maison, alertes de la
  pièce, endormissement et réveil), en JSON, chacun signé (HMAC-SHA256, avec l'heure, pour refuser
  un envoi rejoué plus de 5 minutes après, et un identifiant pour écarter un doublon) ; un envoi
  par événement, dans les 5 secondes, sans nouvelle tentative. Enregistrer une adresse, ou
  permettre les commandes, allume la ligne. Voir [Automatisations](automatisations.md).
- Nouvelle adresse du lapin, `POST /api/command`, protégée par un jeton (montré une seule fois,
  régénérable), éteinte au départ : les mêmes commandes que MQTT (dormir, oreilles, chorégraphie,
  podcast, tai chi, humeur, météo, dire un texte, redémarrer si la ligne l'autorise), des réponses
  en JSON, 30 requêtes par minute au plus avec le jeton (de mauvais jetons ne bloquent pas le bon),
  pour nginx seulement.
- Deux workflows n8n à importer (annoncer un e-mail important, un double-clic sur la tête qui
  allume une lampe) et un exemple curl.
- Les commandes de MQTT et de l'adresse sont lues et faites par le même code
  (`nabz-rs/src/control.rs`) ; le journal ne nomme plus que la commande, jamais le texte à dire.
- Le webhook des automatisations et celui des tags NFC n'appellent jamais le lapin lui-même
  (`localhost`, `127.0.0.1`, son adresse sur le réseau de la maison, le lien local), par un nom
  comme par une adresse : la même règle que l'essai des radios.
- Réglages dans la table `nabautomationsd_config` (migration 0019), gardés par la sauvegarde.
  Retour à la 1.14 possible : elle ne lit pas cette table.

**Nostr : le lapin écrit, la famille se fait des cadeaux, l'aide à distance**

- **Les alertes** : le lapin écrit lui-même, en message privé, aux personnes autorisées dont la
  case **Reçoit les alertes** est cochée (décochée par défaut) : une nouvelle version de nabz,
  un service qui s'arrête sans cesse (nommé par sa ligne de la page Services), l'air de la pièce
  trop sec ou trop humide, quand le lapin le dit. Chacune se coche dans la ligne Garenne, et part
  une fois par événement. Voir [La Garenne](garenne.md#les-alertes).
- **Des cadeaux dans la famille** : `/pense` envoie un « je pense à toi » (un son, le nez qui
  bat en rose) à un lapin de la famille ou à tous ; `/fairedanser` leur envoie une chorégraphie
  à danser (une minute au plus). Un lapin joue au plus un cadeau par membre de la famille et par
  minute ; un lapin qui dort, pas connecté ou pas encore en 1.15 ne les voit pas.
- **L'aide à distance**, désactivée par défaut : l'interrupteur **Permettre l'aide à distance**
  de la ligne Garenne permet aux personnes qui peuvent redémarrer le lapin de lancer sa mise à jour
  (`/mettreajour`) et de relancer un de ses services (`/relancer`), chacun confirmé par OUI, rien
  d'autre ; la ligne
  montre les cinq dernières actions. Voir [L'aide à distance](garenne.md#laide-à-distance).
- `/etat` donne aussi la date d'installation de la version de nabz.
- **Piloter le lapin depuis la maison** (un script, Home Assistant) sans ouvrir de port, avec
  une clé à part : voir [La Garenne](garenne.md#piloter-le-lapin-depuis-la-maison-sans-port-ouvert).
- Pour le développement : migration 0018 (`nabwarrend_help`, colonnes d'alertes et d'aide) ; un
  retour à la 1.14.1 la laisse en place et la signale seulement. Nouvelles unités
  `nabz-aide-distance.path` et `.service`.

**Radios**

- Ligne **Radio** de la page Services : **Renommer**, à côté d'une radio, change son nom ; son
  adresse reste, et ses tags NFC la jouent toujours. Voir [Radios](radios.md#ajouter-une-radio).
- Une radio ajoutée est d'abord essayée (10 secondes au plus, les en-têtes seulement) : une adresse
  qui ne donne pas un son (une page web, une liste de lecture) est refusée, en disant de coller
  l'adresse du direct ; une adresse injoignable aussi. Une radio d'une autre machine de la maison
  est acceptée, une adresse du lapin lui-même non ; une radio SHOUTcast (« ICY 200 OK ») aussi.
  Un nom ou une adresse déjà dans la liste est refusé avant l'essai, et un refus garde ce qui a
  été tapé (un renommage refusé reste un renommage).
- Telegram et Nostr : `/radio`, `/podcast`, `/danse`, `/taichi`, `/humeur` et `/meteo` seul,
  pendant le sommeil, répondent « Le lapin dort : réveille-le d'abord (/reveiller). », comme
  `/morceau` et la page ; avant, le bot disait « En direct ! » ou « C'est parti ! » et rien ne
  jouait. MQTT et l'adresse des automatisations refusent de même (code `asleep`).
- « Dormir » par Telegram, Nostr, MQTT ou l'adresse des automatisations arrête aussitôt la
  musique d'un téléphone, comme la voix.

**Messages**

- Quand le serveur de messages a une sonnette, la relève régulière n'est plus qu'un
  secours, au plus une fois toutes les 15 minutes ; le lapin relève aussi à chaque connexion à un
  relais de la sonnette, et revient à son intervalle si un message arrive sans coup de sonnette
  ([La sonnette](messages.md#la-sonnette)).

**Corrections**

- **nabd-rs** : juste après un paquet `ears`, l'état du lapin (`gestalt`) donnait « position
  unknown » environ 1,5 s ; il donne maintenant la position où vont les oreilles, et « unknown »
  seulement quand nabd-rs ne la connaît pas (oreille bougée à la main, recalage). Voir
  [PROTOCOL.md](../PROTOCOL.md#paquets-gestalt-test-config-update-et-shutdown).
- **nabd-rs** : un MP3 qui commence par une grande balise ID3v2 (une pochette de 8 Ko) est joué,
  depuis un fichier comme depuis un flux (radio, podcast) ; test ajouté (pynab restait muet, PR
  #505).
- Pour les développeurs : la lecture bornée d'une réponse HTTP (au plus tant d'octets) n'existe plus
  qu'une fois, dans la crate `nabhttp`, pour nabz, nabweb-rs et `meteofrance` ; un test de
  nabweb-rs qui échouait parfois (« Text file busy ») ne l'est plus : ses faux outils sont écrits
  par un autre processus.

## 1.14.1

**Corrections** (nabz #26)

- nabz pouvait s'arrêter une fois au démarrage, quand le Wi-Fi annonçait sa connexion (ou après un
  réglage enregistré à ce moment-là) ; il repartait 5 secondes plus tard. Sur un Pi Zero 2, cela
  faisait revenir la mise à jour à l'ancienne version. nabz attend maintenant d'être prêt avant
  d'écouter ces annonces.
- Après un retour à l'ancienne version, le réglage du chien de garde
  (`/etc/systemd/system.conf.d/nabz-chien-de-garde.conf`) restait, et le journal de la mise à jour
  le signalait (« non retiré ») : il est maintenant retiré, puis remis s'il était là avant.

## 1.14.0

**Des gestes à votre main**

- **Page Lapin**, rubrique **Gestes**, nouvelle partie **Si le lapin vous comprend mal** : une
  sensibilité aux inclinaisons et une aux tapotements, chacune Faible, Normale (le réglage
  d'origine) ou Forte ; **Inverser gauche et droite**, pour une carte montée autrement ;
  **Revenir au réglage d'origine**, après confirmation. Les choix valent aussitôt, sans redémarrer.
  Voir [Interface web](interface-web.md#les-gestes).
- **nabd-rs** : à Faible, une inclinaison compte à partir de 25°, tenue 0,6 s, et une tape
  au-delà de 500 mg ; à Forte, 15° tenus 0,3 s, et 300 mg, toujours au-dessus des secousses des
  oreilles et du son (261 mg au plus, mesurés). Normale garde les seuils de la 1.12. Inverser
  échange `tilt_left` et `tilt_right` pour tous les services. Nouveau slot `"gesture_tuning"` du
  paquet `config-update` (voir [PROTOCOL.md](../PROTOCOL.md#paquets-gesture_event)).
- Réglages dans la table `nabd_gesture_tuning` (migration 0016), gardés par la sauvegarde. Retour
  à la 1.13 possible : elle ne lit pas cette table.
- Nouvelle action de geste **Recaler les oreilles** : chaque oreille refait le tour du démarrage,
  puis revient à sa place ; commande `#` du pilote des oreilles, mis à jour (tagtagtag-ears 1.1).
  Voir [Interface web](interface-web.md#les-gestes).

**Corrections**

- **Page Lapin, rubrique Pièce** : la chaleur du lapin lui-même est écartée. Pendant une musique,
  son amplificateur chauffait le capteur de 1,7 °C en 6 minutes (mesuré) ; la température de la
  pièce garde maintenant sa dernière valeur sûre pendant un son et les 10 minutes qui suivent, et ne
  monte jamais de plus de 0,5 °C par quart d'heure. Graphiques, « Maintenant », alertes et annonce
  suivent ; les mesures brutes restent dans l'historique (migration 0017).
- **Page Lapin, rubrique Pièce, l'historique** : sur un téléphone, le graphique est dessiné à sa
  taille (texte lisible, heures toutes les 6 heures, jours en abrégé) ; les étiquettes des seuils
  ne se chevauchent plus, ni celles des heures au bord droit. La période choisie (7 jours) reste
  après un enregistrement de la carte. Un lecteur d'écran lit le résumé une seule fois. Un
  navigateur sans `:has` (iPhone avant iOS 15.4) montre les deux graphiques, chacun sous son titre,
  sans les boutons 24 heures / 7 jours qui n'y faisaient rien.
- **Page Lapin, rubrique Pièce** : pas d'alerte tant que l'horloge du lapin n'a pas été réglée
  par le réseau (ses heures, donc celles du sommeil, sont inconnues). Une horloge remise en arrière
  ne retarde plus les alertes, et les mesures datées dans le futur sont effacées et ne sont pas
  tracées. « Une fois par jour au plus » compte les jours du calendrier : une alerte le soir et une
  autre juste après minuit restent possibles (documenté, inchangé).
- **Pour les services** : la file de nabd-rs garde 1000 paquets en attente au plus ; au-delà, le
  paquet est refusé (`QueueFull`, voir [PROTOCOL.md](../PROTOCOL.md)) : un service qui envoie sans
  fin ne remplit plus la mémoire du lapin.
- **Pour les contributeurs** : la fonction qui fixe le umask des tests de nabzctl n'existe plus
  que dans les tests (fonctionnalité `test-support`) : le nabzctl livré ne l'a plus.

## 1.13.0

**Des livres audio de LibriVox**

- **Page Services**, rubrique Infos, nouvelle ligne **Livres audio**, désactivée au départ : le
  lapin lit des livres du domaine public enregistrés par les bénévoles de LibriVox. Activée, elle
  copie la liste des livres (une dizaine de minutes, puis une mise à jour par semaine), dans les
  langues choisies, la langue de l'interface par défaut. La ligne dit ce que le lapin contacte
  (librivox.org, archive.org) et où en est la copie. Voir [Livres audio](livres-audio.md).
- **Nouvelle page Livres audio** : chercher un livre dans la copie, sur le lapin (mots du titre
  ou de l'auteur, langue, genre, durée), l'ajouter à la bibliothèque (100 livres au plus), le
  lancer avec **Écouter**, le recommencer, le retirer ; les lecteurs et LibriVox sont remerciés.
- **Tags NFC**, nouvelle application **Livre audio** : posé sur le nez, le tag lance le livre là
  où il a été laissé, à quelques secondes près ; le lapin l'annonce de sa voix (« Le Comte de
  Monte-Cristo, chapitre 12, je reprends »), préparée par le serveur de messages, sinon par le
  son des livres interactifs. Le bouton de la tête le referme. Les oreilles changent de
  chapitre, comme pour les livres interactifs : la droite, le suivant ; la gauche, le précédent.
  Sur une carte avec accéléromètre, pencher le lapin aussi, quoi que dise la rubrique Gestes :
  vers votre droite (face à lui), le chapitre suivant ; vers votre gauche, le début du chapitre,
  ou le précédent dans ses dix premières secondes. Un livre ne démarre pas pendant le sommeil,
  et un livre en cours est refermé à l'heure du coucher. Le bouton **Faire un tag** de la
  bibliothèque choisit le livre sur la page des tags.
- **La minuterie** : la case **S'arrêter à la fin de chaque chapitre** de la ligne Livres audio,
  pour le soir. La bibliothèque dit où chaque livre a été laissé, chapitre et minute.
- **nabd-rs** garde les chapitres dans un cache (`/var/cache/nabz/livres/`, 50 Mo au plus,
  100 Mo toujours libres sur la carte SD) : le chapitre joue pendant qu'il se télécharge, une
  coupure du Wi-Fi ne s'entend pas tant que le téléchargement a de l'avance, et il reprend là où
  il s'était arrêté ; le chapitre suivant se télécharge à la fin du précédent. Nouveaux slots
  `"start"`, `"cache"`, `"preload"` d'un élément de `sequence`, et `"position"` des réponses
  `"canceled"` et `SoundError` (voir [PROTOCOL.md](../PROTOCOL.md)). La position est le son pris
  par aplay, moins ce qui attend encore dans son tube : le tube garde sa taille, tous les sons
  jouent aussi bien qu'en 1.12.
- **nabz** se présente à LibriVox avec le user agent `nabz/<version>` et l'adresse du projet,
  rien sur le lapin ni son propriétaire. Tables `nablibrivox_*` (migration 0015), gardées par la
  sauvegarde.

**Les services tiers**

- **Programme statique en flottants logiciels accepté** : l'installation depuis une adresse
  accepte un programme statique ARMv6 ou plus ancien, en flottants matériels (`armhf`) ou
  logiciels (`armel`). Un programme dynamique reste refusé. Voir [Applications
  tierces](applications-tierces.md#ce-que-le-programme-doit-faire).
- **Les sons d'un service restent sur le lapin** : un service dépose ses sons dans
  `$STATE_DIRECTORY/sons/` et les fait jouer par `"file:<chemin>"`, sur la socket Unix
  `/run/nabd-applis.sock` seulement. nabd-rs reconnaît le service à l'autre bout et ne lit que
  son dossier : sans lien symbolique, fichier ordinaire, 16 Mio au plus. Ailleurs (port TCP,
  autre programme), `file:` est un son introuvable. Voir
  [PROTOCOL.md](../PROTOCOL.md#les-sons-dun-service-tiers).

## 1.12.0

**Une action par geste** (nabz #8)

- **Page Lapin**, nouvelle rubrique **Gestes** : pour chaque geste (pencher le lapin vers votre
  gauche, vers votre droite, vers vous, loin de vous, le tapoter une fois, deux fois), une liste dit
  ce qu'il fait : dire l'heure, la météo du jour ou de demain, la qualité de l'air, lancer la radio
  (la première de la liste), jouer une humeur, faire le tai chi, dormir ou répondre comme le Gourou,
  les mêmes actions que les commandes vocales, ou dire la température de la pièce. Au départ, aucun
  geste ne fait rien. Chaque choix s'enregistre aussitôt. La rubrique montre en direct le geste
  reconnu, et ce que le lapin a fait ; sans accéléromètre, elle le dit. Voir [Interface
  web](interface-web.md#les-gestes).
- **nabd-rs** fait l'action lui-même, quand le lapin est au repos : les services reçoivent
  l'`asr_event` de la commande vocale du même mot. Un geste fait pendant que le lapin joue, écoute
  ou dort ne fait rien, et rien n'est mis en attente ; dans les 5 secondes qui suivent une action,
  un autre geste ne fait rien non plus (un double tapotement ne compte qu'une fois). Réglages dans
  la table `nabd_gesture` (migration 0013), gardés par la sauvegarde. Voir
  [PROTOCOL.md](../PROTOCOL.md#paquets-gesture_event).

**La température et l'humidité de la pièce** (nabz #9)

- **Page Lapin**, nouvelle rubrique **Pièce**, après l'Horloge : la température et l'humidité
  mesurées chaque minute par le capteur de la carte (Si7020 ou Si7021), le mot de l'air (sec,
  agréable, humide), l'historique sur 24 heures et 7 jours, la correction (la température d'un
  thermomètre de la pièce et, s'il l'affiche, son humidité ; −7,7 °C d'origine) et des alertes
  « trop sec » et « trop humide », éteintes au départ, dites à voix haute une fois par jour au
  plus. Le haut de la page montre la mesure et le bouton **Dire la température** ; un geste peut
  aussi la faire dire. Unité de la météo (°F si choisie). Une carte sans capteur le dit, en une
  ligne. Voir [Interface web](interface-web.md#la-pièce).
- **nabd-rs** lit la puce une fois par minute, sans gêner les oreilles ni l'accéléromètre ; son
  chauffage reste coupé. Une mesure absurde (trame vide, température hors de −10 à 70 °C sur la
  carte) est écartée. Au démarrage, il lit ses réglages jusqu'à y arriver : de 5 secondes en 5
  secondes d'abord, puis de plus en plus espacés, une minute au plus. La mesure est dans la réponse
  à `gestalt` (`hardware.climate`, `null` sans capteur). Voir
  [PROTOCOL.md](../PROTOCOL.md#le-capteur-de-la-pièce).
- **nabz** garde l'historique 8 jours (table `nabd_climate_reading`, migration 0014, hors de la
  sauvegarde), dit les alertes, et `/etat` sur Telegram ajoute la ligne « Pièce ». Les phrases
  de l'air sont des voix préparées par le serveur de messages. Page Système : « Capteur de
  température : Oui / Non ».
- **Page Lapin, correction** : pendant les 45 premières minutes, le lapin chauffe encore ; la page
  refuse alors la température tapée et dit d'attendre. Chaque erreur s'affiche sous son champ. «
  Revenir au réglage d'origine » demande une confirmation. Tant que les phrases des alertes ne sont
  pas prêtes, un lien **Régler** mène au serveur de messages.

**Corrections**

- **Page Système** : quand l'outil de mise à jour ne peut pas être lancé, la page le dit en une
  phrase (« Le lapin ne peut pas vérifier les versions publiées : son outil de mise à jour manque.
  Réinstaller nabz le répare. ») avec un lien vers l'aide sur l'installation, au lieu de montrer
  l'erreur brute ; le détail va au journal.
- **Paquet** : la licence du modèle des commandes vocales (`LICENCE-MODELE.md`, CC BY-NC 4.0)
  est installée avec lui, dans `share/kws`.
- **Page Services, Accueil** : l'adresse Bluetooth d'exemple est `00:00:5E:00:53:2A`, une
  adresse réservée à la documentation.
- **Pour les contributeurs** : les tests de nabzctl ne dépendent plus du umask de la machine
  (la CI de la forge les lançait avec umask 000, et 16 tests échouaient).

## 1.11.0

**Un lapin dessiné qui suit le vrai** (nabz #6, #24, merci à sgillott)

- **Pages Lapin et Chorégraphies** : un vrai rendu du Nabaztag remplace le dessin au trait ; ses
  oreilles tournent dans le sens et à la vitesse des moteurs. La page Lapin suit le lapin en
  direct : ses LED, leurs pulsations et ses oreilles en mouvement. Une même pulsation demandée de
  nouveau ne repart plus du noir. Peu de charge sur le Pi : un relevé toutes les 50 ms pour toutes
  les pages ouvertes, 4 pages au plus. Voir [Interface web](interface-web.md).

**Les commandes vocales, sans rien installer** (nabz #3)

- **Paquet** : le modèle des commandes vocales y est maintenant, sur tous les lapins (Zero 2 W
  compris) : appui long sur la tête, puis « quelle heure », « météo », « radio »… Il est sous
  licence CC BY-NC 4.0, entraîné sur des voix de synthèse seulement ; son corpus est publié à
  part (release `corpus-voix-1`). Voir [Commandes vocales](commandes-vocales.md).

**Chien de garde et alimentation**

- **Chien de garde** : le lapin redémarre seul s'il se fige (le minuteur matériel du Raspberry Pi,
  réarmé par systemd). Voir [Installation](installation.md).
- **Alimentation** : nabd-rs compte les baisses de tension ; la page Système et `/etat` sur
  Telegram les affichent, avec la cause probable.

**Un lapin sans lapin** (pour le développement)

- **nabd-rs** tourne sur du matériel simulé (`--simulated`) : bouton, oreilles, lecteur de tags,
  son et LED ; l'image démarre sous qemu, avec le réseau. Voir
  [Sans lapin](dev/sans-lapin.md).

**Corrections**

- **Podcasts** : les adresses données par un flux passent par la même garde que l'interface web
  (adresses locales derrière NAT64 ou 6to4 refusées).
- **Wi-Fi** : sans périphérique Wi-Fi (pas encore apparu), nabz-wifi l'attend au lieu de
  redémarrer en boucle.

**Les gestes de l'accéléromètre** (nabz #8)

- **nabd-rs** : l'accéléromètre de la carte du lapin devient une entrée. Pencher le lapin à
  gauche, à droite, en avant ou en arrière puis le redresser, ou le tapoter une ou deux fois : les
  services abonnés à `gesture` reçoivent un `gesture_event` ; les autres ne voient aucun
  changement. Un lapin posé un peu de travers apprend sa position de repos et se penche depuis
  elle ; un appui sur le bouton, les oreilles qui tournent et les sons ne font pas de geste ; rien
  quand le lapin dort. `gestalt` dit l'accéléromètre (`hardware.accelerometer`). Voir
  [PROTOCOL.md](../PROTOCOL.md#paquets-gesture_event).
- **Lapin simulé** : `nabzctl sim gesture tilt_left` (ou `tilt_right`, `tilt_forward`,
  `tilt_back`, `tap`, `double_tap`) fait le geste, comme le paquet `sim`.

**Confier ce lapin** (issue #7)

- **Page Système**, partie Alimentation : **Confier ce lapin…** oublie tous les réseaux Wi-Fi et
  leurs mots de passe (ceux de NetworkManager, et ceux des anciens fichiers de wpa_supplicant et
  de DietPi), puis éteint le lapin. Chez son nouveau propriétaire, il ouvre son point d'accès,
  dont la page donne le nom, comme au premier jour. Le reste ne change pas (services, ville,
  comptes reliés, messages programmés). Refusé pendant une mise à jour, une restauration ou une
  sauvegarde. Voir [Confier le lapin à quelqu'un
  d'autre](wifi.md#confier-le-lapin-à-quelquun-dautre).

## 1.10.1

**Les radios, une liste à elles** (nabz #5)

- **Ligne Radio** (page Services, rubrique Infos) : ajouter une radio (son nom, l'adresse de son
  direct), la retirer, l'**Écouter** et l'**Arrêter** ; une aide pour trouver l'adresse d'une
  radio, avec celles de Radio France. Avant, une radio n'existait que sur un tag NFC : sans lecteur
  NFC, pas de radio. Voir [Radios](radios.md).
- **Telegram** : `/radio` propose les radios de la liste, par leur nom.
- **Commande vocale « radio »** : la première radio de la liste ; sans radio, le son d'échec (elle
  ne faisait rien).
- **Tags NFC** : un tag Radio choisit sa radio dans la liste ; une radio retirée laisse ses tags
  sans radio (ils jouent le son d'échec), après confirmation.
- **Mise à jour** : les radios des tags existants rejoignent la liste, avec le nom que leur donnait
  `/radio` ; les tags continuent de jouer leur radio. Un retour à la 1.10.0 garde les tags et leurs
  radios.

**Corrections**

- **nabd-rs** : pendant que les oreilles bougent (coucher, réveil), l'état du lapin est donné tout
  de suite, avec leur dernière position connue ; il attendait la fin du mouvement, jusqu'à 6 s.
- **Mise à jour du système** : le contrôle quotidien de la version du noyau ne relit les listes
  d'apt qu'une fois au lieu de deux (DietPi coupe le cache d'apt) : une minute de processeur de
  moins par jour sur un Pi Zero W.
- **Pilotes de la carte** : après le redémarrage sur un nouveau noyau, l'ancien n'est plus annoncé
  « remplacé au prochain démarrage » dans le journal.

## 1.10.0

**Quel est ce morceau ? (expérimental)**

- **Le lapin reconnaît la musique** : à la demande (bouton de la ligne « Quel est ce morceau ? »,
  double appui sur sa tête, ou `/morceau` sur Telegram), il écoute 10 secondes et dit le titre et
  l'artiste du morceau. Désactivé par défaut ; seule une empreinte du son part chez Shazam, un
  service non officiel. Un historique des morceaux reconnus dans la ligne, avec le lien vers leur
  page chez Shazam ; pas de pochette, qui serait chargée chez Apple. Voir
  [Quel est ce morceau ?](morceau.md).
- **nabd-rs** : un paquet `song_signature` qui enregistre 10 secondes et rend leur empreinte au
  format de Shazam, sans que le son quitte nabd-rs. Voir [PROTOCOL.md](../PROTOCOL.md).

**Démarrage plus court, pilotes recompilés une seule fois.**

- **netplan** : le NetworkManager de Raspberry Pi lançait `netplan generate` à chaque démarrage
  (16 s sur un Pi Zero W), alors que nabz n'a aucun fichier netplan. Sans fichier `.yaml`, celui
  de nabz rend la main tout de suite ; sinon, c'est le vrai qui travaille. Sur un Pi Zero W, le
  démarrage passe de 58,7 à 46,1 s et le Wi-Fi se connecte 12 s plus tôt. Voir
  [Démarrage](demarrage.md).
- **Pilotes de la carte** (Debian 13 Trixie) : après une mise à jour du noyau, une mise à jour de
  nabz ne les recompile plus pour l'ancien noyau, qui ne démarrera plus : 9 min de gagnées sur un
  Pi Zero W.

**Les pilotes de la carte depuis nos forks : son, lecteur NFC, lecteur RFID** (Debian 13 Trixie)

- **Lecteur RFID CR14** (carte de 2019) : nabd-rs lit ses tags, comme pynab. Son pilote vient de
  notre fork, corrigé après une revue (retrait sûr, écriture jamais rejouée, blocs système
  protégés). Pas encore essayé sur une carte de 2019.
- **Lecteur NFC** : le pilote ne se bat plus avec le module `nfc` du noyau (sa classe s'appelle
  maintenant `st25r391x`), se retire proprement, et l'oscillateur échoue beaucoup moins souvent.
  Une écriture de tag refusée par le pilote n'arrête plus le lecteur.
- **Son** : le pilote du codec (wm8960) est celui du noyau, au lieu d'une copie ; le mélangeur
  (mixerd) démarre avec la carte son au lieu de démarrer avant elle. L'ancien réglage du micro
  par défaut, hors plage (`capture-base=90`), devient 39.

**La mise à jour du système du lapin, sans risque pour ses pilotes** (Debian 13 Trixie)

- **Noyau bloqué** : le noyau du Raspberry Pi ne se met plus à jour avec le reste du système ; il
  ne passe qu'à un correctif d'une série que cette version de nabz connaît (6.18), et seulement
  si les pilotes (son, oreilles, lecteur de tags) compilent d'abord pour lui. Un lapin déjà en
  avance reste où il est.
- **Un bouton** : page Système, section Mise à jour, **Mise à jour du système du lapin** quand un
  correctif est là (10 à 15 minutes sur un Pi Zero W), puis **Redémarrer maintenant**. Si les
  pilotes ne compilent pas, rien ne change et la page le dit ; une coupure de courant est défaite
  ou finie au démarrage suivant. Une nouvelle série attendra une version de nabz. Voir
  [Mise à jour](mise-a-jour.md#la-mise-à-jour-du-système-du-lapin).

**Un bouton Arrêter sur la page Lapin, et une interface mieux traduite en anglais**

- **Arrêter** : pendant que le lapin joue quelque chose (une radio lancée par un tag, un
  podcast…), la page Lapin montre un bouton **Arrêter**, qui fait comme un appui sur sa tête. Il
  disparaît une fois la lecture arrêtée. Voir [Interface web](interface-web.md).
- **Étapes de la mise à jour traduites** : la fenêtre « Mise à jour en cours » dit chaque étape
  dans la langue de l'interface au lieu de recopier le journal en français, et ne montre plus les
  lignes du journal entre deux étapes ni après un échec. La plus longue dit ce qu'elle fait :
  « Presque fini : le lapin reconstruit ses pilotes (son, oreilles, lecteur de tags). Cela peut
  prendre jusqu'à 30 minutes : ne le débranchez pas. » Pendant la mise à jour vers la 1.10.0
  elle-même, les cinq premières étapes restent en français : c'est encore l'ancienne version qui
  les affiche. Voir [Mise à jour](mise-a-jour.md).
- **Portail Wi-Fi** : un téléphone réglé dans une autre langue que le français ou l'anglais voit
  le portail en anglais (il le voyait en français).
- **« Go to sleep »** : en anglais, le bouton « Put to sleep » de la page Lapin devient « Go to
  sleep ». En français, « Endormir » devient « Dormir », comme dans Telegram.
- **Dormir, Réveiller** : la page attend que le lapin ait fini de bouger les oreilles (quelques
  secondes) ; elle ne dit plus, à tort, qu'il a mis trop de temps à répondre.
- **nabd-rs** : un paquet `stop`, qui arrête ce que joue le lapin comme un clic sur sa tête. Voir
  [PROTOCOL.md](../PROTOCOL.md).

## 1.9.3

**Restaurer une sauvegarde depuis la page Système, et un démarrage plus court.**

- **Restaurer sans SSH** : page Système, section Sauvegarde, **Restaurer une sauvegarde…**. On
  choisit le fichier, on coche la case qui dit ce qui est remplacé, et le lapin vérifie l'archive,
  la restaure, puis redémarre ; au moindre problème, rien ne change. Voir
  [Interface web](interface-web.md).
- **Passer à une nouvelle carte** : un pas à pas, de la sauvegarde de l'ancien lapin à la
  restauration sur le neuf. Voir [Installation](installation.md#passer-à-une-nouvelle-carte).
- **Sauvegarde** : elle garde aussi le canal du micro et les basses et aigus. Voir
  [nabzctl](nabzctl.md).
- **Démarrage plus court** : PostgreSQL et nginx n'attendent plus le réseau, ifupdown-pre ne fait
  plus attendre udev pour rien, `nabzctl recover` ne lance plus qu'un psql au lieu de quatre, et
  les tâches de maintenance (dpkg, logrotate) ne se rattrapent plus au démarrage mais un quart
  d'heure après. Sur un Pi Zero W, nabd était prêt en 59,9 s au lieu de 68,1 s avec les deux
  premiers réglages ; le reste se mesure sur le lapin.
- **Pas de fausse alerte au démarrage** : nabd laisse une minute au Wi-Fi pour avoir son adresse
  avant d'allumer la LED du problème de connexion.
- **Bus de la carte à 400 kHz** : le lecteur NFC et le son passent sur un bus quatre fois plus
  rapide (`dtparam=i2c_arm_baudrate=400000` dans `config.txt`, au démarrage suivant), et le lecteur
  NFC occupe beaucoup moins le processeur. Voir [Démarrage](demarrage.md).
- **Pilotes corrigés** (image, Debian 13 Trixie) : le lecteur NFC (st25r391x) et les oreilles
  (tagtagtag-ears) viennent de nos forks des pilotes de Wulfaz, corrigés après une revue : un tag
  piégé ne peut plus écrire hors des tampons du noyau, plus d'interblocage, une charge moyenne qui
  ne compte plus l'attente du lecteur ; des oreilles qui gardent leur position après un dépassement
  et dont les compteurs ne débordent plus. Les corrections sont proposées à Wulfaz.
- **Textes dans la langue du lapin** : les phrases de l'accueil et le vœu d'anniversaire par
  défaut sont en anglais sur un lapin réglé en anglais (celles que vous avez changées restent).
- **Garenne** : un lapin déjà marié dit pourquoi il ne peut pas accepter un autre code, et comment
  faire entrer un autre lapin dans sa famille.
- **Telegram** : le pas à pas a ses captures d'écran. Voir [Telegram](telegram.md).

## 1.9.2

**Une image pour le Raspberry Pi Zero 2 W.**

- **Image Zero 2 W** : les lapins équipés d'un Raspberry Pi Zero 2 W ont leur image de carte SD
  (`nabz-1.9.2-dietpi-trixie-armv7-….img.xz`), à côté de celle du Zero W. Une fois installé, c'est
  le même nabz, avec les mêmes mises à jour. **Elle n'a pas encore été essayée sur un lapin**,
  seulement dans un émulateur (qemu). Voir
  [Quelle image pour quelle carte](installation.md#quelle-image-pour-quelle-carte).
- **Correction** : c'est le fork f-laurens de pynab, d'où vient nabz, qui faisait pulser la LED du
  bas en cyan ; pynab, comme le premier Nabaztag, la faisait pulser en violet. Le choix « Cyan
  (comme pynab) » de la rubrique **Lumière** s'appelle maintenant « Cyan ». Merci à f-laurens.

## 1.9.1

**Le battement de cœur violet, et une adresse facile à retenir.**

- **Battement de cœur** : au repos, la LED du bas du lapin pulse en **violet**, comme le premier
  Nabaztag de la marque Violet et pynab (le fork f-laurens, d'où vient nabz, la faisait pulser en
  cyan). La couleur se choisit sur la page Lapin, rubrique **Lumière** : violet, cyan, bleu, vert, rose, blanc, ou une
  autre couleur. L'orange et le rouge restent les signaux d'un problème de connexion. Voir
  [Interface web](interface-web.md).
- **`http://nabaztag.local/`** : en plus de son nom à lui (`nabaztag-123.local`), le lapin répond
  à `nabaztag.local`. Avec plusieurs lapins à la maison, le premier allumé le garde, les autres
  restent joignables par leur nom. Voir [L'adresse du lapin](interface-web.md#ladresse-du-lapin).

## 1.9.0

**Une interface pensée pour quelqu'un qui découvre.** Chaque écran a été parcouru pas à pas comme
le ferait une personne novice, puis vérifié pour l'accessibilité (WCAG 2.2 AA, outil axe-core) :
lecteur d'écran, malvoyance, daltonisme, téléphone.

- **Chaque action répond** : « Enregistré. », ou le message de la ligne juste à côté du bouton ;
  une erreur reste affichée jusqu'à « Fermer ». Une saisie refusée n'est plus effacée.
- **Accueil au retour à la maison** (nouveau nom de l'accueil par le téléphone) : il s'allume dès
  le premier téléphone ajouté ; l'adresse Bluetooth s'écrit comme on veut (espaces, tirets, sans
  séparateur) ; la ligne explique comment vérifier que ça marche. Voir
  [Accueil au retour à la maison](accueil.md).
- **Messages** : le destinataire est à choisir (plus de « Tous les lapins » par défaut, et une
  confirmation pour l'envoi à tous) ; un message programmé qui tomberait pendant le sommeil du
  lapin est refusé, avec les heures possibles. Voir [Messages](messages.md).
- **Page Lapin** : « Endormir » passe en dernier ; une action demandée pendant le sommeil dit de
  réveiller le lapin au lieu de rester sans effet ; des liens mènent aux messages et à l'accueil.
- **Lisibilité** : contrastes renforcés dans les trois thèmes, champs et interrupteurs bien
  visibles, boutons plus grands au doigt, menu sur plusieurs lignes sur téléphone.
- **Mots** : erreurs en langage courant avec quoi faire, « Défaire les changements » au lieu d'un
  second « Annuler », une confirmation avant chaque suppression.
- **Et aussi** : le README et la page [Chorégraphies](choregraphies.md) montrent l'interface en
  captures d'écran ; la durée d'une chorégraphie s'écrit selon la langue de la page.

## 1.8.1

**`/etat` en dit plus, et plus juste.** Correctifs et ajouts à la commande `/etat` (Telegram et
Nostr) ; rien d'autre ne change.

- **Carte SD** : « 3.9 / 14.5 Go utilisés (27 %) », comptée comme DietPi la montre. L'ancienne
  ligne donnait l'espace libre en milliards d'octets (« 11.4 Go libres sur 15.6 ») et se lisait
  comme de l'espace occupé.
- **Nouvelles lignes** : l'adresse du lapin sur le réseau et son nom en `.local`, l'alimentation
  (« tension trop basse » quand le Pi la signale), l'heure synchronisée ou non, les services du
  système en panne, le système (Debian ou Raspbian) et le modèle de Raspberry Pi, et la dernière
  version de nabz publiée quand elle est plus récente. Voir [Telegram](telegram.md#létat-de-santé--etat).

## 1.8.0

**Le lapin parle à l'heure dite.** Il dit un message programmé à l'avance, accueille chacun par une
phrase à son retour, et prépare toutes ses voix tranquillement, à l'avance, pour n'avoir plus
besoin du serveur au moment de parler.

- **Voix préparées à l'avance** : les vœux d'anniversaire, les messages programmés et les phrases
  de l'accueil passent par un seul fabricant, qui demande au serveur de messages une voix à la
  fois, au plus 10 par heure et 30 par jour (la moitié de ce que le serveur accorde, le reste
  pour les textes dits tout de suite), et réessaie plus tard si le serveur est indisponible. Les
  voix restent sur la carte SD, hors des sauvegardes de `nabzctl backup` : le lapin les refait
  d'après leurs textes. La ligne Anniversaires indique « Vœu prêt », « voix en préparation… » ou
  « sans serveur de messages ». Voir [Anniversaires](anniversaires.md#le-vœu) et
  [nabzctl](nabzctl.md#sauvegarder).
- **Message programmé** : la ligne Messages a une rubrique « Faire dire par ce lapin, plus
  tard » (date, heure, ton, texte, puis **Programmer**), avec la liste des messages qui
  attendent, leur origine et l'état de leur voix. Sur Telegram et par Nostr,
  `/programmer demain 9h Bonjour mamie !` demande le ton, puis `/programmes` liste ceux de la
  personne et les annule. Vingt au plus attendent, un an à l'avance au plus. Si la voix n'est
  pas prête à l'heure, le lapin sonne un carillon et bouge oreilles et lumières ; la veille, la
  liste et la messagerie préviennent. Le lapin endormi le dit au réveil, le jour même ; le lapin
  redémarré sans Internet ne dit rien avant d'avoir retrouvé l'heure. Voir
  [Messages](messages.md#faire-dire-un-message-plus-tard) et
  [Telegram](telegram.md#faire-dire-un-message-plus-tard-18).
- **Accueil vocal** : après le geste, le lapin peut dire une phrase (« Te revoilà, Léa ! ») :
  une case par personne, ses phrases et des phrases pour tout le monde (trois proposées), avec
  `{prénom}`. Le lapin tire une phrase dont la voix est prête, jamais deux fois de suite la même.
  Le serveur de messages ne sait jamais quand quelqu'un rentre : les voix sont fabriquées quand
  les phrases changent, et le retour ne lui demande rien. Voir
  [Accueil](accueil.md#dire-une-phrase).
- **Garenne** : un message Nostr envoyé avant l'autorisation de la personne est ignoré (à une
  minute près) : il suffit de le renvoyer. Le message NIP-17 d'une personne qui n'est pas dans
  la liste laisse une ligne « people: message ignored: unknown sender » dans le journal, avec le
  début de sa clé, une fois toutes les dix minutes au plus. Voir
  [Garenne](garenne.md#les-personnes-autorisées-à-écrire-au-lapin).
- **Installation** : pas de nouvelle image de carte SD ; l'image de la 1.5.0 sert de base, puis
  « Mettre à jour » amène la 1.8.0. Voir [Installation](installation.md#télécharger-limage).

## 1.7.0

**Le lapin répond.** Les personnes de la Garenne le commandent depuis leur application Nostr, la
météo se demande pour n'importe quelle ville et n'importe quel jour, les messages arrivent
quelques secondes après leur envoi, et les anniversaires sont chantés à l'heure.

- **Commandes par Nostr** : les personnes autorisées dans la ligne Garenne commandent le lapin
  depuis leur application Nostr, comme sur Telegram : `/aide`, `/oreilles`, `/meteo`,
  `/dormir`, `/reveiller`, `/taichi`, `/humeur`, `/danse`, `/podcast`, `/radio`, `/message`. Le
  lapin **répond** (NIP-17, ou NIP-04 à qui écrit depuis Damus) ; quand il propose une liste,
  on répond par le numéro, une fois. Une case **Peut redémarrer et éteindre le lapin** sur
  chaque personne ouvre aussi `/etat`, `/redemarrer` et `/eteindre`, confirmés par « OUI » dans
  les deux minutes (tout autre texte reçoit « Réponds OUI ou NON. »). Une commande inconnue
  reçoit une réponse au lieu d'être lue à voix haute ; un autre texte est lu comme avant, et le
  premier de chaque personne reçoit « Je le dis à voix haute. /aide pour mes commandes. ». Une
  personne fait dire cinq textes par heure au plus. Chaque réponse va aux seuls relais de sa
  destinataire : les autres personnes ne voient pas à qui le lapin écrit. Les réponses sont en
  français. Voir [Garenne](garenne.md#les-personnes-autorisées-à-écrire-au-lapin).
- **La météo d'ailleurs, un jour donné** : `/meteo Moscou dimanche`, sur Telegram comme par
  Nostr, répond par écrit « Moscou (Russie), dimanche 13 décembre : neige faible, de −8 à
  −3 °C. », jusqu'à 9 jours à l'avance, puis le lapin la dit s'il est inscrit sur un serveur de
  messages. Les grandes villes étrangères s'écrivent aussi en français (Londres, Pékin,
  Moscou…) ; sans pays écrit, le lapin préfère une ville de son propre pays ; une ville introuvable
  reçoit trois noms proches, et une ville qui existe dans plusieurs pays une ligne pour choisir
  (« Ce n'est pas le bon ? /meteo Rome, États-Unis »). La réponse est dans la langue du lapin.
  `/meteo` seul ne change pas. Voir [Telegram](telegram.md#la-météo-dailleurs-un-jour-donné-17).
- **Messages dits tout de suite** : un serveur de messages qui a une **sonnette** prévient le
  lapin dès qu'un message pour lui est prêt, par des relais Nostr ; le lapin le relève aussitôt
  au lieu d'attendre la relève suivante. Rien à régler : le lapin s'en sert seul quand son
  serveur la propose, la relève régulière reste le secours. Le serveur apprend la clé Nostr du
  lapin (celle de sa Garenne) ; les relais voient l'heure des coups de sonnette, jamais le
  texte. Voir [Messages](messages.md#la-sonnette).
- **Anniversaires à la bonne heure** : le lapin attend d'être à l'heure avant de chanter, et
  suit l'horloge même si elle change ensuite ; il ne chante plus à une mauvaise heure. Voir
  [Anniversaires](anniversaires.md#les-heures-de-chant).
- **Textes dits l'un après l'autre** : les textes que le lapin fait dire par le serveur (texte
  d'une personne de la Garenne, commande Dire de [MQTT](mqtt.md), météo d'ailleurs) passent par
  une seule file : quatre au plus attendent leur tour (au-delà, « Le lapin en dit déjà
  d'autres : réessaie dans un moment. »), un texte qui attend depuis plus de dix minutes n'est
  plus dit, et la voix d'un texte est attendue cinq minutes au lieu d'une (deux pour MQTT).
  MQTT ne refuse plus un texte pendant qu'un autre est dit. Voir
  [Messages](messages.md#les-textes-dits-sur-demande).
- **Telegram** : `/radio` joue une des radios des tags NFC (deux radios du même nom sont
  précédées de leur site) ; `/danse`, `/podcast` et `/radio` acceptent un numéro ou un nom
  (`/danse 2`, `/radio fip`). L'aide est la même que par Nostr. Voir
  [Telegram](telegram.md#la-radio).
- **Interface** : la ligne Messages dit « Inscrire » et « Inscrit sous le nom … » au lieu
  d'« Enrôler » et « Enrôlé ».
- **Moins de mémoire** : les sons des messages sont écrits sur la carte au fil du
  téléchargement, au lieu d'être gardés en mémoire (jusqu'à 5 Mio), et un téléchargement
  abandonné ne laisse rien derrière lui. Les réponses de Météo-France sont lues jusqu'à 256 Kio,
  sans suivre de redirection (le jeton reste chez Météo-France).
- **Serveur de messages ([nabz-voix](../nabz-voix/README.md))**, pour son administrateur : la
  sonnette ([nabz-voix](../nabz-voix/README.md#la-sonnette)) ; relais `ws://` acceptés seulement
  à la maison ; fichier de clé Nostr refusé s'il est lisible par d'autres, écrit d'un coup ; une
  clé Nostr par lapin ; dépendances verrouillées avec leurs empreintes. **À changer dans
  `config.yaml`** : `nostr.cle` devient `nostr.fichier_cle` (variable
  `NABZ_VOIX_FICHIER_CLE_NOSTR`) ; l'ancien nom, s'il est rempli, empêche le serveur de
  démarrer.

## 1.6.0

**Plus juste au quotidien.** Un accueil qui attend qu'on ait passé la porte, la Garenne avec les
relais qui demandent une authentification, un micro que le lecteur NFC ne brouille plus, des
tags d'extinction faciles à retrouver.

- **Accueil par le téléphone moins pressé** : un téléphone qui revient n'est compté à la maison
  qu'après avoir été vu sans interruption pendant 30 secondes (deux réponses de suite à 30 s au
  moins l'une de l'autre). L'accueil, et le réveil du lapin endormi, ne se jouent plus quand on
  est encore dans le couloir de l'immeuble ; ils viennent environ une minute après la première
  réponse. Un raté pendant l'attente remet le compte à zéro. Les départs ne changent pas. Voir
  [Accueil](accueil.md#comment-ça-marche).
- **Garenne : relais avec authentification (NIP-42)**. Un relais qui demande au lapin de prouver
  sa clé (souvent pour lire les messages privés) reçoit une réponse signée par la clé du lapin ;
  une fois l'authentification acceptée, les abonnements et l'état qu'il avait refusés lui sont
  renvoyés, et aussi ceux qu'il refuse ensuite (une fois chacun). Ces relais conviennent
  désormais. Voir [Garenne](garenne.md#les-relais).
- **Micro gauche plus propre** (pynab #413) : le lecteur NFC des cartes 2022 cesse de chercher
  les tags pendant une commande vocale et pendant une prise de la vérification du micro (son
  champ brouillait le micro gauche), et reprend aussitôt après, même en cas d'erreur. Un tag
  déjà sur le nez n'est pas compté deux fois ; un tag posé pendant la pause est vu à la fin.
  Voir [Micro](micro.md#ce-que-fait-la-page-en-coulisse).
- **Tags NFC** : la rubrique « Éteindre le lapin avec un tag » montre les tags retenus qui
  éteignent ou redémarrent le lapin (vignette, nom de l'image, action, identifiant), pour
  retrouver le bon dans le tiroir. Un tag retenu peut recevoir un **nom** (« porte-clés
  bleu, tiroir de l'entrée »), gardé sur le lapin seulement. Voir [Tags NFC](tags-nfc.md).
- **Basses et aigus** : deux curseurs sous le volume (page Lapin), de −6 à +6 dB, pour tous les
  sons du lapin, appliqués aussitôt et gardés. Filtrés par nabd-rs (la carte son n'a pas de
  réglage de tonalité), sans saturation ; à 0, le son n'est pas touché. Voir
  [Interface web](interface-web.md#basses-et-aigus).
- **Installation** : un lien unique vers l'image de la 1.5.0
  (<https://github.com/herve-checkfirst/pynab-rs/releases/tag/v1.5.0> ; la 1.6.0 n'a pas
  d'image : l'image de la 1.5.0 sert de base, puis « Mettre à jour » amène la dernière version),
  une dernière étape « Mettre à jour » par la page Système, et un pas à pas de Raspberry Pi
  Imager en phrases simples. Voir [Installation](installation.md#télécharger-limage).
- Une page Histoire : le Nabaztag de 2003 à aujourd'hui, avec ses sources. Voir
  [Interface web](interface-web.md#les-pages).
- Documentation des contributeurs dans `docs/dev/` (architecture, modèle de sécurité, écrire un
  service, travailler sans lapin, fabriquer l'image, publier, déployer à la main) et
  `CONTRIBUTING.md`, en français et en anglais.
- `nabz-rs/batterie.sh` : la batterie complète des essais (hors image complète, bascules,
  Garenne : voir [La batterie](dev/batterie.md)) en une commande, étape par étape, avec un
  journal par étape.
- `nabz-rs/dev/compose.yaml` : compiler pour le lapin, lancer les tests avec PostgreSQL et
  ouvrir l'interface sans lapin, dans Docker.

## 1.5.0

**Installation sans rien connaître.** Une image de carte SD prête, essayée sur un vrai lapin :
on la grave, on branche le lapin, on choisit sa box depuis son téléphone, et c'est tout.

- **Image de carte SD** `nabz-1.5.0-dietpi-trixie-armv6-AAAAMMJJ-COMMIT.img.xz` : DietPi pour
  Raspberry Pi Zero W sous Debian 13 Trixie (noyau 6.18), avec nabz installé, les pilotes de la
  carte TagTagTag compilés et le Bluetooth préparé, sans rien d'unique (clés générées au premier
  démarrage). Fabriquée dans Docker par `nabz-rs/image/fabriquer-image.sh`, à partir de la 1.5.
  Voir [Installation](installation.md#installer-depuis-limage).
- **Premier démarrage** : sans Wi-Fi connu, le lapin ouvre le point d'accès `Nabaztag-<nnn>`
  (nabz-wifi) et son portail, où l'on choisit sa box. L'installation de DietPi reprend alors
  toute seule, même après une coupure de courant ; une animation montre qu'il travaille ; il
  redémarre une seule fois si un nouveau noyau le demande, et dit bonjour à la fin (15 à 20
  minutes). Nom `nabaztag-<nnn>.local` dès le début, pays France (Wi-Fi réglé pour la France,
  canaux 12 et 13 compris), heure de Paris, français, heure du réseau tenue.
- **nabblockly dans l'image**, arrêté par défaut (Connexions > nabblockly le démarre) : compilé
  avec l'Erlang de Trixie, sans droits root, sa distribution Erlang limitée au lapin lui-même.
- **Signes du nez** : rouge = le point d'accès attend qu'on choisisse sa box ; orange avec un son
  = le réseau choisi n'a pas Internet (après 3 minutes, le lapin rouvre son point d'accès et le
  portail dit pourquoi) ; rouge avec un son toutes les 30 secondes = l'installation a échoué.
- **Interface ouverte sans mot de passe**, comme pynab. Un mot de passe peut être choisi ou
  retiré dans la page Système (ligne « Mot de passe de l'interface »). L'interface ne s'ouvre
  qu'au nom du lapin (en `.local`, ou celui que donne la box) ou à son adresse IP : une page d'un
  autre site ne peut pas la piloter. Un bandeau « Installation en cours » s'affiche tant que
  DietPi s'installe ; les pages répondent pendant ce temps, parfois lentement.
- **SSH coupé par défaut.** Nouvelle section **Accès avancé (SSH)** de la page Système : activer
  SSH, choisir le mot de passe de `root` et `dietpi` (et `pi` sous Raspbian 11), coller une clé
  publique. Rien de cela n'est nécessaire pour se servir du lapin.
- **Mises à jour plus sûres et mieux expliquées** : la nouvelle version contrôle la base du lapin
  *avant* de s'installer (`nabweb-rs migrate --check`, code 3 = base refusée) ; après un échec, la
  page dit justement ce qui s'est passé (« est resté en », « est revenu à », retour en attente) ;
  une coupure d'Internet n'est plus prise pour un échec ; la recompilation des pilotes s'annonce
  (« préparation du son, jusqu'à 30 minutes, ne débranchez pas »). Une coupure de courant pendant
  une mise à jour est notée au redémarrage.
- **Journaux bornés** : logrotate installé, plus de journal des requêtes de nginx ; le journal de
  systemd est gardé d'un démarrage à l'autre, borné.
- **Chorégraphies** : bouton **Au hasard**, qui invente une chorégraphie (8 à 16 étapes, 5 à 15
  secondes, 2 ou 3 couleurs qui vont ensemble). « Remplacer ? » demande confirmation si la
  chorégraphie en cours a été retouchée ; le titre et le nom sont vidés pour ne pas écraser une
  chorégraphie enregistrée.
- **Page Services plus claire** : le même état « actif » ou « arrêté » sur chaque ligne,
  « Pas encore configuré » au lieu de « Pas enrôlé » (Messages), description du Sudoku
  raccourcie. Les interrupteurs (Gourou, Accueil par le téléphone, Garenne, MQTT) restent dans
  l'en-tête de la ligne, visibles sans la déplier.
- **Telegram** : sans compte associé, la ligne affiche « Dernière étape : associez votre compte
  Telegram » ; le code s'accompagne d'un bouton **Ouvrir le bot dans Telegram**.
- **Réglages par défaut** de chaque service dès l'installation (sur une base neuve, la météo
  tournait en rond), posés dans la base (migration `0007_settings`). Sur un lapin neuf, les
  messages sont relevés chaque minute. Un service en panne est relancé plus tard, les autres
  continuent.
- **Météo et qualité de l'air** : après un échec (pas encore de réseau), nouvel essai après 1, 2,
  4… minutes. Les descriptions anglaises de Météo-France sont reconnues (classes du fork de pynab
  de Wulfaz), ainsi que « Neige modérée », « Averses de pluie et neige », « Brouillard dense
  givrant » et « Orage avec grêle ».
- **Horloge** : un sommeil ou un réveil demandé par un autre moyen (Telegram, MQTT, `nabzctl`,
  une application) est gardé au lieu d'être défait dans la minute (comme le correctif de pynab
  19a9c78b). L'heure du réseau est reconnue aussi quand DietPi arrête timesyncd, sans bloquer
  le lapin. Fuseau lu dans `/etc/localtime` quand `/etc/timezone` manque (Debian 13).
- **Volume réglable sur un lapin neuf** : l'outil `nabz-volume` est livré.
- **Debian 13 Trixie** : `install.sh` compile les pilotes des forks de
  [Wulfaz](https://github.com/Wulfaz) portés au noyau 6 (épinglés) pour chaque noyau installé ;
  le crochet `nabz-pilotes` les recompile à chaque nouveau noyau. Raspbian 11 ne change pas.
  PostgreSQL 17 pris en charge.
- **Damus** écrit au lapin : la Garenne prend aussi les messages privés NIP-04 de Damus (des
  seules personnes autorisées). Le lapin publie un profil et ses relais ; sa clé s'affiche en haut
  de la ligne Garenne avec un bouton **Copier**. Voir [Garenne](garenne.md).
- Refonte interne : Nostr passe dans un socle commun de nabz, prêt pour d'autres services ; la
  Garenne en est le premier. Rien ne change entre lapins : un lapin 1.5.0 parle avec un lapin
  1.4.0. Voir [Nostr dans nabz](nostr.md).
- La documentation commence par un encadré « Pour commencer » et décrit l'Accès avancé (SSH) et
  le mot de passe oublié. Remerciements à Violet et à Olivier Mével, à Paul Guyot et aux
  contributeurs de pynab, à Wulfaz et à F. Laurens.

## 1.4.0

- **Garenne** (ligne du même nom, page Services, rubrique Messages ; arrêtée par défaut) : des
  lapins mariés en famille (huit au plus) par des relais Nostr publics, sans compte : une oreille
  bougée à la main sur l'un bouge sur les autres, un appui sur la tête fait un clin d'œil rose
  chez les autres, un bouton **Quitter la famille**. Le mariage se fait par un code de quatre mots
  (liste française de BIP-39), valable dix minutes, une seule fois ; une empreinte de trois mots
  de chaque clé permet de vérifier le bon lapin. Des personnes choisies (clé `npub`) écrivent au
  lapin en message privé Nostr (NIP-17) : `/oreilles G D`, ou un texte lu à voix haute par le
  serveur de messages (Damus, qui envoie encore l'ancien format NIP-04, n'est pas pris en charge).
  Messages chiffrés (NIP-44) et signés : les relais voient qui parle à qui et quand, jamais les
  oreilles, les noms ni les textes. La Garenne attend l'heure du réseau avant de démarrer. Relais
  par défaut : nos.lol, relay.primal.net, nostr.mom. La clé du lapin (`nabwarrend/etat/nostr.key`,
  0600) est dans les sauvegardes de nabzctl. Le mariage par Mastodon ne change pas. Voir
  [Garenne](garenne.md) et [Le protocole de la Garenne](protocole-garenne.md).

## 1.3.0

- **Accueil par le téléphone** (ligne du même nom, page Services ; désactivé par défaut) : le
  lapin reconnaît le retour des personnes de la maison à leur téléphone, par Bluetooth, sans
  appairage (Remote Name Request sur l'adresse classique du téléphone ; seule la réponse compte,
  le nom du téléphone n'est jamais gardé ni journalisé), et les accueille après une absence d'au
  moins 30 minutes (réglable), hors heures calmes : oreilles et lumières, tai chi, un son, ou
  une chorégraphie enregistrée, au choix pour chaque personne. Une demande à la fois, 2 s
  d'appel au plus, espacées : le Wi-Fi partage l'antenne. Option : dormir quand tout le monde
  est parti, se réveiller au premier retour. Un petit démon, `nabz-bt`, est seul à toucher la
  puce (utilisateur dynamique, une seule capacité, démarré à la demande, réservé à nabz). Le
  Bluetooth se prépare une fois, à la main (`/opt/nabz/share/nabz-bt/activer-bluetooth.sh`, puis
  redémarrage) : la mise à jour n'active rien. Voir [Accueil par le téléphone](accueil.md).
  Cadence radio constante (chaque téléphone toutes les 60 s ± 15 %, comptées depuis le début de
  chaque demande, qu'il soit là ou non ; 6 téléphones au plus), départ après trois ratés de
  suite (2 à 3 minutes). Vie privée : rien d'une personne n'est journalisé, aucun état n'est
  gardé plus de 24 heures en base, les sauvegardes n'en gardent aucun, pas d'historique.
- **Nouvelle interface web**, refaite sans bibliothèque (plus de jQuery, Bootstrap ni Popper) :
  pages Lapin, Services, Connexions, Tags NFC et Système, chaque service sur une ligne qui se
  déplie ; thèmes clair, sombre et Psyché ; polices embarquées (rien n'est chargé d'un site
  externe, sauf l'avatar Mastodon) ; lisible sur téléphone. Les traductions sont échappées par
  défaut. Voir [L'interface web](interface-web.md).
- **Sauvegarde depuis le navigateur** : bouton **Télécharger une sauvegarde…** de la page
  Système (mot de passe redemandé). L'archive est celle de `nabzctl backup`, produite au fil de
  l'eau (`nabzctl backup -`) ; une sauvegarde annulée ne laisse rien sur la carte SD, et une
  mise à jour attend la fin d'une sauvegarde. L'archive contient les secrets du lapin, dont la
  clé des sessions : à garder privée (si elle est perdue, changer le mot de passe de
  l'interface). La restauration reste en ligne de commande (`nabzctl restore`).
- **sudo** : les commandes que nabweb lance par sudo ont un environnement et un PATH fixés
  (`Defaults:nabweb env_reset, secure_path`) ; nabzctl n'utilise plus le PATH reçu.

## 1.2.0

- **Services** : une application tierce peut être un **service** qui tourne en continu (champ
  `"type": "service"` du manifeste, page web facultative), en plus des pages comme le Sudoku. Même
  bac à sable (utilisateur dynamique, système en lecture seule, PostgreSQL hors de portée…), avec
  Internet en IPv4 mais ni le réseau local, ni la boucle locale (SSH, nginx, PostgreSQL en TCP :
  nabd est joint par sa socket Unix `/run/nabd-applis.sock`), ni IPv6, et un redémarrage limité
  après une panne ; les noms se résolvent par des résolveurs publics fixes, Quad9 (`9.9.9.9`,
  `149.112.112.112`) et Cloudflare (`1.1.1.1`), dans un `resolv.conf` livré par nabz : le serveur
  DNS du lapin (la box, ou un résolveur local) est sur le réseau local ou la boucle locale,
  fermés à un service, et ses requêtes DNS ne passent donc ni par la box ni par un filtre local
  (AdGuard Home, Pi-hole) ; arrêté par défaut, démarré et arrêté depuis sa carte. Les pages ne
  sont plus relancées en boucle quand leur programme échoue (leur socket les relance). Voir
  [Applications tierces](applications-tierces.md).
- **Installer depuis une adresse** (page Services, interdite par défaut, à autoriser avec un
  avertissement et le mot de passe de l'interface ; refusé tant que PostgreSQL fait confiance à
  toute connexion locale) : l'adresse `https://` d'une publication signée par son auteur (Ed25519,
  le format des versions de nabz), celle d'un **service sans page** seulement (une page est servie
  sur la même origine que l'interface, où son JavaScript pourrait lire les réglages et agir au nom
  de l'utilisateur : les pages restent réservées aux applications livrées avec nabz, et nginx ne
  sert que celles-là) ; tout est vérifié avant d'écrire quoi que ce soit (signature, archive,
  chemins, manifeste, programme ARMv6 statique, adresses du lapin et du réseau local refusées) ;
  écran de confirmation avec l'empreinte de la clé, retenue à la première installation (une mise à
  jour signée par une autre clé, ou plus ancienne, est refusée ; une réinstallation avec une autre
  clé après désinstallation est signalée) ; installation par l'outil `nabweb-appli`, dans une unité
  à lui, unité écrite par nabz ; remise en ordre au démarrage après une coupure ; désinstallation
  complète. Le mot de passe est redemandé pour les actions qui donnent des droits (la page d'une
  application livrée est servie sur la même origine que l'interface). Pour les auteurs :
  `nabz-rs/exemples/publier-appli.sh` (signer), `nabweb-rs verify-appli` (vérifier comme le lapin)
  et le service d'exemple `nabz-rs/exemples/clignote`. PostgreSQL en « trust » est revérifié à
  chaque installation et à chaque démarrage d'une telle application ; la publication en attente est
  oubliée au début d'une nouvelle vérification ; les adresses des interfaces du lapin (son adresse
  sur le réseau local, son IPv6 publique) sont refusées comme source, même avec le réseau local
  permis. Voir [Installer depuis une adresse](applications-tierces.md#installer-depuis-une-adresse)
  et [Publier une application](applications-tierces.md#publier-une-application).
- **SSH** : une carte sur la page Information système montre le serveur SSH du lapin (Dropbear,
  script SysV, ou OpenSSH) et l'active (mot de passe redemandé) ou le désactive, avec une
  confirmation si une connexion SSH est ouverte. Voir [L'interface web](interface-web.md).
- **Paquets `info` de nabd** : la documentation du protocole est corrigée (signalé par une autrice
  de service tiers) : `tempo` compte des **dizaines de millisecondes** (comme pynab), pas des
  millisecondes ; les couleurs sont `rrggbb` (nabd-rs accepte aussi `#rrggbb` et `0xrrggbb`, à 6
  chiffres exactement), `null` ou `""` pour éteinte, ni palette 0-15 ni noms. nabd-rs **refuse**
  désormais une couleur invalide par une réponse d'erreur `MalformedPacket`, au lieu de l'afficher
  en noir sans rien dire ; un tempo démesuré ne bloque plus les infos ; les infos d'un service
  partent quand sa connexion se ferme ; une connexion pose au plus 64 infos. nabd-rs écoute aussi
  sur la socket Unix `/run/nabd-applis.sock`, pour les services tiers. Voir
  [PROTOCOL.md](../PROTOCOL.md).
- Mises à jour de nabz : les applications installées depuis une adresse ne sont ni arrêtées ni
  relancées, une installation en cours finit avant (verrou) ; une version qui livre une
  application du même nom qu'une application installée depuis une adresse est refusée ; un
  retour arrière vers une version d'avant la 1.2.0 arrête et désactive ces applications (elles
  restent installées). `nabweb.service` a un plafond de mémoire (`MemoryMax=96M`).

- **`nabzctl`**, le lapin en ligne de commande, à la place des scripts de pynab_cli : état et
  matériel (`state`), événements (`monitor`), tests des oreilles et des LED, sommeil et réveil,
  oreilles, fichiers de paquets du protocole (ceux de pynab_cli acceptés tels quels),
  redémarrage et arrêt ; sur le lapin, ou depuis un autre ordinateur par SSH (`--host`), sans
  ouvrir le port de nabd. En root sur le lapin : les services de nabz (état, démarrage, arrêt,
  redémarrage, dans le bon ordre), leurs journaux, le volume. Voir [nabzctl](nabzctl.md).
- **Sauvegarde et restauration complètes** (`nabzctl backup`, `nabzctl restore`) : la base, les
  dossiers écrits par les services (chorégraphies enregistrées, tags retenus, messages, vœux,
  épisodes des podcasts) et les réglages (clé et mot de passe de l'interface, point d'accès Wi-Fi)
  dans une seule archive, vérifiée en entier avant de toucher à quoi que ce soit ; un échec au
  milieu remet tout comme avant, l'ancienne base est gardée. Une coupure de courant pendant une
  restauration est défaite au démarrage suivant, avant les services (`nabzctl recover`). Le dump
  est joué par le propriétaire de la base, jamais en administrateur. Une sauvegarde d'un nabz plus
  récent est refusée (sauf `--force`). Un dump de pynab (`backup_pynab_db`) se restaure aussi :
  pour passer de pynab à nabz en gardant ses réglages. L'archive contient les secrets du lapin :
  la garder à l'abri.
- Installation d'un lapin neuf : la règle « peer » de PostgreSQL couvre aussi `pynab_restore`, la
  base d'une restauration de nabzctl en cours.

## 1.0.0

- **Applications tierces** : un contrat commun pour les programmes qui s'ajoutent au lapin avec
  leur propre page web (manifeste, unités systemd sans droits, page sous `/applis/<nom>/`
  protégée par le mot de passe de l'interface, carte générique sur la page Services). Voir
  [Applications tierces](applications-tierces.md).
- **Sudoku** : la première, livrée avec nabz et arrêtée par défaut. Grilles à solution unique
  sur trois niveaux, notes, indices ; le lapin suit la progression sur ses LED, baisse les
  oreilles à une erreur, fête la victoire, et un appui sur sa tête (pendant qu'une page du jeu
  est ouverte) révèle une case. Le chronomètre ne compte que le temps de jeu. Voir
  [Sudoku](sudoku.md).
- **Sécurité des applications tierces** : nginx ne leur transmet pas le cookie de session,
  retire leurs cookies et leurs redirections internes, et interdit leur affichage dans un
  cadre ; leur unité systemd ne voit que ses processus et ne joint en IP que le lapin ; un
  dossier ou un manifeste en lien symbolique est refusé.
- **Client nabd partagé** (`nabclient`, employé aussi par nabz) : une ligne de nabd de plus de
  64 Kio ferme la connexion ; l'état du lapin est suivi d'une connexion à l'autre.
- **Les données déménagent dans `/opt/nabz/donnees`** : les sons, les chorégraphies (celles des
  services et celles enregistrées), les tags retenus, les épisodes des podcasts et NabBlockly
  quittent `/opt/pynab`, où ils étaient mêlés au code Python de pynab. La mise à jour les
  déménage d'elle-même, une fois, sans les copier (propriétaires et droits gardés) ; rien ne
  change à l'usage. Prévoir la place libre d'une copie de ces données (souvent 300 Mo ou plus) :
  la sauvegarde faite par la 0.1.3 en garde une, pour un éventuel retour arrière. Voir
  [Le déménagement des données](mise-a-jour.md#le-déménagement-des-données).
  `/etc/pynab` et le site nginx `pynab` gardent leur nom : `/etc/pynab` contient la clé secrète
  et le mot de passe de l'interface, que `nabweb-rs` lit à ce chemin ; le site nginx de nabz a
  repris le nom de celui de pynab pour le remplacer, nginx n'acceptant qu'un seul site par
  défaut (`default_server`).
- **Retrait de Python** (`retrait-python.sh`) : `/opt/pynab` ne contient plus que du Python, et
  part en entier (sauf `comitup-callback.sh`, gardé tant que comitup est installé ou que
  `/etc/nabz-wifi.conf` l'appelle) ; le script refuse tant qu'il y reste une donnée. Voir
  [Installation](installation.md#retirer-python).
- **Django quitte le dépôt** : l'ancienne interface et le code Python de pynab n'y servaient
  plus que de référence ; les essais chargent désormais un instantané figé de la base d'un lapin
  installé avec pynab. Les sons et chorégraphies du dépôt sont regroupés dans `donnees/`. Rien
  ne change sur le lapin.

## 0.1.3

- **Signets des livres interactifs** : un livre laissé avant la fin reprend au début du chapitre
  où on l'a laissé, annoncé par l'introduction « signet » ; un appui sur le bouton pendant
  l'annonce repart du premier chapitre (pynab #121). Voir
  [Tags NFC](tags-nfc.md#les-livres-interactifs).
- **Podcasts** : le lapin suit jusqu'à 10 podcasts (carte Podcasts de la page Services),
  télécharge le dernier épisode de chacun, signale un nouvel épisode par ses LED, et le joue à
  la demande d'un tag NFC, de Telegram (`/podcast`) ou de Home Assistant (pynab #22). Voir
  [Podcasts](podcasts.md).
- **Formats audio** : le lapin jouait le mp3 et le wav ; il joue aussi l'AAC (`.m4a`, `.aac`),
  l'Ogg Vorbis et le FLAC, pour les podcasts comme pour les radios. L'Opus n'est toujours pas
  pris en charge. Par sécurité, le son est décodé dans un processus à part, sans droits : un
  fichier piégé n'arrête que ce son-là.
- **Tags sans cible** : un tag dont la cible manque (radio sans flux, webhook sans URL,
  chorégraphie non enregistrée, podcast retiré ou sans épisode) joue le son d'échec, quelle que
  soit son application.

## 0.1.2

- **Tag « Éteindre le lapin »** : une nouvelle application de tag NFC qui éteint ou redémarre
  le lapin (pynab #418).
- **Tags retenus par le lapin** : un tag que l'on ne peut pas écrire (verrouillé, en lecture
  seule, puce que le lapin ne sait pas écrire) peut être retenu par le lapin, par son identifiant
  (pynab #419). Voir
  [Tags NFC](tags-nfc.md).
- **MQTT et Home Assistant** : le lapin rejoint un broker MQTT, et Home Assistant le découvre
  comme un appareil (état, sommeil, oreilles, chorégraphies, tai chi, météo, texte à dire,
  bouton, tags NFC ; redémarrage si la carte l'autorise) ; pynab #423 et #453. Voir
  [MQTT](mqtt.md).
- **Tags « Chorégraphie »** : en 0.1.1, ils ne jouaient pas leur chorégraphie (le programme des
  services ne recevait pas ces tags). Corrigé.
- **Interface** : l'Accueil rassemble la configuration générale du lapin (langue et mot de
  passe, horloge, messages, Telegram, MQTT), les Services ce qu'il fait (Mastodon et
  nabblockly compris) ; la page Aide est dans le cadre des autres pages, à jour pour nabz ; le
  script d'autocomplétion de la carte Météo est servi par le lapin, plus par un site externe ;
  les deux emplacements vides de la page Services (radio et webhook, qui n'ont pas de carte)
  ont disparu.
- **Journal de mise à jour** : il est désormais dans `/var/lib/nabz/nabz-upgrade.log`. Dans
  `/var/log`, le RAMlog de DietPi le vidait chaque heure, parfois en pleine mise à jour, et à
  chaque arrêt.

## 0.1.1

Corrections, dont des défauts hérités de pynab (numéros des tickets de pynab) :

- **Mise à jour** : quand un mot de passe protège l'interface, une mise à jour saine revenait
  en arrière, son contrôle prenant la page de connexion pour une panne. Le contrôle interroge
  désormais cette page. Un lapin en 0.1.0 avec mot de passe doit installer la 0.1.1 en ligne de
  commande : `URL_WEB=http://127.0.0.1/login /opt/nabz/bin/nabz-upgrade installer` (en root).
  Les suivantes passent par la page.
- **Météo** :
  - une description du ciel inconnue ne rend plus le lapin muet : il se rabat sur le
    pictogramme de Météo-France, et sinon annonce le jour et la température sans le ciel
    (#371) ;
  - hors de la métropole, plus de demande de pluie dans l'heure, que Météo-France n'y donne
    pas (#442) ;
  - le lapin dit quand la météo n'a pas pu être téléchargée.
- **Sons d'erreur** de la météo et de la qualité de l'air dans toutes les langues (#292), voir
  [Les sons ajoutés](sons.md).
- **Tags NFC** : un tag qui vient d'être écrit n'est plus vu comme un nouveau tag ; le tag
  « dormir » n'endort plus le lapin pendant qu'on le configure (#389).
- **LED** : la respiration est fluide, 40 paliers en cosinus en 4 secondes (#458).
- **Serveur de messages** : son code est publié dans le dossier
  [nabz-voix](../nabz-voix/README.md), avec la synthèse vocale Piper.

## 0.1.0

Première version publiée et signée : les programmes Rust (`nabd-rs`, `nabz`, `nabz-kws`,
`nabweb-rs`, `nabz-wifi`), le script de mise à jour `nabz-upgrade` et le générateur de
[chorégraphies](choregraphies.md).
