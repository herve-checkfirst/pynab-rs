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

La ligne affiche alors « Inscrit sous le nom … sur … ». Le code ne sert qu'une fois : le lapin
reçoit en échange une clé à lui, gardée dans sa base.

L'adresse doit commencer par `https://` : la clé du lapin y passe à chaque relève. Le `http://`
simple n'est accepté que pour un serveur sur le réseau local. Si le serveur refuse, la ligne le
dit : « Inscription refusée : … ».

## Recevoir des messages

Une fois inscrit, le lapin relève ses messages à intervalle régulier : chaque minute par défaut,
réglable dans la ligne (« Relever toutes les (minutes) », de 1 à 1440), puis **Enregistrer**.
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

## Écrire à un lapin

Depuis la ligne Messages, rubrique « Écrire à un lapin » :

1. « À » : choisissez **Tous les lapins**, ou un lapin de la liste (le vôtre est marqué « ce
   lapin ») ;
2. « Ton » : **Normal** (coché par défaut), **Enjoué** ou **Calme** (voir plus bas) ;
3. écrivez le message, 300 caractères au plus ;
4. cliquez sur **Envoyer**.

La ligne répond : « Message envoyé. Il sera dit dans quelques minutes, une fois sa voix prête et
les messages relevés par le lapin. » Le délai dépend du temps de préparation de la parole sur le
serveur, puis de l'intervalle de relève du lapin destinataire.

On peut aussi écrire depuis Telegram, avec la commande `/message` : voir [Telegram](telegram.md).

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

## Quitter le serveur

**Oublier ce serveur**, sur la ligne, efface l'inscription (la ligne demande confirmation par un
second clic). Le lapin ne relève plus de messages. Pour revenir, il faut un nouveau code.

## Dépannage

| Symptôme | Piste |
|---|---|
| « Inscription refusée : … » | Code déjà utilisé, mal recopié, ou périmé : demandez-en un autre. |
| « Adresse de serveur invalide » | L'adresse doit être `https://nom-du-serveur`, sans chemin après. |
| « Liste des lapins indisponible : … » | Le serveur ne répond pas : réessayez plus tard. |
| Un message envoyé n'est pas dit. | La parole est-elle prête sur le serveur ? Le lapin destinataire dort-il ? Regardez la dernière relève et son erreur sur sa ligne Messages. |
| Un message n'est dit qu'à la relève suivante. | Le serveur n'a pas de sonnette, ou ses relais sont injoignables : le journal de nabz dit « messages: doorbell on » quand le lapin l'écoute. |

Le code du service est dans `nabz-rs/src/messages/` (la sonnette : `doorbell.rs`) et
`nabz-rs/src/voice.rs`, celui de la ligne
dans `nabz-rs/nabweb-rs/src/pages/messages.rs`.
