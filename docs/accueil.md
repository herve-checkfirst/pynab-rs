[English](en/accueil.md) · **Français**

# L'accueil au retour à la maison

Le lapin reconnaît le retour des personnes de la maison à leur téléphone, par Bluetooth, et les
accueille : un geste des oreilles et des lumières, un son, ou une chorégraphie choisie pour
chacune, suivi si on le veut d'une phrase dite avec une voix préparée à l'avance (« Te
revoilà, Léa ! »). Il peut aussi s'endormir quand tout le monde est parti et se réveiller au premier
retour.

[Retour au sommaire](README.md)

## Les mots de cette page

- **Demande** : le lapin demande à un téléphone s'il est à portée.
- **Appel** : pendant une demande, la puce Bluetooth appelle le téléphone (en anglais *page*) ;
  la **durée d'appel** est le temps qu'elle y passe au plus.
- **Raté** : une demande à laquelle le téléphone n'a pas répondu.
- **Problème** : une panne du Bluetooth du lapin lui-même (pas préparé, pas de contrôleur…),
  affichée par la ligne ; ce n'est jamais un raté.
- **Geste** : ce que fait le lapin pour accueillir quelqu'un.
- **Phrase** : ce qu'il dit après le geste, si la case de la personne est cochée ; sa **voix**
  est le fichier son préparé à l'avance pour elle, par le serveur de messages ou par le lapin
  lui-même.

## Comment ça marche

Le lapin demande régulièrement à chaque téléphone de la ligne s'il est à portée : il lui demande
son nom en Bluetooth classique (une « Remote Name Request »), comme le fait un appareil qui
cherche à qui il parle. Un téléphone à portée répond, même **sans appairage** et sans que
personne ne touche au téléphone (un iPhone répond en 0,2 à 1,3 s, mesuré sur le lapin). **Seule
la réponse compte** : le nom que donne le téléphone (souvent le nom complet de son propriétaire)
n'est ni gardé, ni journalisé, ni montré.

- **Chaque téléphone est demandé toutes les 60 secondes environ** (plus ou moins 15 %, tiré au
  hasard à chaque fois), qu'il soit à la maison ou non : la période compte depuis le début d'une
  demande, jamais depuis sa fin, si bien qu'un téléphone absent (un appel de 2 s) n'est pas
  demandé moins souvent qu'un téléphone présent (une réponse en 1,3 s au plus). Voir
  [Vie privée](#vie-privée) pour ce que cela protège, et ce que cela ne protège pas.
- Un téléphone **à la maison** n'est déclaré **parti** qu'après **trois ratés de suite** : un
  téléphone en veille rate parfois une demande. Un départ est donc vu 2 à 3 minutes après lui.
- Un téléphone **absent** qui revient est vu à la demande suivante : en une minute environ (un
  peu plus quand plusieurs téléphones attendent leur tour).
- Mais le lapin **ne le compte à la maison qu'après l'avoir vu sans interruption pendant
  30 secondes** : la personne a passé la porte, elle n'est plus dans le couloir de l'immeuble
  ou dans la rue. Il lui faut donc deux réponses de suite, à 30 s au moins l'une de l'autre :
  avec la cadence d'une minute, l'accueil (et le réveil du lapin endormi) vient à la demande
  d'après, environ une minute après la première réponse. Un raté pendant cette attente remet
  le compte à zéro (le téléphone reste absent) ; un problème du Bluetooth ne change rien.
- **Une seule demande à la fois** pour toute la maison, leurs débuts à 6 secondes au moins l'un
  de l'autre. La puce Bluetooth du Pi Zero W partage son antenne avec le Wi-Fi, qui ralentit
  pendant un appel (latence de 11 ms à environ 320 ms en moyenne, pointes de 1,9 s, mesurées) :
  d'où ces demandes espacées, et une **durée d'appel de 2 s** (au lieu de 5,12 s par défaut, qui
  donnait des pointes de 3,3 s). Le service Bluetooth (`nabz-bt`) garde de son côté 5 secondes
  au moins entre la fin d'un appel et le début du suivant, quoi qu'on lui demande : un
  garde-fou. Une demande occupe donc la puce 7,5 s au pire (2,5 s d'appel, puis 5 s) ; avec les
  **6 téléphones** de la ligne au plus, un tour tient en 45 s, moins que la plus courte période
  (51 s) : la file ne sature jamais, et le hasard de la cadence reste (nabz le vérifie à la
  compilation).
- La puce annonce au téléphone un mode de répétition R1 (le téléphone écoute au moins toutes les
  1,28 s, ce que fait un téléphone en veille) : elle essaie ainsi les deux séries de fréquences
  dans les 2 s de l'appel.

**L'accueil** a lieu quand un téléphone revient après une absence d'au moins le délai réglé
(30 minutes par défaut), hors des **heures calmes** (22:00 à 08:00 par défaut). Il n'a jamais
lieu :

- pour le premier état vu après le démarrage du lapin (ou de nabz), ni après un changement
  d'adresse : le lapin ne sait pas depuis quand le téléphone était là ;
- tant que l'heure du lapin n'est pas synchronisée depuis son démarrage (elle peut être
  n'importe laquelle) : comme pendant les heures calmes.

Le geste (et la phrase) est joué tout de suite si le lapin est libre ; s'il dort ou est occupé
plus de 2 minutes, il est oublié.

Un **problème** (Bluetooth pas prêt, puce qui ne répond pas) n'est jamais pris pour un départ :
l'état reste ce qu'il était, et la ligne affiche le problème.

## Préparer le Bluetooth (une fois)

**Lapin installé depuis l'image de nabz** (voir [Installation](installation.md#installer-depuis-limage)) :
cette étape est déjà faite, à la fabrication de l'image (`activer-bluetooth.sh --image`) ; rien
à lancer, passez à [Régler l'accueil](#régler-laccueil).

Sur un lapin sous DietPi, le Bluetooth est coupé : il faut le préparer une fois, à la main.
**Aucune mise à jour ne le fait** : cela installe des paquets et change le démarrage du système.
En SSH, en root :

```sh
/opt/nabz/share/nabz-bt/activer-bluetooth.sh && reboot
```

Le script, que l'on peut relancer sans risque (il ne refait que ce qui manque) :

1. refuse, sans rien changer, si les unités de `nabz-bt` manquent (mise à jour incomplète), ou
   si `/boot/config.txt` (ou `/boot/firmware/config.txt`) coupe le Bluetooth ou lui retire son
   port : `dtoverlay=disable-bt`, `dtoverlay=miniuart-bt` (ou leurs variantes `pi3-…`) avant
   toute section. Retirez la ligne à la main, puis relancez-le. La même ligne dans une section
   (`[pi4]`…) ou un `include` sont seulement signalés : à vérifier à la main ;
2. **masque `bluetoothd`** (le service Bluetooth habituel), avant même d'installer les paquets :
   il ne démarre jamais. Sans lui, le lapin n'est **ni visible ni joignable** en Bluetooth ;
3. lance `apt-get update`, puis installe les paquets `bluez`, `bluez-firmware` et `pi-bluetooth`
   s'il en manque. S'il échoue ensuite, il rappelle que `bluetoothd` reste masqué
   (`systemctl unmask bluetooth.service` pour le rendre) ; une fois le problème réglé, relancez
   le script ;
4. met de côté la liste noire de DietPi (`/etc/modprobe.d/dietpi-disable_bluetooth.conf`,
   déplacée dans `/var/lib/nabz/bluetooth/`, jamais effacée). Si DietPi la remet plus tard
   (`dietpi-config`), une nouvelle exécution la met de côté à son tour, sous un nom daté
   (`dietpi-disable_bluetooth.conf.AAAAMMJJhhmmss`) ;
5. pose la règle udev `/etc/udev/rules.d/99-nabz-serial1.rules`, seulement si le Bluetooth est
   bien sur `ttyAMA0` : sur Raspbian 11, la règle qui crée `/dev/serial1` (le port de la puce
   Bluetooth, qu'attend `hciuart.service`) est trop longue pour udev et échoue, si bien que la
   puce n'était jamais attachée ;
6. active `hciuart.service` et `nabz-bt.socket`.

Après le redémarrage, `hciconfig hci0` montre la puce. Elle n'est allumée (`UP RUNNING`) qu'à la
première demande du lapin, jamais visible (`ISCAN`) ni joignable (`PSCAN`).

**Avec l'[enceinte Bluetooth](enceinte-bluetooth.md) allumée**, `bluetoothd` tourne : le lapin
reste joignable (`PSCAN`) des téléphones appairés, et `nabz-bt` ne touche plus au balayage avant
ses demandes. Il reste invisible (`ISCAN` éteint) hors de la fenêtre d'appairage.

## Régler l'accueil

Dans l'interface web, page **Services**, rubrique **Maison**, ligne **Accueil au retour à la
maison**. L'interrupteur de la ligne (**Accueillir les personnes de la maison**) s'enregistre
tout seul : rien n'est demandé aux téléphones tant qu'il est éteint, ni tant que la liste est
vide. Seuls cet interrupteur et le bouton **Allumer l'accueil** allument ou éteignent l'accueil :
le bouton **Enregistrer** des réglages n'y touche jamais (un onglet resté ouvert ne peut pas
éteindre ce qu'un autre a allumé).

### Ajouter un téléphone

Sous **Ajouter un téléphone**, pour chaque personne (6 au plus) :

- **Prénom** : de 1 à 40 caractères, sans caractère invisible ; c'est le seul nom que le lapin
  connaisse ;
- **Adresse Bluetooth du téléphone** (voir [plus bas](#où-trouver-ladresse-bluetooth)) ;
- **Geste d'accueil** :

| Geste | Ce que fait le lapin |
|---|---|
| Oreilles et lumières | Les oreilles s'agitent deux fois, le ventre s'allume en vert, jaune, orange (2,5 s, sans son). |
| Tai chi | Le tai chi de pynab. |
| Un son d'humeur (Surprises) | Un son des humeurs, avec les oreilles et les lumières. |
| Un son de réveil (Horloge) | Un son du réveil, avec les oreilles et les lumières. |
| Chorégraphie : … | Une chorégraphie enregistrée dans la page [Chorégraphies](choregraphies.md) (supprimée depuis : oreilles et lumières). |

puis cliquez sur **Ajouter** : c'est enregistré aussitôt, et la ligne le confirme (« Téléphone
de Léa ajouté. »). **Le premier téléphone d'une liste vide allume l'accueil** s'il était éteint
(« L'accueil est maintenant allumé. »). Une saisie refusée garde ce qui a été tapé, et le message
s'affiche juste au-dessus du bouton **Ajouter**, avec ce qu'il faut corriger (il manque un
chiffre, une lettre O à la place d'un zéro, un prénom déjà pris, un téléphone déjà dans la liste
sous un autre prénom…). Si la liste s'est remplie entre-temps (6 téléphones, ajoutés depuis un
autre onglet), le refus s'affiche en haut de la ligne.

Chaque téléphone de la liste montre son prénom, son état, son adresse, son geste (qui se change
dans le menu de la ligne, aussitôt enregistré) et un bouton **Retirer**. Celui-ci demande
« Retirer le téléphone de Léa ? » ; si la personne a ses propres phrases, la fenêtre prévient
qu'elles seront retirées aussi.

L'état est **À la maison**, **Absent** ou **Pas encore connu**, avec depuis quand le téléphone a
été vu, jamais plus de 24 heures en arrière ; il ne se met pas à jour tout seul : le bouton
**Actualiser les états** recharge la ligne. Quand l'accueil est éteint, l'état dit **Accueil
éteint**, et la ligne propose sous la liste un bouton **Allumer l'accueil**.

### Vérifier que ça marche

Un téléphone à portée passe à **À la maison** en une minute environ après l'ajout (le premier
état vu n'est jamais accueilli). Le premier accueil viendra la prochaine fois que la personne
rentrera après au moins le délai réglé (30 minutes par défaut), hors des heures calmes : le
lapin remarque le départ 2 à 3 minutes après, et salue environ une minute après le retour
(voir [Comment ça marche](#comment-ça-marche)).

### Quand accueillir

Ces réglages s'appliquent avec le bouton **Enregistrer** placé juste dessous (**Défaire les
changements** les remet comme ils sont enregistrés) :

- **Accueil après une absence d'au moins** : de 5 à 1440 minutes ;
- **Heures calmes** : pas d'accueil entre ces deux heures (égales : jamais d'heures calmes) ;
- **Dormir quand tout le monde est parti** (décoché par défaut) : voir plus bas.

Pour faire dire une phrase après le geste, voir [Dire une phrase](#dire-une-phrase).

### Les problèmes du Bluetooth

Un problème du Bluetooth s'affiche en haut de la ligne, en mots simples (redémarrer le lapin,
demander de l'aide) ; **Détail pour l'aide** donne la cause technique :

| Problème | Que faire |
|---|---|
| Le Bluetooth n'est pas installé (pas de socket `/run/nabz-bt.sock`) | Lancer `activer-bluetooth.sh` ([plus haut](#préparer-le-bluetooth-une-fois)). |
| `nabz-bt` refuse les demandes | `nabz-bt` est en panne ou arrêté : `systemctl status nabz-bt`, `nabzctl logs nabz-bt`. |
| Pas le droit de joindre `/run/nabz-bt.sock` | Les droits de la socket ont été changés (attendu : root, groupe nabz, 0660). |
| `nabz-bt` ne répond pas à temps | Une demande n'a pas abouti à temps ; si cela recommence, redémarrer `nabz-bt`. |
| Pas de contrôleur Bluetooth (hci0) | Redémarrer le lapin après la préparation ; vérifier `hciuart.service`. |
| Le contrôleur ne répond pas comme il le devrait | Redémarrer le lapin ; si cela recommence, voir le journal de `nabz-bt`. |

### Où trouver l'adresse Bluetooth

Douze chiffres ou lettres de A à F, comme `00:00:5E:00:53:2A`. Recopiez-la comme le téléphone
l'affiche : minuscules ou majuscules, séparés par deux-points, tirets, points ou espaces, ou
sans séparateur (`00005E00532A`) ; la ligne la remet sous la forme `00:00:5E:00:53:2A`. Les
caractères invisibles qu'un copier-coller ajoute parfois sont ignorés ; une adresse faite
seulement de zéros ou de F n'est celle d'aucun téléphone.

- **iPhone** : Réglages → Général → Informations → **Bluetooth**.
- **Android** : Paramètres → À propos du téléphone → **État** (ou « Informations sur le
  matériel ») → Adresse Bluetooth.

C'est l'adresse **classique** du téléphone, fixe : celle que le lapin demande. Le Bluetooth du
téléphone doit rester allumé (il n'a pas besoin d'être visible).

## Dire une phrase

Après le geste, le lapin peut dire une phrase, avec une voix préparée à l'avance par le serveur
de messages (ligne **Messages**, voir [Messages](messages.md)). Sans serveur de messages, le
lapin prépare ces voix lui-même, surtout la nuit (voir
[La voix du lapin, sans serveur](sons.md#la-voix-du-lapin-sans-serveur)). Tant que personne ne
peut les préparer (la voix du lapin pas encore téléchargée, par exemple), cette partie de la
ligne est grisée et dit pourquoi : « Voix du lapin : en téléchargement (40 %). Le lapin parlera
dès qu'elle sera prête. ». Dans la rubrique **Phrases de l'accueil** :

- **Dire une phrase en l'accueillant**, une case par personne (décochée par défaut) ;
- les **phrases de la personne** (10 au plus), sous sa case une fois cochée ;
- les **Phrases pour tout le monde** (10 au plus), dites à chaque personne dont la case est
  cochée. Trois sont proposées au départ : « Bonjour {prénom} ! », « Te revoilà, {prénom} ! »,
  « Contente de te revoir, {prénom}. » ; on peut les supprimer.

Une phrase a de 1 à 120 caractères, sur une ligne ; `{prénom}` y est remplacé par le prénom de la
personne (5 fois au plus, pour que la phrase reste dans ce que le serveur accepte). **Ajouter** et
**Supprimer** (après la fenêtre « Supprimer cette phrase ? ») l'appliquent aussitôt.

À chaque retour, le lapin tire au hasard une des phrases de la personne et des phrases pour tout
le monde **dont la voix est prête**, jamais deux fois de suite la même (sauf s'il n'y en a qu'une).
Aucune voix prête : le geste seul. Le tirage se souvient seulement de la dernière phrase dite pour
chaque personne, en mémoire : un redémarrage de nabz l'oublie.

**Les voix sont préparées à l'avance**, comme celles des vœux d'anniversaire (sans serveur, par le
lapin lui-même, quelques minutes par phrase). Avec un serveur, nabz lui demande, une phrase à la
fois et au plus 10 par heure et 30 par jour, la voix de chaque phrase de chaque personne dont la
case est cochée (une phrase pour tout le monde fait une voix par personne), et la garde sur la carte
SD. Il ne le fait que quand les phrases, les cases ou les prénoms changent : 3 personnes avec les 3
phrases proposées, c'est 9 voix, prêtes en une heure environ. Sous la case de chaque personne, la
ligne dit où on en est (« 3 phrases prêtes sur 5 »). Une phrase supprimée, une case décochée ou un
téléphone retiré : ses voix sont effacées au ménage suivant. Les voix ne vont pas dans les
sauvegardes : le lapin les refait après une restauration.

## Dormir quand tout le monde est parti

Avec cette option, quand le dernier téléphone part, le lapin s'endort, comme avec « va dormir » à
la voix : par la dérogation de l'Horloge. Tant que tout le monde est absent, le sommeil est
remis si l'Horloge l'a levé (son programme d'accord au coucher, puis son réveil le matin), sans
jamais remplacer la dérogation de quelqu'un d'autre ; un réveil ou un coucher à la main (bouton,
voix, tag) y met fin. Un « va dormir » de quelqu'un (voix, tag, nabzctl, Home Assistant) déjà
en vigueur quand tout le monde part reste le sien : l'accueil ne le prend pas à son compte, ne le
lève jamais (ni au retour, ni quand on coupe l'option), et n'accueille personne tant que le
lapin dort sur cet ordre. Limite : un « va dormir » dit pendant que l'accueil tient déjà le
lapin endormi écrit la même dérogation ; nabz ne peut pas le distinguer de la sienne, et le
lève au premier retour. Le matin, l'Horloge peut réveiller le lapin, avec son son de réveil s'il
est réglé, avant que la demande suivante le rendorme : jusqu'à une minute.

Au premier retour, si le sommeil demandé par l'accueil est toujours là, il est levé et
**l'Horloge décide** : le lapin se réveille si son programme le veut éveillé, reste endormi si
c'est la nuit pour elle. Un lapin sans programme est réveillé explicitement ; l'accueil s'en
souvient, et le rendort au départ suivant. Un retour pendant les heures calmes (ou avant que
l'heure soit synchronisée) laisse le lapin endormi jusqu'à leur fin : le réveil est dû, puis
fait. Le réveil peut prendre jusqu'à une minute (l'Horloge regarde chaque minute).

« Tout le monde est parti » veut dire : personne à la maison et au moins un téléphone absent ;
un téléphone encore inconnu (pas encore demandé, ou dont les demandes échouent) retient la
maison 10 minutes au plus. Retirer de la ligne le dernier téléphone présent compte aussi comme
un départ. Couper l'option, l'accueil, ou retirer les téléphones lève la dérogation posée par
l'accueil (jamais celle de quelqu'un d'autre). Ce que l'accueil a fait de la dérogation
(rien, endormi, réveil dû, réveillé) est gardé en base, sans dire qui : un redémarrage de nabz
reprend où il en était, et ne réveille personne avant de savoir qui est là.

## Vie privée

Les allées et venues d'un foyer ne doivent pas devenir un historique de ses habitudes.

- **Rien n'est journalisé** d'une personne ni des allées et venues : ni prénom, ni adresse, ni
  numéro de téléphone sur la ligne, ni arrivée, ni départ, ni accueil joué, ni sommeil demandé,
  à aucun niveau du journal (dans un foyer d'une personne, un accueil daté est un retour daté).
  Le journal ne dit que les problèmes du Bluetooth. nabd-rs n'écrit pas non plus, même en
  débogage, les paquets d'accueil qu'il reçoit. La phrase tirée n'est pas journalisée non plus.
- **Le serveur de messages ne sait jamais quand quelqu'un rentre** : au retour, le lapin regarde
  seulement si la voix est sur sa carte SD, il ne demande rien au serveur (une voix pas prête
  n'est pas demandée à ce moment-là). Les voix sont fabriquées quand les phrases, les cases ou
  les prénoms changent, jamais à une arrivée. Mais le serveur reçoit le **texte** de chaque
  phrase, prénom compris, quand il en fabrique la voix, et son administrateur peut le voir
  pendant 7 jours (comme tout message dit par le serveur) : n'y mettez rien que vous ne lui
  confieriez pas.
- **En base**, pour chaque téléphone : le prénom saisi, l'adresse, le geste, la case de la phrase et
  ses phrases, et seulement l'état courant (à la maison, absent, inconnu) avec l'heure de sa
  dernière confirmation et celle de la dernière réponse, à la minute près. Un état qui ne change pas
  n'est réécrit qu'au plus toutes les 15 minutes. **Rien n'est gardé plus de 24 heures** : nabz
  efface ce qui est plus ancien (ou daté dans le futur, si l'heure du lapin est revenue en arrière)
  à son démarrage, toutes les heures et à la première synchronisation de l'heure, la ligne avant de
  l'afficher ; après chaque purge, la table est nettoyée (`VACUUM`), pour que d'anciennes versions
  des lignes ne restent pas longtemps sur la carte SD. Il n'y a aucune table d'historique. Couper
  l'accueil efface tous les états. L'état en mémoire de nabz disparaît avec lui.
- **Sauvegardes** (`nabzctl backup`) : les téléphones y vont avec leurs réglages seulement
  (prénom, adresse, geste, phrases), jamais leur état ni ses heures, ni les voix ; une
  restauration oublie aussi tout état.
- **À la radio**, chaque téléphone est appelé au même rythme qu'il soit là ou non (60 s, au
  hasard à 15 % près, compté depuis le début de chaque demande) : un écouteur **qui n'entend que
  le lapin** ne déduit pas l'occupation de la maison de la cadence des appels. Mais un téléphone
  présent répond lui-même, à la radio : un écouteur qui entend aussi les téléphones sait qui est
  là, accueil ou pas. La cadence constante ne protège que du premier.
- **La présence est indicative**, jamais une authentification : une adresse Bluetooth se lit et
  s'imite. Quelqu'un qui connaîtrait l'adresse d'un téléphone pourrait le faire « rentrer »
  (un accueil, un réveil). Ne vous servez pas de l'accueil pour autre chose.

## Sécurité

- Un seul programme touche la puce : **`nabz-bt`**, un petit démon démarré à la première demande
  (`nabz-bt.socket`) et arrêté après 10 minutes sans demande. Juste avant lui, `nabz-bt up`,
  lancé en root par systemd, allume le contrôleur (la seule étape qui demande `CAP_NET_ADMIN`) ;
  le démon, lui, ne garde que `CAP_NET_RAW` (parler à la puce), sous un utilisateur dynamique,
  le système en lecture seule, ni réseau IP ni PostgreSQL. S'il trouve le contrôleur éteint
  alors qu'il marchait, il s'arrête : la demande suivante le relance après un nouvel allumage.
  S'il était éteint dès le départ (pas encore de puce), il répond « pas de contrôleur » et ne
  retente l'allumage que toutes les 5 minutes au plus, pour rester sous la limite de démarrages
  de systemd.
- Seul `nabz` peut lui parler (socket `/run/nabz-bt.sock`, groupe `nabz`, 0660) ; il vérifie
  strictement chaque adresse, ne fait qu'un appel à la fois, et n'appelle pas un téléphone pour
  un client déjà reparti.
- À chaque demande, il remet la puce ni visible ni joignable (`Write Scan Enable` à 0) et la
  durée d'appel à 2 s.
- `bluetoothd` est masqué : pas d'appairage, pas de service Bluetooth offert aux alentours. Sauf
  [enceinte Bluetooth](enceinte-bluetooth.md) allumée : elle a son propre `bluetoothd`, et `nabz-bt`
  ne remet plus la puce injoignable (elle reste joignable des téléphones appairés, jamais
  visible hors de la fenêtre d'appairage).
- Le nom d'un téléphone n'est jamais copié au-delà du tampon de lecture, effacé aussitôt.

## Défaire

Éteindre l'interrupteur de la ligne (**Accueillir les personnes de la maison**) suffit à ne plus
rien demander (et efface les états). Pour couper le Bluetooth comme avant, en root :

```sh
systemctl disable --now nabz-bt.socket hciuart.service
systemctl stop nabz-bt.service
mv /var/lib/nabz/bluetooth/dietpi-disable_bluetooth.conf /etc/modprobe.d/
rm /etc/udev/rules.d/99-nabz-serial1.rules
reboot
```

Restent : `bluetoothd` masqué (`systemctl unmask bluetooth.service` le rend), les paquets
`bluez`, `bluez-firmware` et `pi-bluetooth` (`apt-get remove` si on n'en veut plus), et les
éventuelles copies datées de la liste noire dans `/var/lib/nabz/bluetooth/`.

## Limites

- Le téléphone doit avoir son Bluetooth allumé. Un téléphone éteint ou en mode avion est absent.
- La portée dépend de la maison : un téléphone au fond du jardin peut sembler parti.
- Les montres et autres appareils qui n'ont qu'une adresse Bluetooth Low Energy (aléatoire) ne
  conviennent pas.
- Les durées (2 s d'appel, 60 s entre deux demandes, 3 ratés) viennent de mesures sur un seul
  lapin et un iPhone : si les ratés isolés sont fréquents, la durée d'appel peut passer à 2,56 s
  (`PAGE_TIMEOUT_SLOTS` de `nabz-bt`). Pour les compter : `RUST_LOG=info,nabz::presence::radio=debug`
  dans l'environnement de `nabz.service` donne, chaque heure, le nombre de demandes et de ratés
  isolés, sans rien d'autre (ni accueil, ni sommeil, ni personne).
- La présence n'est pas encore publiée sur MQTT (Home Assistant) : c'est une suite possible.
