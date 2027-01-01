[English](en/messages.md) · **Français**

# Les messages

Le service Messages fait lire au lapin, à voix haute, les messages écrits pour lui : par vous
depuis l'interface web ou Telegram, par d'autres lapins, ou par l'administrateur du serveur. Les
messages passent par un **serveur de messages**, qui les transforme en parole avec une voix de
synthèse neutre ; le lapin va les y chercher régulièrement.

[Retour au sommaire](README.md)

## Le serveur de messages

Le serveur de messages est un service à part, tenu par un administrateur ; son code est dans le
dossier [nabz-voix](../nabz-voix/README.md) de ce dépôt (Docker, synthèse vocale Piper). Il
connaît les lapins inscrits, reçoit les textes, prépare la parole, et la garde jusqu'à ce que le
lapin destinataire vienne la chercher. Plusieurs lapins inscrits sur le même serveur peuvent
s'écrire.

Le serveur sert aussi aux [Anniversaires](anniversaires.md) : il prépare le vœu que le lapin dit
avant de chanter.

**Sans serveur** (depuis la 1.23), le lapin parle quand même : il prépare lui-même ses voix,
avec sa propre voix, la même que celle du serveur, téléchargée une fois. Il fait de même quand
son serveur ne répond plus depuis 6 heures. C'est lent, quelques minutes par phrase : il prépare
donc ses voix à l'avance, la plupart la nuit, et tout de suite les voix urgentes (un message
écrit à ce lapin, une voix due dans les 48 heures). Ce sont les mêmes voix qu'avec un serveur :
vœux d'anniversaire, messages programmés, reprises des livres audio, phrases de l'accueil et de
la pièce (voir [La voix du lapin, sans serveur](sons.md#la-voix-du-lapin-sans-serveur)). Ce qui
doit être dit aussitôt reste au serveur seul : les messages vers d'autres lapins, ceux envoyés
par Telegram, Nostr ou MQTT, la réponse de la reconnaissance de morceaux. La page Système dit qui
prépare les voix, ligne « Voix du lapin » : « préparée par le serveur de messages », « préparée
par le lapin », « en téléchargement (40 %) », « pas encore téléchargée : le lapin la téléchargera
dès qu'il aura Internet » ou « un élément manque encore : le lapin l'installera tout seul dès
qu'il aura Internet ». Avec un serveur inscrit qui répond, rien ne change : c'est lui qui prépare
les voix.

## Inscrire le lapin

L'inscription se fait une fois, avec un code à usage unique donné par l'administrateur du
serveur.

1. Demandez à l'administrateur l'adresse du serveur et un code. Le code ressemble à
   `NABZ-XXXX-XXXX-XXXX`.
2. Dans l'interface web, page **Services**, rubrique **Messages**, ligne **Messages**, remplissez :
   - « Serveur » : l'adresse du serveur, par exemple `https://messages.monlapin.example` ;
   - « Code » : le code reçu ;
   - « Nom du lapin » : le nom sous lequel les autres le verront (60 caractères au plus).
3. Cliquez sur **Inscrire**.

La ligne affiche alors « Inscrit sous le nom … sur … » (son résumé, ligne fermée, devient
« Écrire, programmer, messages reçus »). Le code ne sert qu'une fois : le lapin reçoit en échange
une clé à lui, gardée dans sa base.

L'adresse doit commencer par `https://` : la clé du lapin y passe à chaque relève. Le `http://`
simple n'est accepté que pour un serveur sur le réseau local. Si le serveur refuse, la ligne le
dit juste au-dessus du bouton **Inscrire** : « Inscription refusée par le serveur de messages.
Vérifiez le code (il ne sert qu'une fois), ou demandez-en un nouveau à l'administrateur. » ; s'il
ne répond pas : « Inscription impossible : le serveur de messages ne répond pas. … ». Le détail
technique (code HTTP, message du serveur) va dans le journal de nabweb-rs, pas dans la page.

## Recevoir des messages

Une fois inscrit, le lapin relève ses messages à intervalle régulier : chaque minute par défaut,
réglable dans la ligne (« Relever toutes les (minutes) », de 1 à 1440), puis **Enregistrer** ;
moins souvent quand le serveur a une [sonnette](#la-sonnette).
**Relever maintenant** relève tout de suite. La ligne indique la dernière relève (« Dernière
relève : … ») et, s'il y en a eu une, l'erreur rencontrée.

À chaque relève, le lapin télécharge les messages prêts et les dit, chacun encadré par une
« respiration » tirée au hasard parmi douze, la même avant et après le message. Puis il confirme
au serveur que le message est remis.

- **Le lapin dort ?** Le message attend son réveil, un jour au plus.
- **Un message n'est jamais dit deux fois**, même si le serveur était injoignable au moment de
  confirmer la remise.
- **Vingt messages au plus par relève** ; les suivants viennent à la relève d'après.
- **Les fichiers son sont effacés** du lapin au bout de deux jours.

### Les textes dits sur demande

Le lapin fait aussi dire par le serveur des textes qui ne sont pas des messages : ceux reçus
par [MQTT](mqtt.md), ceux qu'une
[personne de la Garenne](garenne.md#les-personnes-autorisées-à-écrire-au-lapin) écrit au lapin,
et la météo d'ailleurs (sur [Telegram](telegram.md) ou par Nostr). Ils passent
tous par la même file et sont dits l'un après l'autre :

- **quatre textes au plus attendent leur tour** ; au-delà, le texte n'est pas dit, et la réponse
  le dit : « Le lapin en dit déjà d'autres : réessaie dans un moment. » (MQTT n'a pas de réponse) ;
- **un texte qui attend depuis plus de dix minutes n'est plus dit** : si tard, il arriverait
  sans raison ;
- **la voix d'un texte est attendue cinq minutes au plus** (un texte long sur un serveur lent
  en demande deux) ;
- une personne de la Garenne fait dire **cinq textes par heure** au plus (textes, météo dite et
  messages vocaux ensemble) ; au-delà, la réponse est « Trop de messages vocaux pour l'instant,
  réessaie plus tard. »

### La sonnette

Si le serveur de messages a une **sonnette**, il prévient le lapin dès qu'un message pour lui
est prêt, et le lapin le relève aussitôt, sans attendre la relève suivante : le message est dit
quelques secondes après la préparation de sa voix. Rien à régler : le lapin s'en sert tout seul
quand son serveur la propose. La relève régulière continue, en secours (une sonnette perdue ne
coûte que l'attente de la relève suivante).

- Le lapin se renseigne au démarrage, puis une fois par jour ; il donne alors au serveur sa clé
  publique Nostr (celle de la [Garenne](garenne.md)) et reçoit la clé du serveur et un ou deux
  relais [Nostr](nostr.md), sur lesquels il écoute.
- Un coup de sonnette ne dit rien d'autre que « va voir » : il est vide, et le lapin vérifie
  qu'il vient bien de la clé du serveur et qu'il est pour lui. Le lapin relève alors ses
  messages comme d'habitude, avec le jeton reçu à l'inscription : un faux coup de sonnette ne
  ferait qu'une relève de plus. Le lapin relève au plus une fois toutes les 5 secondes.
- La sonnette sert aussi aux textes que le lapin fait dire par le serveur (MQTT, texte écrit au
  lapin par une personne sur Nostr, météo d'ailleurs) : le lapin regarde toutes les 5 secondes
  si la voix d'un texte est prête, et tout de suite au coup de sonnette.
- **Tant que la sonnette marche, la relève régulière n'est qu'un secours** : au plus une fois
  toutes les 15 minutes (ou à l'intervalle de la ligne, s'il est plus long), ce que rappelle la
  ligne sous « Relever toutes les (minutes) ». Le lapin revient à l'intervalle de la ligne quand
  aucun relais de la sonnette n'est joint, après une relève en erreur (la voix d'un message pas encore là, le
  serveur injoignable), ou quand une relève régulière trouve un message que la sonnette n'a pas
  annoncé (un relais que le serveur ne joint plus) ; il espace de nouveau au coup de sonnette
  suivant.
- À chaque connexion à un relais de la sonnette (au démarrage, ou quand le relais revient), le
  lapin relève une fois, au plus une fois par minute : les coups de sonnette perdus pendant
  l'absence sont rattrapés.
- Un coup de sonnette ancien, rejoué (le même par deux relais), mal signé, d'un autre auteur,
  pour un autre lapin, ou qui n'est pas vide, est écarté sans relève. Deux coups de sonnette pour
  le même message ne le font pas dire deux fois. Le journal ne donne jamais une clé ni un texte.
- Un serveur sans sonnette (plus ancien, ou qui ne l'a pas activée) : le lapin relève seulement,
  sans erreur affichée.

**Ce que voit le serveur** : la clé publique Nostr du lapin, la même que celle de sa Garenne ;
le serveur peut donc reconnaître le lapin sur les relais de la Garenne. **Ce que voient les
relais de la sonnette** : la clé du serveur, celle du lapin, et l'heure de chaque coup de
sonnette (donc l'heure où un message lui est préparé), jamais le texte ni l'expéditeur.

### Les derniers messages

La ligne garde la trace des dix derniers messages reçus : le texte, l'expéditeur (« de … ») et la
date. Les trois plus récents sont affichés ; les autres sont repliés sous « Messages plus
anciens », qui s'ouvre d'un clic.

Chaque message a son bouton **Retirer**, et **Tout retirer**, sous la liste, retire tous ceux
qui étaient affichés (les plus anciens, au-delà des dix, compris) ; un message arrivé entre-temps
reste. Une question demande de confirmer avant. Le message disparaît de la liste pour de bon,
mais le lapin garde la trace de son numéro, pour ne jamais le redire si le serveur le lui
présente de nouveau. Son son reste dans le lapin jusqu'à deux jours après sa réception, puis nabz
le supprime de lui-même, comme avant.

## Écrire à un lapin

Depuis la ligne Messages, rubrique « Écrire à un lapin » :

1. « Message » : écrivez le message, 300 caractères au plus (le compteur dit « 0 / 300
   caractères » ; un retour à la ligne compte pour un caractère) ;
2. « À » : choisissez un lapin de la liste (le vôtre est marqué « ce lapin »), ou **Tous les
   lapins**, en dernier. Aucun lapin n'est choisi d'avance : la liste dit « Choisissez un lapin »
   tant qu'on n'a pas choisi ;
3. « Ton » : **Normal** (coché par défaut), **Enjoué** ou **Calme** (voir plus bas) ;
4. cliquez sur **Envoyer maintenant**.

La réponse s'affiche juste au-dessus du bouton, et la page y défile : « Message envoyé à Pom. Il
sera dit dans quelques minutes. » Le délai dépend du temps de préparation de la parole sur le
serveur, puis de l'intervalle de relève du lapin destinataire.

- **Tous les lapins** : un message à tous ne se rattrape pas. La ligne demande d'abord
  « Envoyer ce message à tous les lapins du serveur ? », puis rappelle « Pour un seul lapin,
  choisissez-le dans la liste « À ». ». Le message ne part qu'avec le bouton **Envoyer à tous les
  lapins** ; **Ne pas envoyer** renonce (la ligne est rechargée, le texte n'est pas gardé). Pour
  un seul lapin, choisissez-le dans la liste et cliquez à nouveau sur **Envoyer maintenant**.
- **Un refus garde ce qui est écrit** : le texte, le destinataire et le ton restent dans le
  formulaire. Les refus : « Écrivez le message que le lapin doit dire. », « Le message est trop
  long : 300 caractères au plus. », « Choisissez un lapin
  dans la liste « À ». » (aucun lapin choisi, ou un lapin qui n'est plus sur le serveur), « Le
  serveur de messages ne répond pas. Vérifiez la connexion Internet du lapin, puis réessayez dans
  quelques minutes. », « Le serveur de messages a refusé le message. Réessayez plus tard. ».
- **La liste des lapins ne vient pas** (serveur injoignable) : à la place du formulaire, la ligne
  dit « Liste des lapins indisponible : le serveur de messages ne répond pas. Réessayez plus
  tard. », avec un bouton **Réessayer**. Si c'est arrivé pendant un envoi, la réponse de l'envoi
  reste au-dessus, et le texte qui n'est pas parti s'affiche après « Pas envoyé : », pour le
  recopier.

On peut aussi écrire depuis Telegram, avec la commande `/message` : voir [Telegram](telegram.md).

### Sans serveur : écrire à mon lapin

Sans serveur de messages, la ligne (résumé « Écrire, programmer, avec la voix du lapin ») propose
« Écrire à mon lapin », en premier : le même formulaire, sans la liste « À », car le message est
pour ce lapin seulement. De même quand le serveur ne répond plus depuis 6 heures : le lapin
prépare alors les voix lui-même. Écrivez le message, choisissez le ton, puis **Envoyer au
lapin**. La réponse dit quand il parlera : « Le lapin a reçu le message. Il le dira dans
10 minutes environ. » Le délai compte le temps de préparer la voix du message (environ six
minutes pour 100 caractères, plus sur le ton calme : la réponse annonce alors 10 minutes) et
celui des voix urgentes qui attendent encore (les messages écrits avant, ceux programmés dans
les 48 heures), chaque texte une fois, arrondi aux 5 minutes supérieures. C'est une estimation :
une voix déjà en train d'être préparée n'est pas comptée. Si la voix de ce texte est déjà prête
(le même texte, sur le même ton, déjà dit), la réponse dit « Il le dira dans un instant. ». Si le
lapin dort à ce moment-là, la réponse ajoute l'heure de son réveil, où il le dira. Un texte sans
lettre ni chiffre (« ... », un émoji seul) est refusé : « Écrivez des mots ou des chiffres : le
lapin ne sait pas dire des signes seuls. »

Le message apparaît dans la liste des messages programmés, avec « Dès que sa voix sera prête » à
la place de l'heure, et « Le lapin prépare la voix lui-même… » tant qu'elle n'est pas prête. On
le supprime comme les autres. Si l'attente dépasse deux fois le temps prévu, la ligne dit « Plus
long que prévu : le lapin n'a pas encore fini de préparer sa voix. ». Une voix qui n'est pas
prête au bout de 24 heures (pas d'Internet pour télécharger la voix du lapin, par exemple) : le
message n'est pas dit, et la ligne le dit, « Pas dit : le lapin n'a pas pu préparer sa voix. »,
pendant encore un jour, puis elle disparaît. Regardez alors la ligne « Voix du lapin » de la page
Système, ou écrivez un texte plus court.

Tant que la voix du lapin n'est pas là, le formulaire est remplacé par la raison, par exemple
« Voix du lapin : en téléchargement (40 %). Dès qu'elle sera prête, vous pourrez écrire à votre
lapin ici. » Le serveur reste possible, plus bas dans la ligne (« Serveur de messages ») : avec
lui, le lapin parle tout de suite, et l'on peut écrire à d'autres lapins.

### Le ton du message

Chaque message est écrit sur l'un de ces trois tons :

| Ton | Comment le message est dit |
|---|---|
| Normal | Comme d'habitude. C'est le ton par défaut. |
| Enjoué | Sur un ton plus enjoué, si le serveur de messages le permet. |
| Calme | Sur un ton plus calme, si le serveur de messages le permet. |

Un serveur de messages qui ne sait pas varier le ton dit le message normalement. Le lapin
n'indique le ton au serveur que s'il n'est pas normal : un message normal passe donc aussi par
un serveur plus ancien, qui ne connaît pas les tons. Un ton inconnu (formulaire modifié à la
main) est refusé par la ligne : « Ton inconnu. », et rien n'est envoyé. Le ton se choisit aussi
depuis Telegram.

## Faire dire un message plus tard

Le lapin peut dire un message à une date et une heure choisies à l'avance : un rappel, un « bonne
nuit », un « joyeux Noël » à minuit. Dans la ligne Messages, rubrique « Faire dire par ce lapin,
plus tard » :

1. « Message » : écrivez le message, 300 caractères au plus ;
2. « Date et heure » : le jour et l'heure, à l'heure du lapin (celle de la ligne Horloge) ;
3. « Ton » : **Normal**, **Enjoué** ou **Calme**, comme pour un message écrit à un lapin ;
4. cliquez sur **Programmer**.

La réponse s'affiche juste au-dessus du bouton : « C'est noté : le lapin le dira samedi
19 décembre, 09:00. » Le message s'ajoute à la liste au-dessus du formulaire, avec son origine
(« Depuis cette page »), son ton et l'état de sa voix. Un refus garde le texte, la date, l'heure
et le ton saisis. Un message ne se modifie pas : supprimez-le (**Supprimer** ; une fenêtre
demande « Supprimer ce message programmé ? » et précise « Le lapin ne le dira pas. ») et
programmez-en un autre.

La voix du message est **préparée à l'avance** par le serveur de messages (ou par le lapin
lui-même, voir plus bas), dans les minutes qui suivent (plus longtemps si le lapin en prépare beaucoup d'autres : vœux d'anniversaire, phrases
de l'accueil). À l'heure dite, le lapin n'a plus besoin du serveur : il dit le message même sans
réseau, pourvu qu'il connaisse l'heure (voir plus bas le lapin redémarré sans Internet). La liste
indique « Voix prête », « Voix en préparation… », « Le lapin prépare la voix lui-même… » (quand
le lapin prépare les voix) ou « Voix pas encore prête » (la voix du lapin n'est pas encore là).

- **Le lapin dort ?** Il dit le message à son réveil, s'il se réveille le même jour. La réponse
  le signale, d'après les heures de la ligne Horloge : « Attention : à cette heure le lapin dort ;
  il le dira à son réveil, à 07:00. ». S'il ne se réveille que le lendemain, le message ne serait
  jamais dit : il est refusé, la saisie reste dans le formulaire, et la réponse donne les heures
  de veille de ce jour-là : « À cette heure le lapin dort jusqu'au lendemain : il ne pourrait pas
  dire ce message. Choisissez une heure entre 07:00 et 22:00. ». Un sommeil ou un réveil forcés
  (tag NFC, `/dormir`) ne comptent pas : ils ne durent que jusqu'à la prochaine heure de
  l'horloge. La nuit du passage à l'heure d'été, un réveil réglé à 02:30 (une heure qui n'existe
  pas) a lieu à 03:00.
- **La voix n'est pas prête à l'heure dite** (serveur injoignable depuis la programmation) : le
  lapin sonne un carillon et bouge les oreilles et les lumières, pour montrer qu'il avait quelque
  chose à dire. La veille (et au plus tôt une heure après la programmation), la liste prévient :
  « Pas encore prête : si elle manque encore à l'heure dite, le lapin fera seulement sonner un
  carillon. Vérifiez que le lapin est bien relié à Internet. »
- **Un message n'est jamais dit deux fois**, même si l'horloge du lapin recule ou s'il redémarre
  en le disant (il est marqué dit juste avant).
- **Le lapin éteint à l'heure dite** : rallumé le même jour, il dit le message aussitôt ;
  rallumé un autre jour, il l'oublie sans rien dire. Les messages dits disparaissent de la liste
  aussitôt, et de la base le lendemain.
- **Le lapin redémarré sans Internet** ne connaît pas l'heure (il n'a pas de pile) : il ne dit
  rien tant qu'il ne l'a pas retrouvée, puis dit ceux du jour qu'il a manqués.
- **Changement d'heure** : une heure qui n'existe pas (02:30 la nuit du passage à l'heure d'été)
  devient l'heure d'après (03:30) ; une heure qui revient deux fois (la nuit du passage à l'heure
  d'hiver) est la première.
- **Vingt messages au plus attendent** (« 20 messages attendent déjà : supprimez-en un pour en
  programmer un autre. »), d'où qu'ils viennent, dont dix au plus pour chaque compte Telegram
  ou personne de la Garenne ; pas plus d'un an à l'avance ; jamais dans le passé (« Cette heure
  est déjà passée : choisissez une heure plus tard, ou un autre jour. »).
- **Sans serveur de messages**, le lapin prépare la voix lui-même, une fois la sienne
  téléchargée : en quelques minutes pour un message des deux jours qui viennent, la nuit pour un
  message plus lointain. Tant que la voix du lapin n'est pas là, le formulaire est grisé et la
  ligne dit pourquoi, par exemple « Voix du lapin : en téléchargement (40 %). Le lapin parlera
  dès qu'elle sera prête. ». Les messages déjà programmés restent dans la liste. Depuis Telegram ou Nostr, il faut toujours un
  serveur.

On peut aussi en programmer depuis [Telegram](telegram.md#faire-dire-un-message-plus-tard-18)
ou par Nostr ([Garenne](garenne.md#les-personnes-autorisées-à-écrire-au-lapin)), avec
`/programmer demain 9h texte` ; la personne y est prévenue la veille si la voix n'est pas prête.

Ce message est pour **ce lapin seulement**, comme le rappelle la note sous le titre (avec un
serveur) : pour un
autre lapin, utilisez « Écrire à un lapin » au moment voulu ; en faire dire un par un autre lapin
de la Garenne viendra dans une version suivante. **Ce que voit le serveur** : le texte et le ton
du message, au moment de préparer sa voix (son administrateur peut les voir pendant sept jours),
jamais l'heure à laquelle le lapin le dira.

## Quitter le serveur

**Oublier ce serveur**, sur la ligne, efface l'inscription (une fenêtre demande confirmation). Le
lapin ne relève plus de messages. Pour revenir, il faut un nouveau code.

## Dépannage

| Symptôme | Piste |
|---|---|
| « Inscription refusée par le serveur de messages… » | Code déjà utilisé, mal recopié, ou périmé : demandez-en un autre. Le détail est dans le journal de nabweb-rs. |
| « Adresse de serveur invalide » | L'adresse doit être `https://nom-du-serveur`, sans chemin après. |
| « Liste des lapins indisponible : … » | Le serveur ne répond pas, ou refuse : réessayez plus tard (bouton **Réessayer**) ; si cela recommence, demandez à son administrateur. Le détail est dans le journal de nabweb-rs. |
| Un message envoyé n'est pas dit. | La parole est-elle prête sur le serveur ? Le lapin destinataire dort-il ? Regardez la dernière relève et son erreur sur sa ligne Messages. |
| Un message programmé n'est qu'un carillon. | Sa voix n'était pas prête : le serveur de messages répondait-il depuis la programmation ? Regardez la dernière relève et son erreur. |
| Sans serveur, le lapin met longtemps à parler. | C'est normal : il prépare sa voix lui-même, lentement (quelques minutes par phrase sur un Pi Zero W), un message après l'autre. La réponse de « Écrire à mon lapin » donne le délai. Avec un serveur de messages, il parle tout de suite. |
| « Voix du lapin : pas encore téléchargée… » ou « en téléchargement… » | Le lapin télécharge sa voix une fois, depuis Internet, et réessaie tout seul toutes les heures : attendez. Si rien ne bouge, vérifiez qu'il est bien relié à Internet. La page Système, ligne « Voix du lapin », suit le téléchargement (rechargez la page pour voir le pourcentage avancer). |
| « un élément manque encore : le lapin l'installera tout seul dès qu'il aura Internet » | Il manque le programme espeak-ng, qui donne au lapin la prononciation des mots. Le lapin l'installe et réessaie tout seul, avec Internet : rien à faire, sinon vérifier qu'il est bien relié à Internet. |
| « Pas dit : le lapin n'a pas pu préparer sa voix. » | La voix de ce message n'était pas prête au bout de 24 heures. Regardez la ligne « Voix du lapin » de la page Système ; réessayez avec un texte plus court. La ligne disparaît le lendemain (ou **Supprimer**). |
| Un message n'est dit qu'à la relève suivante. | Le serveur n'a pas de sonnette, ou ses relais sont injoignables : le journal de nabz dit « messages: doorbell on » quand le lapin l'écoute, et « messages: a message came without a ring » quand une relève a trouvé un message que la sonnette n'a pas annoncé. **Relever maintenant** le fait venir tout de suite. |

Le code du service est dans `nabz-rs/src/messages/` (la sonnette : `doorbell.rs`) et
`nabz-rs/src/voice.rs`, celui des messages programmés dans `nabz-rs/src/scheduled/`, celui de la
ligne dans `nabz-rs/nabweb-rs/src/pages/messages.rs` et `scheduled.rs`.
