[English](en/telegram.md) · **Français**

# Telegram

Le service Telegram de nabz permet de piloter le lapin depuis l'application Telegram, sur un
téléphone ou un ordinateur, de chez soi ou d'ailleurs : connaître son état de santé, lui faire
dire un message, lui faire dire la météo, l'endormir, le réveiller, lancer le tai chi ou une
humeur, jouer une chorégraphie ou le dernier épisode d'un podcast, le redémarrer ou l'éteindre.

Le lapin a son propre bot Telegram, que vous créez en quelques minutes. Il n'obéit qu'aux
comptes Telegram que vous avez associés, un par un, depuis l'interface web.

[Retour au sommaire](README.md)

## Ce qu'il faut

- Un compte Telegram, sur le téléphone de chaque personne qui pilotera le lapin.
- Le lapin connecté à Internet. Rien à ouvrir sur la box : c'est le lapin qui va chercher les
  messages chez Telegram, régulièrement.
- Pour faire dire des messages : le lapin enrôlé sur un serveur de messages (voir
  [Messages](messages.md)). Les autres commandes marchent sans.

## Mise en place

### 1. Créer le bot

Dans Telegram, ouvrez une conversation avec **@BotFather**, le bot officiel de Telegram qui crée
les bots :

1. envoyez `/newbot` ;
2. choisissez un nom affiché, par exemple « Lapin du salon » ;
3. choisissez un identifiant, qui doit finir par « bot », par exemple `LapinDuSalonBot` ;
4. BotFather répond avec un **jeton** (token), de la forme `123456789:AA…`. Gardez-le pour
   vous : quiconque le connaît peut se faire passer pour votre bot.

### 2. Donner le jeton au lapin

Dans l'interface web, page **Services**, rubrique **Messages**, ligne **Telegram** :

1. collez le jeton dans le champ « Jeton » ;
2. cliquez sur **Enregistrer**.

Le lapin vérifie le jeton auprès de Telegram avant de l'enregistrer. S'il est refusé, la ligne
le dit : « Ceci ne ressemble pas à un jeton donné par @BotFather. », ou « Telegram refuse ce
jeton : … » avec la raison donnée par Telegram.

Une fois le jeton accepté, la ligne affiche « Bot : @LapinDuSalonBot » et la liste des
« Comptes associés », vide au départ : tant qu'aucun compte n'est associé, le résumé de la ligne
dit « Aucun compte associé », et le haut de la ligne « Dernière étape : associez votre compte
Telegram », avec le bouton **Associer un compte**. Le menu des commandes du bot est installé tout seul dans
Telegram.

### 3. Associer un compte

Pour chaque personne qui pilotera le lapin :

1. cliquez sur **Associer un compte**. La ligne affiche un code à usage unique, par exemple
   `/start K7PM-Q3XD`, « Valable 15 minutes, pour un seul compte. » ;
2. sur le téléphone de cette personne, touchez **Ouvrir le bot dans Telegram** et appuyez sur
   **Démarrer** ; ou envoyez au bot le texte `/start K7PM-Q3XD` ;
3. le bot répond « C'est noté, je t'obéis maintenant ! », suivi de l'aide et des boutons.

Le code accepte les minuscules, les espaces et l'absence de tiret. Il ne contient ni 0, ni O,
ni 1, ni I, ni L, pour éviter les confusions. Un nouveau code remplace le précédent.

### Retirer un compte, oublier le bot

- **Retirer**, à côté d'un compte : le lapin ne lui obéit plus. Le bouton demande « Confirmer ? »
  au premier clic ; un second clic retire le compte.
- **Oublier ce bot**, à côté du nom du bot : le jeton et tous les comptes associés sont effacés
  (même confirmation). Pour changer de bot, oubliez l'ancien puis donnez le jeton du nouveau.

## Les commandes

On peut taper une commande, la choisir dans le menu de Telegram (bouton à côté du champ de
saisie), ou appuyer sur les boutons que le bot affiche sous l'aide.

| Commande | Bouton | Ce que fait le lapin |
|---|---|---|
| `/etat` | État | Répond par son état de santé (voir plus bas). |
| `/message texte` | Message | Fait dire un message par un lapin (voir plus bas). |
| `/dormir` | Dormir | S'endort. |
| `/reveiller` | Réveiller | Se réveille. |
| `/taichi` | Tai chi | Fait son tai chi (ou la chorégraphie choisie pour le tai chi, voir [Chorégraphies](choregraphies.md)). |
| `/humeur` | Humeur | Joue une humeur au hasard (avec la chorégraphie choisie pour les humeurs, s'il y en a une). |
| `/meteo` | Météo | Dit la météo d'aujourd'hui, puis celle de demain. |
| `/danse` | Danse | Propose les chorégraphies enregistrées, une par bouton ; le lapin joue celle choisie. |
| `/podcast` | Podcast | Propose les podcasts qui ont un épisode, un par bouton ; le lapin joue le dernier épisode de celui choisi. |
| `/redemarrer` | Redémarrer | Redémarre, après confirmation ; il revient dans 2 à 3 minutes. |
| `/eteindre` | Éteindre | S'éteint, après confirmation. |
| `/aide` | | Affiche l'aide et les boutons. |

Un texte qui n'est pas une commande, envoyé hors de l'écriture d'un message, affiche l'aide.

### Dormir et réveiller

`/dormir` et `/reveiller` passent outre l'horaire de coucher et de réveil de l'Horloge (page Lapin),
comme le tag NFC « dodo » : le lapin reste endormi (ou éveillé) jusqu'à ce que l'horaire
rejoigne son état. Sans cela, l'horloge défairait aussitôt l'ordre donné hors de l'horaire.

### La danse

`/danse` (ou le bouton Danse) répond « Quelle chorégraphie ? » avec un bouton par chorégraphie
enregistrée dans la page Chorégraphies de l'interface, par titre (les 40 premiers caractères du
titre). Le lapin joue celle choisie, et
le bot répond « En piste ! ». Sans chorégraphie enregistrée, le bot dit où en composer une ; une
chorégraphie supprimée depuis l'affichage des boutons donne « Cette chorégraphie n'existe plus. »

### La météo

`/meteo` (ou le bouton Météo) fait dire au lapin la météo d'aujourd'hui, puis celle de demain,
exactement comme les commandes vocales « la météo » et « la météo de demain ». Le bot
répond « Le lapin dit la météo d'aujourd'hui, puis celle de demain. »

Il faut qu'une ville soit choisie dans la ligne Météo de la page Services ; sinon le bot répond
« La météo n'est pas réglée : choisis une ville dans la ligne Météo de la page Services du
lapin. »

### Les podcasts

`/podcast` (ou le bouton Podcast) répond « Quel podcast ? » avec un bouton par podcast qui a un
épisode téléchargé, par nom (les 40 premiers caractères). Le lapin joue le dernier épisode de
celui choisi, et le bot répond « C'est parti ! 🎧 ». Sans épisode, le bot dit de s'abonner à un
podcast dans la ligne Podcasts de la page Services (voir [Podcasts](podcasts.md)). Un podcast
retiré depuis l'affichage des boutons donne « Ce podcast n'est plus suivi par le lapin. », un
podcast sans épisode « Ce podcast n'a plus d'épisode. »

### Redémarrer et éteindre

Ces deux commandes demandent confirmation : « Vraiment redémarrer le lapin ? », avec les boutons
**Oui, redémarrer** et **Non** (pour l'arrêt : « Vraiment éteindre le lapin ? » et
**Oui, éteindre**). La question vaut 2 minutes : passé ce délai, ou pour une
ancienne question, le bot répond « Demande expirée, recommence la commande. »

Attention : une fois éteint, le lapin ne se rallume qu'en le débranchant puis en le
rebranchant. Le bot le rappelle avant de demander confirmation.

### Faire dire un message

1. Envoyez `/message` suivi du texte, par exemple `/message À table !`. Ou envoyez `/message`
   seul (ou le bouton Message) : le bot répond « Écris ton message : », et le texte suivant est
   le message.
2. Le bot demande « Qui doit dire « À table ! » ? », avec un bouton par lapin enrôlé sur le
   serveur de messages, plus **Tous les lapins** et **Annuler**.
3. Puis il demande le ton : « Sur quel ton ? », avec les boutons **Normal**, **Enjoué**,
   **Calme** et **Annuler**. Le message est dit sur un ton plus enjoué ou plus calme si le
   serveur de messages le permet ; sinon il est dit normalement (voir
   [Messages](messages.md#le-ton-du-message)).
4. Le choix du ton envoie le message : « C'est envoyé ! Le serveur prépare la voix ; le lapin le
   dira à sa prochaine relève des messages. » Pour un ton enjoué ou calme, la réponse le
   rappelle : « C'est envoyé (ton enjoué) ! … ».

Le message fait 300 caractères au plus. Le choix du destinataire vaut 10 minutes, puis celui du
ton encore 10 minutes ; au-delà, ou pour un ancien bouton, le bot répond « Message expiré,
renvoie-le avec /message. » Rien n'est envoyé avant le choix du ton.

Le message passe par le serveur de messages, qui le transforme en parole avec une voix de
synthèse neutre ; le lapin destinataire le dit à sa prochaine relève (toutes les 5 minutes par
défaut). Si le lapin n'est pas enrôlé sur un serveur, le bot répond : « Ce lapin n'est pas
enrôlé sur un serveur de messages (ligne Messages de la page Services du lapin). » Voir
[Messages](messages.md).

### L'état de santé : /etat

Le bot répond par un résumé, par exemple :

```text
Lapin du salon
État : réveillé
Allumé depuis : 3 j 4 h
Charge : 0.41 / 0.52 / 0.60
Mémoire : 70 / 477 Mo utilisés
Carte SD : 9.8 Go libres sur 14.6
Température : 48 °C
Wi-Fi : 90 %
DietPi 8.25.1
nabz : 0.2.0
```

| Ligne | Signification |
|---|---|
| Nom | Le nom du lapin sur le serveur de messages, sinon son nom d'hôte. |
| État | réveillé, endormi, en train de jouer, à l'écoute (commande vocale) ou occupé. |
| Allumé depuis | Le temps depuis le dernier démarrage. |
| Charge | La charge moyenne du processeur sur 1, 5 et 15 minutes. |
| Mémoire | La mémoire utilisée (mémoire totale moins mémoire disponible) sur la mémoire totale. |
| Carte SD | L'espace libre sur la carte SD. |
| Température | La température du processeur. |
| Wi-Fi | La qualité de la liaison Wi-Fi. |
| DietPi | La version du système, et « mise à jour disponible » quand DietPi en signale une. |
| Paquets à mettre à jour | Le nombre de paquets du système en attente, s'il y en a. |
| nabz | La version de nabz installée. |

Une ligne dont la valeur ne peut pas être lue est omise (par exemple DietPi sur un autre
système).

## Sécurité et autorisations

- **Seuls les comptes associés sont obéis.** Un compte inconnu ne reçoit aucune réponse, sauf
  à un `/start` suivi d'un code pendant qu'un code est en attente ; un code faux répond « Code
  inconnu ou expiré. ».
- **Un code, un compte, 15 minutes.** Le code est consommé par le premier compte qui l'utilise.
  Après cinq codes faux, une conversation n'a plus de réponse pour ce code.
- **Conversations privées seulement.** Le bot ignore tout ce qui vient d'un groupe ou d'un
  canal : dans un groupe, n'importe quel membre pourrait piloter le lapin.
- **Tous les comptes associés ont les mêmes droits**, redémarrage et extinction compris.
  N'associez que des personnes de confiance, et retirez un compte dès qu'il n'en a plus
  besoin (téléphone perdu, départ).
- **Les actions lourdes sont confirmées** : redémarrer et éteindre demandent un « oui » dans les
  2 minutes. Une commande n'est jamais exécutée deux fois, même après une coupure.
- **Le jeton est un secret.** La ligne ne le réaffiche pas une fois enregistré. S'il a fuité,
  révoquez-le chez @BotFather, cliquez sur **Oublier ce bot**, puis donnez le nouveau jeton et
  réassociez les comptes.
- **Rien à ouvrir sur la box.** Le lapin interroge Telegram de lui-même ; aucun port n'est
  ouvert vers le lapin.

## Dépannage

| Symptôme | Piste |
|---|---|
| Le bot ne répond pas du tout. | Le compte est-il dans « Comptes associés » ? Le lapin est-il allumé et connecté à Internet ? Le service tourne-t-il : `systemctl status nabz`, `journalctl -u nabz` ? |
| « Code inconnu ou expiré. » | Le code a plus de 15 minutes, ou a déjà servi : cliquez de nouveau sur **Associer un compte**. |
| Le bot ne répond plus aux codes. | Cinq codes faux dans cette conversation : créez un nouveau code. |
| « Serveur de messages indisponible : … » | Le serveur de messages ne répond pas ; les autres commandes marchent. |

Le code du service est dans `nabz-rs/src/telegram/`, celui de la ligne dans
`nabz-rs/nabweb-rs/src/pages/telegram.rs`.
