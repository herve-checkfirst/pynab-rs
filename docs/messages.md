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
connaît les lapins enrôlés, reçoit les textes, prépare la parole, et la garde jusqu'à ce que le
lapin destinataire vienne la chercher. Plusieurs lapins enrôlés sur le même serveur peuvent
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
3. Cliquez sur **Enrôler**.

La ligne affiche alors « Enrôlé sous le nom … sur … ». Le code ne sert qu'une fois : le lapin
reçoit en échange une clé à lui, gardée dans sa base.

L'adresse doit commencer par `https://` : la clé du lapin y passe à chaque relève. Le `http://`
simple n'est accepté que pour un serveur sur le réseau local. Si le serveur refuse, la ligne le
dit : « Enrôlement refusé : … ».

## Recevoir des messages

Une fois enrôlé, le lapin relève ses messages à intervalle régulier : chaque minute par défaut,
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
| « Enrôlement refusé : … » | Code déjà utilisé, mal recopié, ou périmé : demandez-en un autre. |
| « Adresse de serveur invalide » | L'adresse doit être `https://nom-du-serveur`, sans chemin après. |
| « Liste des lapins indisponible : … » | Le serveur ne répond pas : réessayez plus tard. |
| Un message envoyé n'est pas dit. | La parole est-elle prête sur le serveur ? Le lapin destinataire dort-il ? Regardez la dernière relève et son erreur sur sa ligne Messages. |

Le code du service est dans `nabz-rs/src/messages/` et `nabz-rs/src/voice.rs`, celui de la ligne
dans `nabz-rs/nabweb-rs/src/pages/messages.rs`.
