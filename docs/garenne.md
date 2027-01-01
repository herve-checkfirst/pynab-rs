[English](en/garenne.md) · **Français**

# La Garenne

La Garenne marie des lapins en une **famille** : une oreille bougée à la main sur l'un bouge sur
tous les autres, et un appui sur la tête de l'un fait un clin d'œil rose chez les autres. Une
famille compte jusqu'à huit lapins. Aucun compte à créer : les lapins se parlent par des
**relais Nostr** publics, en messages chiffrés et signés.

Des personnes choisies peuvent aussi écrire au lapin depuis une application Nostr (message
privé) : il leur répond et suit leurs commandes, comme le [bot Telegram](telegram.md) (oreilles,
météo, danse, radio…), ou fait un clin d'œil et lit le texte à voix haute.

Depuis la 1.17, la famille a des **rôles** : un couple, ses lapereaux, un nom de famille, un arbre
de la famille ; et chaque lapin peut avoir des **béguins** discrets avec des lapins d'autres
familles. Un lapin n'a qu'un conjoint : marié sur [Mastodon](protocole-mastodon.md), il ne se
marie pas dans la Garenne, et inversement (la ligne dit où divorcer d'abord).

[Retour au sommaire](README.md)

## Activer la Garenne

Page **Services**, rubrique **Messages**, ligne **Garenne** : l'interrupteur de la ligne
l'active (elle est arrêtée par défaut). Au premier démarrage, le lapin se crée sa **clé Nostr**,
gardée sur sa carte SD (voir [Vie privée et sécurité](#vie-privée-et-sécurité)). Le lapin n'a pas
d'horloge à lui : tant qu'il n'a pas l'heure du réseau, la ligne affiche « En attente de l'heure »
et la Garenne attend.

Le champ **Nom de ce lapin dans la famille** donne le nom que verront les autres lapins (facultatif,
40 caractères au plus).

## Se marier

Le mariage se fait avec un **code de quatre mots** (`carotte-lune-violon-tambour`), valable dix
minutes et une seule fois. Les deux lapins doivent être allumés et connectés à Internet.

1. Sur le premier lapin, ligne **Garenne**, cliquez sur **Demander en mariage** : la ligne
   affiche un code de quatre mots.
2. Sur le second lapin, recopiez ce code dans **Accepter un code**, puis **Accepter**.
3. Les deux lapins se trouvent en quelques secondes : cérémonie (lumières roses, oreilles qui
   battent ensemble, la musique du mariage). Ils forment un **couple**, dans un nouveau terrier,
   avec un **nom de famille** tiré au hasard (« des Carottes », « du Trèfle »…).
4. Vérifiez que c'est le bon lapin : la ligne montre une **empreinte** de trois mots pour chaque
   lapin (colonne **Empreinte**, et « Empreinte de ce lapin »). Les mêmes mots doivent paraître
   pour un même lapin sur les deux lignes.

Le même champ **Accepter un code** sert à tout : mariage, naissance ou béguin. C'est le lapin qui
donne le code qui a choisi ; celui qui l'accepte apprend, s'il ne peut pas, pourquoi (« Ce lapin
est déjà marié », « C'est déjà un lapin de la famille »…). **Annuler le code** efface le code en
cours. Un code expiré ne sert plus : il faut en redemander un.

La rubrique **Famille** de la ligne montre ce que le lapin peut faire, selon sa situation :

| Situation | La ligne dit | Boutons |
|---|---|---|
| Sans famille | « Ce lapin n'a pas de famille. » | Demander en mariage |
| En couple | « Pompon et Caramel, mariés depuis le 3 mai 2027. » (sans date connue : « Pompon et Caramel sont mariés. »), les prochaines noces (« Le 3 mai 2028 : noces de trèfle. »), les lapereaux (« Lapereaux : Praline, Myrtille (2, jusqu'à 6). ») | Accueillir un lapereau, Changer le nom ou la date, Divorcer |
| Parent seul (des lapereaux, plus de conjoint) | les lapereaux | Accueillir un lapereau, Demander en mariage, Changer le nom, Quitter la famille |
| Lapereau au terrier de ses parents | « Pompon, lapereau de Biscotte et Flocon. » | Demander en mariage (il partira fonder sa famille), Quitter le terrier |
| Famille d'avant la 1.17 | « Une famille d'avant la 1.17, sans rôles : ni couple ni lapereaux. » | Demander en mariage (fait entrer un lapin, comme avant), Quitter la famille |

Un parent seul qui se remarie garde ses lapereaux : le nouveau conjoint entre dans le terrier, et
la famille redevient un couple avec ses lapereaux. Un lapin marié sur Mastodon, ou dont une
demande y est en cours, ne reçoit ni Demander en mariage ni Accueillir un lapereau : la ligne le
dit, et renvoie à la ligne Mastodon.

Le tableau des lapins de la famille gagne une colonne **Rôle** : conjoint, parent, lapereau, ou
« de la famille » (une famille d'avant, ou un lapin dont le rôle n'est confirmé par personne).

### Les lapereaux

En couple (ou parent seul), **Accueillir un lapereau** donne un code à recopier sur un autre
lapin, sans famille ni conjoint : ce lapin **naît** dans la famille. Toute la famille, le
nouveau-né compris, joue une berceuse, en lumières douces ; le lapereau prend le nom de famille.
Une famille compte **huit lapins** au plus (le couple et six lapereaux) : à huit, la ligne dit
« La famille est complète (8 lapins) ».

Un lapin qui a déjà des parents ne peut pas naître ailleurs, et un lapin marié ne peut pas
naître du tout. Il n'y a pas de mariage entre lapins d'un même terrier.

Un lapereau qui veut fonder sa propre famille clique sur **Demander en mariage** (ou accepte un
code de mariage) : il **quitte le terrier** de ses parents et forme un nouveau couple. Il peut
aussi **Quitter le terrier** seul. Dans les deux cas, il reste le lapereau de ses parents dans
l'arbre de la famille, et ses parents apprennent son mariage (un clin d'œil rose) ; à la naissance
de son premier lapereau, ils deviennent grands-parents.

### Le nom de famille et les noces

**Changer le nom ou la date** (en couple) change le nom de famille, pour toute la famille, et
corrige la date du mariage (entre le 1er janvier 2005, l'année du premier Nabaztag, et
aujourd'hui). Le nom suit les règles d'un nom de lapin : 40 caractères au plus. La ligne le
demande au lapin, qui l'écrit et le dit à la famille dès qu'il est connecté. Si les deux conjoints
le changent en même temps, le dernier gagne, le même partout.

Chaque année, le jour du mariage, le lapin fête les **noces** avec la musique du mariage, aux
heures de la ligne [Anniversaires](anniversaires.md), qui les montre (« Mariage avec Caramel »).
La première année, ce sont les noces de trèfle, puis de luzerne, de carotte… La ligne Garenne dit
les prochaines : « Le 3 mai 2029 : noces de luzerne. »

### L'arbre de la famille

**Arbre de la famille** (replié) montre, en listes emboîtées, deux générations au-dessus et deux
au-dessous : les grands-parents, les parents, le couple, ses lapereaux (« parti du terrier » pour
ceux qui sont partis), et les lapereaux de ceux qui ont fondé leur famille (« Chez Grain et Plume
(du Trèfle) : Mûre, Lin »). Seulement des noms : un lapin ne connaît la clé que de ses parents et
de ses lapereaux.

### Divorcer, quitter, ne plus attendre

- **Divorcer** : le lapin qui divorce quitte le terrier et se retrouve sans famille ; l'autre
  garde le terrier, le nom et les lapereaux. Sans lapereaux, l'autre garde le terrier et le nom.
  La ligne le dit à côté du bouton.
- **Quitter le terrier** (un lapereau), **Quitter la famille** (les autres) : le même départ.
- **Ne plus l'attendre** : un lapin de la famille qui ne donne plus de nouvelles depuis trois
  mois (un lapin en 1.17 en donne chaque semaine) peut être retiré de la famille de **ce** lapin
  seulement. S'il revient, c'est-à-dire s'il écrit de nouveau un livret qui compte encore ce lapin,
  il est de nouveau de la famille, tout seul. C'est aussi le chemin d'une clé perdue (carte
  changée sans [sauvegarde](nabzctl.md)) : on n'attend plus l'ancienne clé, puis on ré-invite le
  lapin. Si l'ancienne clé a pu tomber dans d'autres mains (une carte jetée, un lapin donné sans
  être remis à neuf), ne plus l'attendre ne suffit pas : quittez la famille, puis refaites-la
  avec des codes neufs. Rien de tel pour un lapin en 1.16 : son silence ne se mesure pas.

Dans tous les cas, ceux qui restent jouent le son d'adieu. Si le lapin n'est pas connecté, la
demande se fait dès qu'il l'est.

### Au fond du pré : les béguins

Un **béguin**, c'est un lien discret avec un lapin d'une autre famille, en plus de la sienne : tout
lapin peut en avoir, marié ou non. La rubrique **Au fond du pré**, repliée en bas de la famille, ne
nomme personne tant qu'on ne l'ouvre pas.

- **Donner un code de béguin** : le code s'accepte, sur l'autre lapin, dans le même champ
  **Accepter un code**. Trois béguins au plus pour chacun ; les deux lapins doivent être en 1.17
  ou plus.
- Chaque soir, vers le coucher du soleil (celui de la ville de la ligne Météo, entre 17 h et
  21 h 30 ; 19 h sans ville), le lapin envoie un rendez-vous à chacun de ses béguins : s'il est
  éveillé, une oreille du béguin frémit un peu, une lueur pâle au nez, sans aucun son. L'heure du
  pré est décalée au hasard (jusqu'à une demi-heure), pour ne pas dire la ville. La rubrique note
  le dernier rendez-vous.
- **Laisser passer ce béguin** y met fin, discrètement. Un béguin sans rendez-vous pendant 30
  jours passe de lui-même (« Un béguin est passé », montré une semaine). Un béguin qui entre
  dans la famille s'efface.
- **La famille n'en voit rien** : l'interface et les messages de la famille ne montrent jamais
  les béguins, ni au conjoint, ni à ses lapins, ni aux personnes autorisées (aucune commande ne
  les nomme). La rubrique se lit pourtant sur la page du lapin, en l'ouvrant. Et un curieux qui lit
  les relais peut voir qu'un lapin écrit chaque soir à une clé hors de la famille (voir
  [Vie privée et sécurité](#vie-privée-et-sécurité)).

### Avec un lapin d'avant la 1.17

Un lapin en 1.16 se marie toujours avec un lapin en 1.17 : il voit une famille d'avant, sans rôles,
et tout marche comme avant (oreilles, clins d'œil, cadeaux). Il ne peut pas prendre de béguin. Il ne
répond pas au code recopié par un lapin déjà en famille (ou en couple) : le code expire sans
réponse ; il faut d'abord le mettre à jour. Une famille d'avant de deux lapins qui passent tous deux
en 1.17 devient un couple (date du mariage : le jour de la mise à jour, à corriger dans **Changer
le nom ou la date**) ; à trois ou plus, elle reste une famille d'avant (pour passer au nouveau modèle : se
quitter et se remarier). Si un lapin de la famille revient en 1.16, il redevient un lapin d'une
famille d'avant ; rien n'est effacé : revenu en 1.17, il retrouve rôles, arbre et béguins.

## Dans la famille

- **Les oreilles** : bougées à la main sur un lapin, elles prennent la même position sur les
  autres, avec un petit son. Un lapin qui dort ou qui est occupé les bouge à son réveil. Un
  lapin rallumé reprend la dernière position connue de la famille.
- **Le clin d'œil** : un appui sur la tête d'un lapin fait clignoter les autres en rose.
- **« Je pense à toi »** (1.15) : une personne autorisée envoie `/pense` (voir
  [plus bas](#les-personnes-autorisées-à-écrire-au-lapin)) ; le lapin choisi, ou toute la
  famille, joue un petit son et fait battre son nez en rose.
- **Faire danser un autre lapin** (1.15) : `/fairedanser` envoie une chorégraphie enregistrée de
  ce lapin (page Chorégraphies) à un lapin de la famille, ou à tous : ils la dansent. Une
  chorégraphie d'une minute et de quelques dizaines de pas au plus (sinon : « Cette chorégraphie
  est trop longue pour être envoyée »).

Ces deux cadeaux sont **éphémères** : un lapin qui dort, qui est occupé plus d'une minute ou
qui n'est pas connecté à ce moment ne les voit pas, et ne les garde pas pour son réveil. Un
lapin encore en 1.14 ou avant les ignore aussi. Un lapin joue **un cadeau par minute** de chaque
lapin de la famille au plus : les autres de la même minute sont ignorés (le clin d'œil, lui,
passe toujours).
- **Le salut de la Journée du lapin** (1.20) : le quatrième samedi de septembre, chaque lapin qui
  fête la [Journée internationale du lapin](anniversaires.md#la-journée-internationale-du-lapin-120)
  salue toute sa famille quand il la fête, une seule fois ce jour-là, même s'il redémarre (1.22) ;
  chaque lapin salué fait battre son corps aux couleurs de la carotte, avec un petit son. Un lapin
  ne danse qu'un salut en 20 heures, d'où qu'il vienne (huit lapins qui se saluent en même temps
  dansent chacun une fois), et ne répond rien. Le salut est éphémère comme les cadeaux, et ne porte
  aucun texte ; un lapin qui ne fête pas la Journée ne le joue pas, un lapin d'avant la 1.20
  l'ignore.
- **Partager un tag** (1.16) : une radio, un podcast, un livre audio ou une chorégraphie, mis
  par l'autre lapin sur un de ses tags (voir [plus bas](#partager-un-tag-116)).
- **Quitter la famille** : voir [Divorcer, quitter, ne plus attendre](#divorcer-quitter-ne-plus-attendre).

Personne ne peut exclure un autre lapin de la famille des autres : seul un lapin peut quitter sa
famille (« Ne plus l'attendre » n'agit que sur ce lapin). La famille se fait confiance.

Les sons sont ceux du [mariage sur Mastodon](protocole-mastodon.md) (dossier `nabmastodond` des
sons du lapin) : la musique du mariage pour la cérémonie, un petit son quand les oreilles bougent,
le son d'adieu au départ d'un lapin.

## Partager un tag (1.16)

Un lapin de la famille peut **partager** avec un autre une radio, un podcast, un livre audio ou
une chorégraphie : l'autre lapin le met sur un de ses propres tags NFC. Rien d'autre ne se
partage (ni webhook, ni IFTTT, ni l'extinction du lapin).

**Pour envoyer**, deux chemins :

- dans la page **Tags NFC**, lisez un tag de ce lapin qui joue une radio, un podcast, un livre
  audio ou une chorégraphie : sous le tag, **Partager avec la famille** demande **À quel lapin ?**
  (un lapin de la famille, choisi d'abord, ou toute la famille), puis **Envoyer** ; la page dit
  ensuite à qui c'est parti. Sans famille, une note dit de marier d'abord le lapin dans la ligne
  Garenne ;
- par message privé, une personne autorisée envoie `/partager` : le lapin demande quoi (une
  radio, un podcast, un livre audio, une chorégraphie), lequel, puis à quel lapin ; une question
  qui n'a qu'une réponse n'est pas posée, et `/partager fip` cherche « fip » dans les quatre listes.

**Pour recevoir**, rien à faire sur le moment : le lapin qui reçoit fait un clin d'œil rose, sans
son (rien s'il dort). La page Lapin le signale, et la page **Tags NFC** montre la rubrique
**Reçu de la famille** : chaque partage dit qui l'a envoyé, quel jour, et, pour une radio ou un
podcast, son adresse. **Mettre sur un tag**, puis posez un tag sur le nez du lapin ; le lapin
retient ce tag (rien n'est écrit dessus), et la radio, le podcast, le livre ou la chorégraphie
s'ajoute à ses listes s'il n'y est pas déjà. Si le tag lance déjà autre chose, la page demande
d'abord ; sinon, prenez un autre tag. Sans lecteur NFC, le bouton devient **Ajouter à mes
radios** (podcasts, livres audio, chorégraphies). **Refuser** l'efface.

Quelques cas :

- un nom déjà pris dans la liste du lapin (une autre radio « FIP ») : la page propose un autre
  nom, par exemple « FIP (Léo) », que l'on peut changer, puis on appuie de nouveau sur **Mettre
  sur un tag**, sans reposer le tag ;
- une chorégraphie reçue garde son titre ; son nom de fichier est fait du titre ;
- un livre audio vient du catalogue du lapin qui le reçoit, et la page le nomme comme ce
  catalogue : si les livres audio sont éteints, si la langue du livre n'est pas dans les
  **Langues des livres** ou si le catalogue n'est pas encore copié, la page dit quoi faire, et le
  partage attend ;
- un lapin éteint, sans Internet ou encore en 1.15 ne reçoit rien : il faut renvoyer plus tard ;
- un même lapin reçoit au plus un envoi par minute de chaque lapin : sinon la page (ou la
  réponse à `/partager`) demande d'attendre une minute ;
- un lapin garde huit partages au plus, les plus récents ; ceux d'un lapin qui quitte la famille
  partent avec lui.

Ce qui part et ce qui arrive est vérifié : une adresse du réseau de la maison (une radio sur une
adresse IP locale, le lapin lui-même) n'est jamais envoyée ni acceptée, une adresse de podcast
avec un mot de passe n'est pas envoyée. Avant de l'ajouter, le lapin qui reçoit une radio
l'essaie par Internet seulement, comme une radio de l'[annuaire](radios.md) : une radio qui mène
à la maison, même par son nom, ne répond pas. Un podcast reçu est lu de même par Internet
seulement, à chaque relève de son flux : ni son adresse, ni son nom, ni une redirection ne mènent
le lapin à la maison. L'adresse entière part chez l'autre lapin : une adresse qui porte un jeton
(`?token=…`) le donne avec elle. Un nom de machine public qui mènerait plus tard vers la maison
(« rebinding DNS ») n'y mène pas non plus : le lapin vérifie de nouveau l'adresse chaque fois
qu'il joue la radio (1.19, voir [Radios](radios.md#quand-le-lapin-joue-une-radio)). Le détail est
dans le [protocole de la Garenne](protocole-garenne.md#les-événements).

## Les personnes autorisées à écrire au lapin

Dans la section **Personnes autorisées à écrire au lapin**, ajoutez un nom et la clé publique
Nostr de la personne (`npub1…`), telle que l'affiche son application Nostr. En haut de la ligne,
la **Clé du lapin** (`npub1…`, bouton **Copier**) : c'est à elle que la personne écrit, en
message privé, depuis Amethyst, 0xchat, Primal, Coracle… (NIP-17) ou **Damus** (qui envoie
encore l'ancien format NIP-04, pris en charge lui aussi). Dès qu'une personne est autorisée, le
lapin publie un profil (son nom, « Nabaztag (nabz) », sans image) et la liste de ses relais :
l'application le trouve et affiche son nom.

Autorisez la clé **avant** que la personne écrive : un message envoyé avant son autorisation est
ignoré (à une minute près, l'écart des horloges) ; il suffit de le renvoyer.

**Retirer** une personne (« Retirer cette personne ? Ses messages programmés pas encore dits sont
supprimés avec elle. ») lui coupe l'accès : le lapin ne lit plus ses messages, et ses messages
programmés (`/programmer`) qui n'ont pas encore été dits sont supprimés.

Damus envoie ses messages NIP-04 **à ses propres relais** : le lapin doit en avoir au moins un en
commun avec la personne (`wss://nos.lol` est dans les relais par défaut des deux). Les applications
NIP-17 récentes écrivent aux relais de messages que le lapin publie (NIP-17, kind 10050).

Le lapin **répond** dans la même conversation, du même format que le dernier message de la
personne (NIP-17, ou NIP-04 si elle écrit depuis Damus). Il envoie sa réponse aux relais où la
personne lit ses messages (deux au plus de sa liste NIP-17, kind 10050) ; s'il ne trouve pas
cette liste, à ses propres relais (ceux de la ligne). Les relais d'une personne ne voient jamais
les réponses faites aux autres.

Ce que le lapin fait d'un message :

| Message | Effet |
|---|---|
| `/aide` | La liste des commandes que la personne peut envoyer. |
| `/oreilles 4 12` (ou `/ears 4 12`) | Les oreilles gauche et droite vont aux positions données (0 à 16), et bougent chez toute la famille. Tant que la Garenne démarre (elle attend l'heure du réseau), « La Garenne n'est pas encore prête : réessaie dans un moment. » |
| `/meteo` | Le lapin dit la météo d'aujourd'hui, puis celle de demain (ligne Météo). |
| `/meteo Moscou dimanche` | La prévision de Météo-France pour une ville et un jour, en réponse écrite ; dite aussi par le lapin s'il est inscrit sur un serveur de messages (comme sur [Telegram](telegram.md#la-météo-dailleurs-un-jour-donné-17)). |
| `/dormir`, `/reveiller` | Le lapin s'endort ou se réveille, en passant outre l'horaire de l'Horloge (comme sur [Telegram](telegram.md#dormir-et-réveiller)). |
| `/taichi`, `/humeur` | Son tai chi ; une humeur au hasard. |
| `/cadavre` | Une phrase drôle tirée au hasard, un [cadavre exquis](cadavres.md), écrite en réponse (1.25). |
| `/recaler` | Les oreilles du lapin font un tour complet, puis reviennent droites, comme le geste [Recaler les oreilles](interface-web.md#les-gestes) (1.20) ; rien ne bouge chez la famille. Une fois par minute au plus ; avec un pilote des oreilles trop ancien, le lapin demande d'être mis à jour. |
| `/danse` | Une chorégraphie : le lapin envoie la liste numérotée ; `/danse 2` ou `/danse valse` la choisit tout de suite. |
| `/podcast` | Le dernier épisode d'un podcast (ligne Podcasts), de même au choix. |
| `/radio` | Une radio (ligne Radio, voir [Radios](radios.md)), de même au choix (`/radio fip`). |
| `/message texte` | Un message vocal pour un lapin (ligne Messages) : le lapin demande quel lapin le dira, puis sur quel ton ; `/message` seul demande d'abord le texte. |
| `/programmer demain 9h texte` | Un message que ce lapin dira plus tard, au jour et à l'heure dits ; il demande le ton (1.8, comme sur [Telegram](telegram.md#faire-dire-un-message-plus-tard-18)). |
| `/programmes` | Les messages que la personne a programmés et pas encore dits, numérotés : « Réponds par son numéro pour l'annuler. » (1.8). |
| `/famille` | La famille de ce lapin (1.17) : « Famille des Carottes : Biscotte et Flocon, mariés depuis le 3 mai 2027 (noces de luzerne le 3 mai). Lapereaux : Praline, Myrtille. » ; pour un lapereau, ses parents. Jamais les béguins. |
| `/pense` | « Je pense à toi » à un lapin de la famille (1.15) : le lapin envoie la liste numérotée de la famille, avec le rôle de chacun depuis la 1.17 (« 1. Caramel (conjoint) »), « Toute la famille » en dernier ; `/pense Tom` le choisit tout de suite. |
| `/fairedanser` | Une chorégraphie de ce lapin, dansée par un lapin de la famille (1.15) : le lapin demande laquelle, puis à quel lapin. |
| `/partager` | Une radio, un podcast, un livre audio ou une chorégraphie de ce lapin, envoyé à un lapin de la famille pour qu'il le mette sur un tag (1.16) : le lapin demande quoi, lequel, puis à quel lapin ; `/partager fip` le choisit tout de suite. Voir [Partager un tag](#partager-un-tag-116). |
| `/etat`, `/redemarrer`, `/eteindre` | Seulement pour une personne dont la case **Peut redémarrer et éteindre le lapin** est cochée : l'état du lapin (version de nabz et date de son installation, mémoire, température, services…), le redémarrer, l'éteindre. |
| `/mettreajour`, `/relancer`, `/journal` | L'[aide à distance](#laide-à-distance) (1.15, `/journal` en 1.19) : seulement si l'interrupteur **Permettre l'aide à distance** du lapin est allumé, et pour une personne qui peut redémarrer le lapin. |
| Une autre commande (`/xyz`) | « Je ne connais pas cette commande », avec un rappel de `/aide`. Elle n'est pas lue à voix haute. |
| Tout autre texte | Un clin d'œil rose ; puis le texte est lu à voix haute si **Les lire à voix haute** est coché (coupé à 280 caractères). Au premier texte de chaque personne depuis le démarrage du lapin, il répond « Je le dis à voix haute. /aide pour mes commandes. » (ou « Clin d'œil ! /aide pour mes commandes. » s'il ne le lit pas) ; ensuite, pas de réponse, sauf si le texte ne peut pas être lu (voir plus bas). |

Quand le lapin propose un choix, il envoie une liste numérotée : la personne **répond par le
numéro** (« 2 »), dans les dix minutes, une fois (le choix fait, un nombre redevient un texte).
La liste de `/programmes` aussi : « 2 » annule le deuxième message (« Message annulé : je ne le
dirai pas. »), et un autre numéro ensuite est un texte ; pour en annuler un autre, renvoyez
`/programmes`. Chaque personne ne voit et n'annule que ses messages ; la ligne Messages de
l'interface web les voit tous (« Nostr : Léa »).
Pour **redémarrer, éteindre, mettre à jour ou relancer un service**, il demande de **répondre
OUI dans les deux minutes** ; seule la
personne qui a demandé peut confirmer, « non » annule, et tout autre texte reçoit « Réponds OUI
ou NON. ». Ces conversations restent dans la mémoire du lapin, jamais en base : un lapin
redémarré les oublie.

**Deux niveaux.** Par défaut, une personne autorisée a les commandes de la famille. La case
**Peut redémarrer et éteindre le lapin**, sur la ligne de chaque personne, lui ouvre aussi
`/etat`, `/redemarrer` et `/eteindre` ; décochée, ces commandes reçoivent un refus poli.

Les réponses sont en français, comme les commandes ; seule la météo d'ailleurs
(`/meteo Moscou dimanche`) répond dans la langue du lapin.

La lecture passe par le serveur de messages de la ligne [Messages](messages.md) : le lapin doit
y être inscrit, et le texte va à ce serveur pour être dit. Les messages d'une personne qui n'est
pas dans la liste sont ignorés, de même qu'un message de plus de dix minutes, ou écrit avant le
démarrage du service (un lapin rallumé ne répète pas ce qu'il a déjà dit) ou avant l'autorisation
de la personne. Une personne peut envoyer six messages par minute, et reçoit dix réponses par
minute au plus. Elle peut faire dire cinq textes par heure, en comptant les textes lus, la météo
d'ailleurs dite, les messages vocaux (`/message`) et les messages programmés (`/programmer`) ;
au-delà : « Trop de messages vocaux pour l'instant, réessaie plus tard. » Les textes sont lus
l'un après l'autre, avec ceux de [MQTT](mqtt.md) et la météo d'ailleurs : quatre au plus
attendent leur tour (au-delà : « Le lapin en dit déjà d'autres : réessaie dans un moment. »), et
un texte qui attend depuis plus de dix minutes n'est plus lu. Mêmes règles pour les messages
NIP-04 (Damus) ; ceux des autres sont écartés dès leur arrivée, sans calcul. Ni les messages ni
les réponses ne sont écrits dans les journaux.

Les messages programmés (`/programmer`) attendent sur le lapin : dix au plus par personne
(« Tu as déjà 10 messages programmés qui attendent d'être dits : annules-en un avec
/programmes, ou réessaie quand l'un d'eux sera passé. »), vingt au plus d'où qu'ils viennent,
et le lapin prépare leurs voix à son rythme. La veille d'un message programmé dont la voix n'est
toujours pas prête, le lapin prévient la personne, une fois, comme sur
[Telegram](telegram.md#faire-dire-un-message-plus-tard-18) ; si sa réponse ne peut pas partir à
ce moment (trop de réponses cette heure-là), il réessaie plus tard.

Le message NIP-17 d'une personne qui n'est pas dans la liste laisse une ligne dans le journal de
nabz (`journalctl -u nabz | grep "unknown sender"`) : « people: message ignored: unknown sender »,
avec le début de sa clé (`sender=npub1qpzry9x`, douze caractères : de quoi la reconnaître dans
son application avant de l'autoriser, pas sa clé entière). La clé n'est écrite qu'une fois
vérifiée la signature de son message : personne ne peut y faire paraître la clé d'un autre.
Chaque clé est nommée une fois par dix minutes au plus, huit clés au plus dans ces dix minutes ;
`others` compte les messages d'inconnus ignorés depuis la ligne précédente. Jamais le texte.
Un message NIP-04 (Damus) d'une personne qui n'est pas dans la liste n'arrive pas jusque-là :
écarté dès son arrivée, il ne laisse aucune ligne.

## Les alertes

Depuis la 1.15, le lapin peut **écrire lui-même** aux personnes autorisées quand quelque chose
ne va pas, en message privé, comme ses réponses. Rien ne part par défaut : allumez **Reçoit les
alertes** sur la ligne de chaque personne qui doit les recevoir. Dans les réglages de la ligne
(allumée), **Alertes à envoyer** choisit lesquelles (les trois sont allumées par défaut ; comme
les autres interrupteurs de la ligne, chacun s'enregistre dès qu'on le touche) :

| Alerte | Message |
|---|---|
| Quand une nouvelle version de nabz sort | « 🆕 Une nouvelle version de nabz est disponible : 1.16.0. Pour l'installer : page Système de l'interface du lapin. » Le lapin regarde toutes les six heures ; chaque version n'est annoncée qu'une fois. |
| Quand un service du lapin s'arrête sans cesse | Trois lignes : « ⚠️ La ligne « Météo » du lapin s'arrête sans cesse. Elle repart toute seule ; si ça dure, redémarre le lapin. », « Avec l'aide à distance : /relancer relance un de ses services (si tu as le droit de redémarrer le lapin) ; /journal donne ses dernières erreurs, à envoyer à qui t'aide. », puis « Aide : » et le lien vers [L'aide à distance](#laide-à-distance). Envoyée après trois arrêts en trente minutes. Depuis la 1.22, l'alerte cite `/relancer` et `/journal` : le propriétaire peut ainsi relancer le service, ou faire suivre les erreurs à la personne qui l'aide. Une fois par série d'arrêts. Le service est nommé par la ligne qui le règle, comme sur la page Services. |
| Quand l'air de la pièce est trop sec ou trop humide (ligne Pièce) | « 🌡️ Pièce : L'air est trop sec. », en même temps que l'alerte que dit le lapin : seulement si **Prévenir si l'air est trop sec ou trop humide** est coché ([La pièce](interface-web.md#la-pièce)). |

Chaque alerte part une fois. Le texte dit le nécessaire, jamais un chiffre de la pièce ni une
adresse. Si aucun relais n'est connecté, l'alerte attend une heure au plus (huit alertes au
plus) ; un lapin redémarré entre-temps l'oublie. Au retour d'un relais, les services tombés
entre-temps partent dans un seul message (« Les lignes « Météo » et « Mastodon » du lapin
s'arrêtent sans cesse… »). Le lapin éteint ou planté n'écrit rien, et si c'est le service des
messages lui-même qui tombe, aucune alerte ne part : les alertes ne remplacent pas un vrai
système de surveillance.

## L'aide à distance

Pour un proche qui aide de loin, par exemple pour le lapin d'un parent. **Désactivée par
défaut** : sur le lapin du parent, quelqu'un sur place allume **Permettre l'aide à distance**
dans les réglages de la ligne Garenne (allumée). Ensuite, les personnes dont la case **Peut redémarrer et éteindre
le lapin** est cochée peuvent, par message privé, et, depuis la 1.20.0, les comptes associés au
[bot Telegram](telegram.md#laide-à-distance-120) du lapin, dans Telegram :

- `/etat` : voir l'état du lapin (version et date de la dernière installation, mémoire,
  température, services…), comme avant ;
- `/mettreajour` : lancer sa mise à jour, la même que le bouton de la page Système. Le lapin
  demande de répondre **OUI** dans les deux minutes (« La mise à jour prend de 5 à 30 minutes ;
  si elle échoue, le lapin revient tout seul à sa version d'avant. ») ;
- `/relancer` : relancer un de ses services, au choix dans une liste fermée : nabz (les
  services : météo, Garenne…), nabd-rs (lumières, oreilles, sons), nabweb (l'interface web),
  nabz-bt (le Bluetooth). Le lapin demande aussi de répondre **OUI** dans les deux minutes
  (« Vraiment relancer nabd-rs (lumières, oreilles, sons) ? »). Relancer nabz coupe aussi la
  conversation une minute ;
- `/journal` (1.19) : recevoir les dernières erreurs du lapin, pour comprendre une panne de
  loin quand personne sur place n'a de terminal (un lapin qui ne dit plus ses messages, par
  exemple). Sans OUI (il ne change rien) : le lapin répond « Je lis le journal du lapin… »,
  puis, quelques secondes plus tard, envoie les avertissements et les erreurs des dernières
  24 heures de ses services (nabz, nabd-rs, nabweb, nabz-wifi, nabz-bt, la mise à jour…), les
  vingt plus récents, ou « Rien à signaler ». Chacun tient en deux lignes, faites pour un
  téléphone : l'heure et le service (« 30/12 15:05, nabz, avertissement : »), puis le message.
  Ce qui pourrait nommer la maison y est masqué : les adresses IP et MAC (« [IP] »,
  « [MAC] »), les e-mails (« [e-mail] »), les noms des machines de la maison (« [machine] »),
  les identifiants écrits dans une adresse web (« [identifiants] »), ce qui ressemble à un
  jeton (« [jeton] ») et les valeurs des réglages (« [valeur] »). Les noms des réseaux Wi-Fi
  deviennent « [réseau] » : ceux que le lapin connaît, partout où ils sont écrits, et les autres
  quand ils sont écrits entre guillemets après « SSID », « network », « connection » ou
  « réseau », comme le font les programmes du Wi-Fi. Une demande à la fois, une par minute au
  plus, même si la ligne Garenne est éteinte puis rallumée entre les deux.

**Rien d'autre** : ni commande du système, ni fichier, ni réglage (`/journal` ne prend aucun
réglage : il envoie toujours la même chose). Interrupteur éteint, ces commandes répondent
« L'aide à distance n'est pas activée sur ce lapin… », même au milieu d'une question
(l'interrupteur est vérifié au moment de l'action).

**Un seul interrupteur pour Telegram et Nostr** (1.20.0) : **Permettre l'aide à distance** vaut pour
les deux, avec les mêmes règles (la même question, les mêmes deux minutes, le même `/journal` par
minute au plus, quel que soit le canal qui le demande). Sur Telegram, la confirmation est le bouton
**Oui, mettre à jour** (ou **Oui, relancer**) au lieu de OUI, et le droit est celui de
`/redemarrer` : tout compte associé. L'interrupteur ne compte que si la ligne Garenne est allumée,
comme la page le montre : ligne éteinte, il est caché, et l'aide à distance est coupée sur les deux
canaux. Un lapin piloté seulement par Telegram allume donc la ligne Garenne pour la permettre, sans
marier le lapin ni ajouter personne.

Chaque action est **journalisée** : le journal de nabz (`journalctl -u nabz | grep "remote help"`,
sans nom ni clé), celui du script de root (`journalctl -u nabz-aide-distance` : ce qu'il a fait ou
refusé, « demande refusée », « trop ancienne ») et la ligne Garenne du lapin, qui montre les cinq
dernières (« 28 décembre, 10:15 : Mise à jour lancée, par Tom », « Lumières, oreilles et sons
relancés, par Tom », « Dernières erreurs envoyées, par Léa (Telegram) »). Un compte Telegram y est
suivi de « (Telegram) », pour qu'il ne passe pas pour une personne de la Garenne (son nom coupé s'il
est trop long). L'action est notée avant d'être demandée à root : pas d'action sans trace. Le lapin
ne le dit pas à voix haute : une mise à jour ou un service relancé couperait sa phrase.

Comment ça marche : nabz n'a aucun droit sur le système. Il écrit un seul mot (`upgrade`, ou le
nom du service) dans `/run/nabz/aide-distance` (en mémoire : jamais sur la carte SD ni dans une
sauvegarde) ; une unité systemd de root (`nabz-aide-distance.path`) le voit, et le script
`/opt/nabz/bin/nabz-aide-distance` sort d'abord la demande du dossier de nabz (renommée dans
`/run`, à root : nabz ne peut plus la changer), vérifie que c'est un fichier ordinaire de moins
de deux minutes, lit ce mot, le compare à sa liste fermée, efface le fichier, puis lance
`nabweb-upgrade.service` (la mise à jour de la page Système) ou relance le service. Tout autre
contenu est ignoré ; le script est arrêté s'il dure plus de 15 secondes.

Pour `/journal`, le script lance lui-même `journalctl`, toujours avec les mêmes arguments (les
services de nabz, 24 heures, 20 lignes au plus, celles d'un avertissement ou d'une erreur, les
plus récentes d'abord), et écrit la réponse dans `/run/nabz-aide-distance.journal` (en
mémoire ; à root, lisible par le groupe nabz seulement, 32 Kio au plus), que nabz relit, met en
forme et masque (`src/commands/journal.rs`). nabz l'attend 20 secondes au plus, à part : les
autres messages ne l'attendent pas. nabz ne gagne ainsi aucun droit : ni sudo (impossible sous
`NoNewPrivileges`), ni le groupe `systemd-journal`, qui lui ouvrirait tout le journal du
système.

## Piloter le lapin depuis la maison, sans port ouvert

Pour les bricoleurs : cette section suppose un script et l'outil nak.

Un script, ou Home Assistant, peut piloter le lapin avec les mêmes messages privés : rien à
ouvrir sur la box, le lapin va lui-même chercher ses messages chez les relais. Les commandes
existantes suffisent : `/oreilles 4 12`, `/dormir`, `/reveiller`, `/taichi`, `/humeur`,
`/danse 2`, `/radio fip`, `/podcast 1`, `/meteo`, `/pense`, ou un texte à dire à voix haute.

1. Créez une **clé à part** pour la maison, jamais la vôtre : par exemple avec
   [nak](https://github.com/fiatjaf/nak), `nak key generate` (la clé secrète, en hexadécimal),
   puis `nak key public <clé secrète>` (la clé publique). Gardez la clé secrète dans un fichier
   lisible par le seul script.
2. Sur le lapin, ajoutez cette clé publique aux **Personnes autorisées** (nom : « Maison »), sans
   cocher **Peut redémarrer et éteindre le lapin** : une clé volée ne pourrait alors que ce que
   fait une personne sans la case (oreilles, danses, radio, textes dits à voix haute, cadeaux à
   la famille), jamais redémarrer, éteindre ou mettre à jour le lapin.
3. Le script envoie un message privé au lapin. Avec nak, en NIP-04 (le plus simple), à un des
   relais de la ligne Garenne :

```sh
#!/bin/sh
# Fait bouger les oreilles du lapin. Exemple : les clés et le relais sont FACTICES.
set -eu
CLE=$(cat /etc/maison/nabz.cle)       # clé secrète de la maison (hexadécimal), jamais dans le script
LAPIN=0000000000000000000000000000000000000000000000000000000000000001  # clé du lapin (hex, factice)
RELAIS=wss://relay.example.org
CHIFFRE=$(nak encrypt --nip04 --sec "$CLE" -p "$LAPIN" "/oreilles 4 12")
nak event --sec "$CLE" -k 4 -p "$LAPIN" -c "$CHIFFRE" "$RELAIS"
```

`nak key public`, `nak decode npub1…` (pour passer la clé du lapin, `npub1…`, en hexadécimal) et
les options de `nak encrypt` peuvent varier d'une version de nak à l'autre : voir `nak --help`.
Dans Home Assistant, un `shell_command` appelle ce script. Le lapin répond par un message privé
que le script peut ignorer.

Les règles de toutes les personnes s'appliquent : six messages par minute au plus, un message de
plus de dix minutes ignoré (un relais qui le rejouerait n'y peut rien), une seule fois chaque
message, tant que nabz ne redémarre pas.

## Les relais

Les lapins d'une famille doivent avoir **au moins un relais en commun**. Trois relais publics
sont proposés par défaut, choisis après essai : `wss://nos.lol`, `wss://relay.primal.net` et
`wss://nostr.mom`. La ligne en montre le nombre de connectés ; on peut en retirer ou en ajouter
(huit au plus, adresse `wss://` ; `ws://`, non chiffré, seulement pour un relais de la maison :
un nom sans point, en `.local` ou `.lan`, ou une adresse privée). Un relais qui exige une
authentification (NIP-42, souvent pour lire les messages privés) convient aussi : le lapin lui
prouve sa clé, tout seul. Un relais perdu est rappelé de lui-même, de plus en plus espacé (jusqu'à 5
minutes).

Si vous avez accepté que le lapin soit compté (page Système, section **Compter les lapins**), les
deux premiers relais publics de cette liste reçoivent aussi, une fois par jour, son compte, même
quand la Garenne est éteinte : voir [Ce que le lapin envoie](envois.md).

## Vie privée et sécurité

- **Ce que voient les relais** : les clés publiques, quelle clé écrit à quelle autre (en clair),
  quand et combien (une oreille bougée, un clin d'œil se voient comme une activité), la taille
  des messages, que ce sont des lapins nabz (leurs types de messages sont propres à nabz), le
  dernier état de chaque lapin (chiffré, gardé par le relais) et l'adresse IP du lapin.
  **Jamais** la position des oreilles, les noms ni les textes, chiffrés pour chaque destinataire
  (NIP-44).
- **Les messages NIP-04 (Damus)** montrent aux relais, en clair, qui écrit au lapin et quand
  (NIP-17 le cache derrière une clé jetable) ; leur texte reste chiffré. Le lapin demande aux
  relais les messages NIP-04 qui lui sont adressés, sans nommer les personnes de la liste : un
  relais ne voit que celles qui lui écrivent vraiment, là où elles écrivent.
- **Le profil public** du lapin (kind 0) et ses listes de relais (kinds 10002 et 10050), publiés
  seulement tant qu'une personne est autorisée (repris, vides, ensuite), disent qu'il s'agit d'un
  Nabaztag, son nom et ses relais publics : jamais les membres de la famille, jamais un relais de
  la maison (`ws://`, adresse privée, nom en `.lan` ou `.local`).
- **Les réponses du lapin** (NIP-17) sont dans une enveloppe d'une clé jetable, datée d'un
  moment pris au hasard dans les deux jours passés : les relais ne voient ni qui répond, ni
  quand. Une réponse NIP-04 montre, comme le message, qui écrit à qui. Les relais où une personne
  lit ses messages voient aussi les réponses du lapin aux autres personnes (chiffrées, adressées à
  une clé) : le lapin envoie chaque réponse à tous les relais qu'il connaît.
- **Ce que voit la famille** : le nom et les oreilles de chaque lapin, les rôles, le nom de
  famille et l'arbre. L'interface et les messages de la famille ne montrent jamais les béguins.
- **Les béguins vus des relais** : comme pour la famille, un relais voit qu'une clé écrit à une
  autre, un message éphémère par soir ; jamais un nom ni un contenu. Un curieux qui lit les relais,
  un membre de la famille qui connaît les clés par exemple, peut pourtant voir qu'un lapin écrit
  chaque soir à une clé hors de la famille. L'heure de ce message est décalée au hasard (jusqu'à
  une demi-heure après le coucher du soleil) : elle ne dit pas la ville du lapin. Le lapin ne
  cache pas l'auteur de ces messages (pas d'enveloppe jetable) : c'est un jouet, pas un secret.
- **Donner le lapin** (« Oublier le Wi-Fi et éteindre », page Système) : la famille de la Garenne
  suit le lapin, avec ses béguins et son arbre. Pour la laisser derrière lui, quittez la famille
  avant de le donner.
- **L'arbre de la famille** : les parents d'un lapereau parti ne reçoivent de lui que des noms
  (pas les clés de son conjoint ni de ses lapereaux) ; les parents du conjoint ne sont ni montrés
  ni suivis.
- **La clé du lapin** est dans `/opt/nabz/donnees/nabwarrend/etat/nostr.key`, lisible par nabz
  seul. Elle est dans les [sauvegardes](nabzctl.md) (à garder privées), jamais en base ni dans
  les journaux. Si elle est perdue, le lapin s'en crée une nouvelle : il faut se remarier, et
  donner la nouvelle clé aux personnes qui lui écrivent.
- **Le code** de quatre mots ne quitte pas le lapin : il sert à fabriquer, lentement (Argon2id),
  une clé de rendez-vous valable le temps du mariage. Le retrouver depuis ce que voient les
  relais demanderait bien plus que ses dix minutes.
- Tout message reçu est vérifié (auteur membre de la famille, doublons, âge, débit, signature) ;
  un relais peut retenir ou rejouer un message, pas en fabriquer. Un inconnu ne coûte presque
  rien au lapin : son message est jeté avant la vérification de sa signature.
- **Le mariage** n'a pas d'autre confirmation que le code : comparez les empreintes.

Le détail des échanges est dans [Le protocole de la Garenne](protocole-garenne.md).

## Crédits

- Le protocole [Nostr](https://github.com/nostr-protocol/nips) et ses NIP 01, 17, 19, 44 et 59.
- La crate [nostr](https://github.com/rust-nostr/nostr) (licence MIT).
- La liste française de 2048 mots de
  [BIP-39](https://github.com/bitcoin/bips/blob/master/bip-0039/french.txt) (licence MIT), sans
  ses accents et avec un mot remplacé (`clapier`), pour les codes.
