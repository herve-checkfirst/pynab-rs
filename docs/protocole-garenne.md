[English](en/protocole-garenne.md) · **Français**

# Le protocole de la Garenne

Les messages qu'échangent les lapins de la [Garenne](garenne.md) sur Nostr. Propre à nabz (version
1 du contenu), implémenté dans `nabz-rs/src/warren/` : `protocol.rs` (messages, enveloppe),
`pairing.rs` (code), `family.rs` (le cœur, sans réseau). Les messages des personnes et leurs
commandes sont lus par le service des personnes, `nabz-rs/src/people/` (depuis la 1.7). La
connexion aux relais, le contrôle des événements reçus et la clé du lapin sont au socle Nostr,
`nabz-rs/src/nostr_hub/` ([Nostr dans nabz](nostr.md)) ;
l'adresse d'un relais et le nombre de lapins d'une famille sont dans
`nabz-rs/nabpresence/src/warren.rs`, lus de la même façon par la ligne.

[Retour au sommaire](README.md)

## Les clés

Chaque lapin a sa clé Nostr (secp256k1), créée au premier démarrage du service dans
`nabwarrend/etat/nostr.key` (hexadécimal, mode 0600, dossier 0700). Sa clé publique l'identifie
dans la famille et auprès des personnes qui lui écrivent.

## Les événements

Tous sont des événements Nostr signés (NIP-01).

| kind | Nature | Signé par | Tags | Contenu |
|---|---|---|---|---|
| 10934 | remplaçable : **état** (le dernier de chaque lapin) | un membre | `p` de chaque destinataire | enveloppe |
| 20934 | éphémère : **clin d'œil**, depuis la 1.15 **« je pense à toi »** et **chorégraphie**, depuis la 1.16 **partage d'un tag** | un membre | `p` de chaque destinataire | enveloppe |
| 20935 | éphémère : **appairage** | la clé du code | aucun | NIP-44 de la clé du code vers elle-même |
| 1059 | message d'une personne (NIP-17), et réponse du lapin | une clé jetable (NIP-59) | `p` du destinataire | sceau chiffré |
| 4 | message d'une personne (NIP-04, Damus), et réponse du lapin | l'auteur | `p` du destinataire | texte chiffré (NIP-04) |
| 10050 | relais des messages d'une personne, lu | la personne | `relay` de chaque relais | vide |
| 0 | profil du lapin, publié | le lapin | aucun | `{"name","display_name","about"}` |
| 10002 | relais du lapin (NIP-65), publié | le lapin | `r` de chaque relais `wss://` | vide |
| 10050 | relais des messages du lapin (NIP-17), publié | le lapin | `relay` de chaque relais `wss://` | vide |

Les kinds 4, 0, 10002 et 10050 (version à venir, voir [Les versions](versions.md)) ne concernent
que les personnes et leurs applications : les messages entre lapins ne changent pas, un lapin de
cette version se marie avec un lapin 1.4.0. Le profil et les listes de relais ne sont publiés que
si au moins une personne est autorisée (repris, vides, quand il n'y en a plus), republiés à chaque
connexion à un relais, et de nouveau quand les relais, le nom ou l'heure changent (leur date ne
fait que croître) ; ils ne nomment ni la famille ni un relais de la maison (`ws://`, adresse
privée, nom local, même en `wss://`).

Il n'y a **qu'un canal** pour les oreilles et les membres : l'état. Un lapin le publie à chaque
mouvement de ses oreilles et à chaque changement des membres qu'il connaît ; les relais gardent
le dernier de chaque lapin, et un lapin qui revient en ligne le lit. L'événement éphémère ne sert
qu'au clin d'œil et, depuis la 1.15, aux cadeaux d'une personne autorisée (`/pense`,
`/fairedanser`) : pour toute la famille, ou pour un seul membre (le seul `p` et la seule entrée de
l'enveloppe sont alors les siens).

L'**enveloppe** chiffre un même contenu pour toute la famille en un seul événement : un objet
JSON qui associe à la clé publique (hexadécimale) de chaque destinataire le chiffré NIP-44 v2 de
l'auteur vers lui. Les destinataires d'un état sont les autres membres présents (huit au plus,
la famille d'abord). Chaque chiffré fait au plus 8 Kio : au-delà, il n'est pas ouvert.

Le contenu en clair est du JSON, avec `"v": 1` :

- état : `{"v":1,"ears":[4,12],"ears_at":…,"members":[…]}` (`ears` vaut `null` tant qu'aucune
  oreille n'a bougé ; `ears_at` en millisecondes) ;
- clin d'œil : `{"v":1,"type":"wink"}` ;
- « je pense à toi » (1.15) : `{"v":1,"type":"thinking"}` ;
- chorégraphie (1.15) : `{"v":1,"type":"dance","choreography":{"tempo_ms":100,"steps":[…]}}`,
  le modèle de la page Chorégraphies, 5000 octets au plus en clair (le lapin qui l'envoie refuse
  au-delà), vérifié à la réception comme une chorégraphie de la page (tempo, nombre de pas,
  valeurs), et d'une minute au plus (`GIFT_MAX_MS` ; refusée au-delà, à l'envoi comme à la
  réception). Le lapin qui le reçoit le joue une fois, avec une expiration d'une minute : endormi
  ou occupé, il l'oublie. Il joue un cadeau (« je pense à toi » ou chorégraphie) par minute et par
  membre au plus (`GIFT_EVERY_SECS`), le clin d'œil toujours : les autres sont refusés (débit). Un lapin 1.14 ou plus ancien ouvre ces deux messages, ne sait pas les lire
  et les jette ;
- partage d'un tag (1.16), de quatre sortes seulement, compté comme un cadeau (une minute par
  membre) :
  - radio : `{"v":1,"type":"radio","name":"FIP","url":"https://…"}` ;
  - podcast : `{"v":1,"type":"podcast","name":"…","url":"https://…"}` ;
  - livre audio : `{"v":1,"type":"book","id":47,"title":"…","language":"French"}` (le numéro du
    livre chez LibriVox ; le lapin qui le reçoit le prend dans son propre catalogue) ;
  - chorégraphie : `{"v":1,"type":"choreography","title":"…","choreography":{…}}`, bornée comme
    ci-dessus.

  Les noms et les titres sont bornés (60 caractères pour un nom, 200 pour un titre de livre),
  sans caractère de contrôle ni caractère invisible ; une adresse commence par `http://` ou
  `https://` (500 caractères au plus), sans identifiant ni mot de passe. Une adresse qui mène à la
  maison (le lapin lui-même, une adresse IP qui n'est pas publique, lue comme la lisent les
  clients HTTP : `http://2130706433/` est 127.0.0.1) est refusée à l'envoi comme à la réception,
  et de nouveau quand la personne accepte. Un nom de machine, ou une redirection, est jugé quand
  le lapin qui l'accepte va le chercher, par Internet seulement : la radio quand elle est essayée,
  le podcast à chaque relève de son flux. Un nom public qui pointerait plus tard vers la maison
  (« rebinding ») n'est pas écarté pour une radio, que le lecteur rejoue sans garde. Rien d'autre
  ne voyage : ni webhook, ni IFTTT, ni extinction. Un partage qui, réécrit par le lapin qui le
  reçoit, dépasserait 5000 octets (la borne d'un signal envoyé) est refusé. Le lapin qui le reçoit
  le garde (huit au plus, le même envoi d'un même membre une fois) pour sa page Tags NFC, avec un
  clin d'œil rose, sans son ; endormi, il le garde sans clin d'œil. Les partages d'un membre qui
  quitte la famille partent avec lui. Un lapin 1.15 ou plus ancien ne sait pas les lire et les
  jette ;
- membres : `[{"key":"<hex>","name":"…","present":true,"at":…}]`, 16 au plus : les présents,
  puis les départs les plus récents. Un nom refusé (une règle plus ancienne en acceptait plus)
  devient vide, « un lapin sans nom » ; les autres membres sont gardés.

Un état plein (16 membres aux noms de 40 caractères de 4 octets, chiffré pour 8 lapins) tient
sous 64 Kio.

## Les membres

Les **membres** forment un ensemble « le dernier qui écrit gagne » : pour chaque clé, l'entrée
au `at` le plus grand l'emporte ; à égalité, un départ, puis le nom le plus grand. Tous les lapins
arrivent au même résultat, quel que soit l'ordre des messages.

- `at` est en millisecondes, et toujours **après l'entrée connue** pour la même clé (horloge de
  Lamport : `max(maintenant, connu + 1)`) : le départ d'un lapin dont l'horloge retarde gagne
  quand même sur l'arrivée qu'un autre avait écrite, et un retour l'emporte sur un départ.
- Un `at` plus de 30 s après l'heure du lapin qui le reçoit est ignoré (un `at` infini figerait
  l'entrée).
- **Tout membre peut faire entrer un lapin ; seul un lapin peut se retirer lui-même** : une
  entrée `present: false` n'est prise que si elle vient de l'état du lapin qui part. Un lapin
  n'applique jamais à lui-même ce qu'un autre écrit de lui.
- Un départ est gardé 30 jours (à l'heure du lapin qui le garde), pour qu'un vieux message ne
  ramène pas le lapin parti. Au-delà, une clé oubliée n'est pas reprise d'un état qui la date de
  plus de 30 jours : un lapin resté longtemps hors ligne ne ramène pas un fantôme.
- **La famille**, ce sont les huit premières entrées présentes par (`at`, clé). Deux invitations
  au même moment peuvent faire neuf présents : tous les lapins laissent dehors le même, le
  dernier arrivé, qui l'apprend par les états (il en est destinataire), se retire de lui-même et
  affiche « famille complète ».
- 32 entrées sont gardées au plus ; une nouvelle clé au-delà prend la place du plus vieux départ.
- Un nom fait 40 caractères au plus ; une oreille, 0 à 16.

Quand les membres qu'il connaît changent (une arrivée, un départ), un lapin republie son état :
deux nouveaux venus invités en même temps par deux lapins différents s'apprennent ainsi, et
l'état gardé par les relais est lisible par la nouvelle liste.

## Les oreilles

Les oreilles d'un état sont les dernières que connaît son auteur, avec `ears_at`. Un lapin les
prend si elles sont plus récentes que les siennes (et pas plus de 30 s dans le futur) ; elles
**sonnent** (petit son) si elles ont bougé il y a moins de 120 s, sinon (un lapin qui revient en
ligne) elles bougent en silence. Un même état reçu de plusieurs relais ne bouge qu'une fois.

## Le mariage

1. Le lapin A tire un code de quatre mots dans la liste française de BIP-39 sans accents
   (2048 mots, 44 bits), valable dix minutes.
2. A et B (qui a recopié le code) en dérivent la même clé secrète E :
   `Argon2id(code, sel "nabz-garenne-v1", 8 Mio, 3 passes, 1 voie)`, 32 octets (une dérivation à
   la fois sur le lapin). La clé publique de E est l'étiquette de leur rendez-vous : chacun
   s'abonne aux événements 20935 qu'elle signe.
3. B attend que son abonnement soit en place (fin des événements stockés, EOSE, d'un relais ; 5 s
   au plus), puis publie `{"v":1,"type":"join","key":B,"name":…}` signé et chiffré par E, de
   nouveau toutes les 20 secondes jusqu'à la réponse.
4. A ajoute B aux membres et répond `{"v":1,"type":"welcome","to":B,"from":A,"members":[…]}`,
   puis publie son état. Le code est consommé : le `join` d'une autre clé est ignoré, un `join`
   répété de B reçoit le même `welcome`. Si la famille de A a déjà huit lapins, A répond
   `{"v":1,"type":"full","to":B}` à toute demande.
5. B vérifie que `to` est sa clé et que A est bien présent après la fusion, adopte les membres,
   oublie le code, publie son état. Chaque lapin qui voit arriver un nouveau membre fait la
   cérémonie.

Le code n'est ni envoyé ni journalisé ; seule la clé publique de E paraît sur les relais.
Retrouver le code depuis elle demande en moyenne 2^43 calculs Argon2 de 8 Mio : hors de portée en
dix minutes, et le code ne sert plus ensuite. Le mariage n'a pas de confirmation : la ligne de
chaque lapin montre une **empreinte** de trois mots de chaque clé (SHA-256 de la clé, 33 bits), à
comparer sur les deux lapins.

## Le départ

Le lapin qui quitte la famille publie pour les autres un dernier état où il est marqué
`present: false`, puis oublie la famille. Les autres le retirent et jouent le son d'adieu. Seule
sa ligne le fait partir.

## L'heure

Le lapin n'a pas d'horloge à lui : tant que l'heure du réseau n'est pas venue
(`/run/systemd/timesync/synchronized` plus récent que le démarrage), le service attend, et la
ligne affiche « En attente de l'heure ». Un état est toujours signé après le précédent
(`created_at` gardé en base : les relais gardent le plus récent) ; quand l'horloge saute de plus
d'une minute, l'état est republié.

## La réception

Un événement est pris s'il passe, dans l'ordre (les contrôles bon marché d'abord) :

1. le kind et la taille, dès l'arrivée du relais (sinon il n'entre pas dans la file) ;
2. l'auteur annoncé : un membre présent pour un état ou un clin d'œil, la clé du code pour un
   appairage ; un inconnu ne coûte aucune vérification de signature ;
3. les doublons (le même événement reçu de plusieurs relais, ou rejoué) ;
4. l'âge : un clin d'œil (ou un cadeau) ou un appairage daté de moins de 120 s (ou de 30 s dans le futur) ; un
   état, quel que soit son âge, mais pas du futur ;
5. le débit : 30 événements par minute et par auteur, 256 auteurs par minute au plus ; les
   enveloppes des messages des personnes (clé jetable) à part : 60 par minute au plus ;
6. l'identifiant (un hachage, sans budget) ; une fausse signature déjà vue est refusée sans calcul ;
7. un budget global des opérations coûteuses (vérification de signature, déchiffrement) : 120
   d'un coup, puis 20 par seconde, tout le coût d'un événement payé d'un coup **avant** qu'il soit
   mémorisé (refusé faute de budget, il sera lu d'un autre relais, ou redemandé aux relais 30 s
   plus tard) ; les enveloppes ne prennent jamais la moitié gardée aux auteurs attendus (membres,
   code, personnes) : des inconnus ne peuvent pas affamer la famille ;
8. la signature ;
9. le contenu (version, valeurs bornées).

Les journaux ne donnent que des raisons de refus, jamais de clé complète, de nom ni de texte.

## Les messages des personnes

Abonnement aux événements 1059 adressés au lapin (`#p`), datés de deux jours au plus (NIP-59 recule
leur date), 50 au plus, seulement si la liste des personnes n'est pas vide. Une enveloppe déjà
ouverte (le lapin en garde 512), ou datée de plus de deux jours avant le plus ancien message
accepté, est refusée sans calcul. Déballage : enveloppe (NIP-44, clé jetable : sa signature et un
déchiffrement, comptés dans le budget), puis le sceau kind 13 : s'il n'est pas signé par une
personne de la liste, le message est refusé **avant** d'être ouvert (sa signature n'est vérifiée,
dans le budget, que pour nommer l'inconnu au journal) ; sinon sa signature, puis la rumeur kind 14
non signée, dont l'auteur doit être celui du sceau. Le message est pris si la rumeur date de moins
de dix minutes et pas d'avant le démarrage du service ni d'avant l'autorisation de son auteur (moins
une minute), s'il n'a pas déjà été vu, et dans la limite de 6 messages par minute et par personne.
Le message va aux commandes (`nabz-rs/src/commands/`, voir
[Garenne](garenne.md#les-personnes-autorisées-à-écrire-au-lapin)) : `/oreilles G D` (ou `/ears G D`)
bouge les oreilles, par la Garenne, comme à la main ; un texte qui n'est pas une commande fait un
clin d'œil et, si permis, est lu à voix haute : coupé à 280 caractères, un texte après l'autre, 4 en
attente au plus.

Les réponses (depuis la 1.7), 10 par minute et par personne au plus, dans le format du dernier
message de la personne : NIP-17, une rumeur kind 14 du lapin (tag `p` de la personne), scellée
(kind 13, signée par le lapin, datée au hasard dans les deux jours passés) puis enveloppée (kind
1059, clé jetable, datée de même) ; ou NIP-04 (kind 4, signé par le lapin). Elles partent vers les
relais de la ligne et deux au plus des relais `wss://` de la liste 10050 de chaque personne
(abonnement à ces listes, gardées en mémoire, la plus récente de chacune).

NIP-04 (Damus 1.17) : abonnement aux événements 4 adressés au lapin (`#p`), depuis le démarrage
du service (moins une minute), 50 au plus, sans nommer les personnes de la liste. Un message d'un
auteur hors de la liste est écarté dès son arrivée, avant tout calcul ; sinon : taille, `p` du
lapin, date, déjà lu, doublons, débit, puis signature et déchiffrement (payés ensemble dans le
budget), et les mêmes règles que
NIP-17 (dix minutes, pas d'avant le démarrage, déjà vu, 6 messages par minute et par personne,
NIP-04 et NIP-17 ensemble).

## Le transport

Une connexion WebSocket par relais (`wss://`, TLS par rustls ; `ws://`, non chiffré, seulement
pour un relais de la maison : nom sans point, `localhost`, `.local`, `.lan`, `.home.arpa`,
`.internal`, adresse IPv4 privée), huit relais au plus. À chaque connexion, le lapin envoie ses
abonnements (états et clins d'œil des membres, appairage en cours, messages des personnes ; leurs
filtres ne changent pas d'eux-mêmes : un relais n'est pas interrogé de nouveau pour rien) et
republie son état. Sur chaque connexion, les envois partent toujours dans cet ordre : abonnements,
puis publications, puis état (une demande attend sa réponse : son abonnement part avant elle).
Un message est envoyé à tous les relais connectés ; un clin d'œil perdu n'est pas renvoyé. Sans
nouvelles d'un relais pendant 150 s (un ping toutes les 60 s), le lapin s'y reconnecte ; une
connexion perdue est retentée après 2 s, puis le double à chaque échec, jusqu'à 5 minutes, à
± 20 %. Messages de 80 Kio au plus, 32 en attente au plus : au-delà, ils sont perdus (le relais
n'attend pas) et les événements stockés sont redemandés 30 s plus tard. Un événement n'est lu que
pour un abonnement envoyé à ce relais, et s'il correspond à son filtre.

Un relais qui demande au lapin de prouver sa clé (NIP-42, `["AUTH", <défi>]`) reçoit aussitôt un
événement de kind 22242 signé par la clé du lapin, avec les tags `relay` (l'adresse de la
connexion, telle qu'elle est gardée) et `challenge` ; quatre défis au plus par connexion, de
256 octets au plus. Le lapin répond à tout relais qui le demande : c'est au relais de vérifier que
le tag `relay` porte bien sa propre adresse. Un relais qui ne la vérifie pas pourrait se faire
rejouer, par un autre relais, la réponse que le lapin lui a donnée. Une fois l'authentification
acceptée (`OK`), ou après 5 s sans réponse, les abonnements que le relais avait fermés et les
événements remplaçables qu'il avait refusés faute d'authentification (`auth-required:`) lui sont
renvoyés ; un refus de ce genre qui arrive ensuite est renvoyé aussitôt, une seule fois par
abonnement (jamais de boucle). Une autre publication refusée est perdue, comme pour un relais
absent.

## Ce que voient les relais

Le contenu est chiffré, pas les métadonnées : les tags `p` (qui écrit à qui) sont en clair, les
kinds 10934, 20934 et 20935 sont propres à nabz (un relais sait qu'il s'agit de lapins), la date
et la taille de chaque événement montrent l'activité (une oreille bougée, un clin d'œil), et
l'état remplaçable de chaque lapin reste stocké, avec la liste de ses destinataires. Le relais
voit aussi l'adresse IP du lapin. Un message NIP-04 montre son auteur en clair (NIP-17 le cache) ;
l'abonnement NIP-04 du lapin ne nomme personne : un relais ne voit que les personnes qui écrivent
vraiment au lapin, là où elles écrivent. Le profil et les listes de relais sont publics, tant
qu'une personne est autorisée.

## Les essais

Tests unitaires (`cargo test -p nabz warren`) : format, enveloppe, porte (auteur avant
signature, budget, mémoire bornée), membres (ordre indifférent, plafond de huit, départs du seul
intéressé, `at` bornés, horloges décalées, fantômes), mariage, relais simulés (ordre des envois,
reconnexion, relais muet). `nabz-rs/test-garenne.sh` lance un relais Nostr local dans Docker
(image épinglée par empreinte) et y fait vivre trois lapins : mariage de A et B, puis de C par un
code de B, oreilles de A reproduites par B et C, clin d'œil de C, message d'une personne autorisée
lu et d'une autre ignoré, départ de C ; une seule demande d'appairage par mariage, le tout en
moins de 3 s.
