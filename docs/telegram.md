[English](en/telegram.md) · **Français**

# Telegram

Le service Telegram de nabz permet de piloter le lapin depuis l'application Telegram, sur un
téléphone ou un ordinateur, de chez soi ou d'ailleurs : connaître son état de santé, lui faire dire
un message, tout de suite ou à l'heure choisie, lui faire dire la météo, l'endormir, le réveiller,
lancer le tai chi ou une humeur, jouer une chorégraphie ou le dernier épisode d'un podcast, le
redémarrer ou l'éteindre, et, si on le permet, l'aider de loin (sa mise à jour, relancer un
service, ses dernières erreurs).

Le lapin a son propre bot Telegram, que vous créez en quelques minutes. Il n'obéit qu'aux
comptes Telegram que vous avez associés, un par un, depuis l'interface web.

[Retour au sommaire](README.md)

## Ce qu'il faut

- Un compte Telegram, sur le téléphone de chaque personne qui pilotera le lapin.
- Le lapin connecté à Internet. Rien à ouvrir sur la box : c'est le lapin qui va chercher les
  messages chez Telegram, régulièrement.
- Pour faire dire des messages : le lapin inscrit sur un serveur de messages (voir
  [Messages](messages.md)). Les autres commandes marchent sans.

## Mise en place

### 1. Créer le bot

Dans Telegram, ouvrez une conversation avec **@BotFather**, le bot officiel de Telegram qui crée
les bots :

![La conversation avec @BotFather après /start : la liste de ses commandes, dont /newbot pour créer un bot.](images/telegram-1-botfather.png)


1. envoyez `/newbot` ;
2. choisissez un nom affiché, par exemple « Lapin du salon » ;
3. choisissez un identifiant, qui doit finir par « bot », par exemple `LapinDuSalonBot` ;
4. BotFather répond avec un **jeton** (token), de la forme `123456789:AA…`. Gardez-le pour
   vous : quiconque le connaît peut se faire passer pour votre bot.

![La création du bot : /newbot, le nom « nabzleonie1 », l'identifiant « nabzleonie1_bot », puis la réponse de BotFather avec le lien du bot et le jeton (masqué ici).](images/telegram-2-newbot.png)

### 2. Donner le jeton au lapin

Dans l'interface web, page **Services**, rubrique **Messages**, ligne **Telegram** :

1. collez le jeton dans le champ « Jeton » ;
2. cliquez sur **Enregistrer**.

![La ligne Telegram de la page Services, « Pas encore de bot » : les deux étapes rappelées, et le champ Jeton, encadré, où le jeton est collé, au-dessus du bouton Enregistrer.](images/telegram-3-jeton.png)

Le lapin vérifie le jeton auprès de Telegram avant de l'enregistrer. S'il est refusé, la ligne
le dit : « Ceci ne ressemble pas à un jeton donné par @BotFather. », ou « Telegram refuse ce
jeton : … » avec la raison donnée par Telegram.

Une fois le jeton accepté, la ligne affiche « Bot : @LapinDuSalonBot » et la liste des
« Comptes associés », vide au départ : tant qu'aucun compte n'est associé, le résumé de la ligne
dit « Aucun compte associé », et le haut de la ligne « Dernière étape : associez votre compte
Telegram », avec le bouton **Associer un compte**. Le menu des commandes du bot est installé
tout seul dans Telegram.

![La ligne Telegram une fois le jeton accepté : « Aucun compte associé », la dernière étape avec le bouton Associer un compte, encadré, et « Bot : @nabzleonie1_bot », encadré.](images/telegram-4-associer.png)

### 3. Associer un compte

Pour chaque personne qui pilotera le lapin :

1. cliquez sur **Associer un compte**. La ligne affiche un code à usage unique, par exemple
   `/start K7PM-Q3XD`, « Valable 15 minutes, pour un seul compte. » ;
2. sur le téléphone de cette personne, touchez **Ouvrir le bot dans Telegram** et appuyez sur
   **Démarrer** ; ou envoyez au bot le texte `/start K7PM-Q3XD` ;
3. le bot répond « C'est noté, je t'obéis maintenant ! », suivi de l'aide et des boutons.

![Dans Telegram, la conversation avec le bot après /start : « C'est noté, je t'obéis maintenant ! », la liste des commandes, puis les boutons État, Message, Programmer, Dormir, Réveiller, Tai chi, Humeur, Danse, Météo, Podcast, Radio, Redémarrer et Éteindre.](images/telegram-5-bot.png)

Le code accepte les minuscules, les espaces et l'absence de tiret. Il ne contient ni 0, ni O,
ni 1, ni I, ni L, pour éviter les confusions. Un nouveau code remplace le précédent.

### Retirer un compte, oublier le bot

- **Retirer**, à côté d'un compte : le lapin ne lui obéit plus, et ses
  [messages programmés](#faire-dire-un-message-plus-tard-18) pas encore dits sont supprimés. La
  ligne demande confirmation : « Retirer ce compte ? Ses messages programmés pas encore dits sont
  supprimés avec lui. »
- **Oublier ce bot**, à côté du nom du bot : le jeton et tous les comptes associés sont effacés,
  avec leurs messages programmés pas encore dits (même confirmation). Pour changer de bot,
  oubliez l'ancien puis donnez le jeton du nouveau.

## Les commandes

On peut taper une commande, la choisir dans le menu de Telegram (bouton à côté du champ de
saisie), ou appuyer sur les boutons que le bot affiche sous l'aide.

| Commande | Bouton | Ce que fait le lapin |
|---|---|---|
| `/etat` | État | Répond par son état de santé (voir plus bas). |
| `/message texte` | Message | Fait dire un message par un lapin (voir plus bas). |
| `/programmer demain 9h texte` | Programmer | Fait dire un message par ce lapin, plus tard (1.8, voir plus bas). |
| `/programmes` | Programmés | Liste les messages programmés par ce compte, pour en annuler un (1.8). |
| `/dormir` | Dormir | S'endort. |
| `/reveiller` | Réveiller | Se réveille. |
| `/taichi` | Tai chi | Fait son tai chi (ou la chorégraphie choisie pour le tai chi, voir [Chorégraphies](choregraphies.md)). |
| `/humeur` | Humeur | Joue une humeur au hasard (avec la chorégraphie choisie pour les humeurs, s'il y en a une). |
| `/recaler` | | Remet les oreilles droites : chaque oreille fait un tour complet, puis revient à sa place de repos, comme le geste [Recaler les oreilles](interface-web.md#les-gestes) (1.20). |
| `/meteo` | Météo | Dit la météo d'aujourd'hui, puis celle de demain ; suivie d'une ville ou d'un jour, l'écrit pour ce jour (1.7). |
| `/pluie` | Pluie | Écrit la pluie dans l'heure qui vient, avec un bouton pour être prévenu quand il va pleuvoir (1.24, voir plus bas). |
| `/cadavre` | Cadavre exquis | Écrit une phrase drôle tirée au hasard, un [cadavre exquis](cadavres.md), dans la langue du lapin (1.25, voir plus bas). |
| `/danse` | Danse | Propose les chorégraphies enregistrées, une par bouton ; le lapin joue celle choisie. |
| `/podcast` | Podcast | Propose les podcasts qui ont un épisode, un par bouton ; le lapin joue le dernier épisode de celui choisi. |
| `/radio` | Radio | Propose les radios de la liste (ligne Radio), une par bouton ; le lapin joue celle choisie. |
| `/morceau` | Quel est ce morceau ? | Écoute 10 secondes, puis écrit le morceau qui passe (1.10.0, expérimental, voir plus bas). |
| `/redemarrer` | Redémarrer | Redémarre, après confirmation ; il revient dans 2 à 3 minutes. |
| `/eteindre` | Éteindre | S'éteint, après confirmation. |
| `/mettreajour` | | Se met à jour, après confirmation, si l'[aide à distance](#laide-à-distance-120) est permise (1.20). |
| `/relancer` | | Relance un de ses services, au choix, après confirmation, si l'aide à distance est permise (1.20). |
| `/journal` | | Envoie ses dernières erreurs, si l'aide à distance est permise (1.20). |
| `/aide` | | Affiche l'aide et les boutons. |

Un texte qui n'est pas une commande, envoyé hors de l'écriture d'un message, affiche l'aide.

### Dormir et réveiller

`/dormir` et `/reveiller` passent outre l'horaire de coucher et de réveil de l'Horloge (page Lapin),
comme le tag NFC « dodo » : le lapin reste endormi (ou éveillé) jusqu'à ce que l'horaire
rejoigne son état. Sans cela, l'horloge défairait aussitôt l'ordre donné hors de l'horaire.
`/dormir` arrête aussi la musique d'un téléphone ([enceinte Bluetooth](enceinte-bluetooth.md)).

Pendant le sommeil, ce qui joue (`/taichi`, `/humeur`, `/recaler`, `/meteo` seul, `/danse`,
`/podcast`, `/radio`, `/morceau`, et leurs boutons) répond « Le lapin dort : réveille-le d'abord
(/reveiller). » et ne lance rien (1.15) ; `/meteo` suivi d'une ville ou d'un jour répond toujours
par écrit.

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

#### La météo d'ailleurs, un jour donné (1.7)

`/meteo` suivi d'une ville, d'un jour, ou des deux, répond **par écrit, tout de suite**, avec la
prévision de Météo-France pour ce jour : `/meteo Moscou dimanche` répond « Moscou (Russie),
dimanche 13 décembre : neige faible, de −8 à −3 °C. » Si le lapin est inscrit sur un serveur de
messages, il dit aussi la prévision à voix haute, un peu plus tard, à son tour dans la file des
[textes dits sur demande](messages.md#les-textes-dits-sur-demande) (sans serveur, la réponse
écrite seulement). `/meteo` seul ne change pas. La même commande marche par Nostr, pour les
[personnes autorisées de la Garenne](garenne.md#les-personnes-autorisées-à-écrire-au-lapin).

La demande s'écrit comme on parle : « quelle est la météo à Moscou dimanche », « la rochelle
samedi », « New York le 14 ». Les mots qui ne sont ni une ville ni un jour (« quel temps
fera-t-il », « à », « météo »…) sont laissés de côté ; l'article d'un nom de ville reste quand
un mot de la ville le suit (« La Rochelle », « Le Mans »). Les questions simples en anglais
marchent aussi (« weather in New York tomorrow »).

| Écrit | Le jour |
|---|---|
| rien, « aujourd'hui », « today » | aujourd'hui |
| « demain », « après-demain », « tomorrow » | demain, après-demain |
| « lundi » … « dimanche », « monday » … « sunday » | le prochain, aujourd'hui compris (« samedi » écrit un samedi, c'est aujourd'hui) |
| « samedi prochain », « next saturday » | celui d'après aujourd'hui |
| « le 14 », « le 1er », « the 14th » | le prochain 14 du mois, aujourd'hui compris (le 14 du mois suivant une fois le 14 passé) |
| « 14/12 », « 14 décembre », « december 14 », « 14/12/2027 » | cette date ; sans année, la plus proche, passée ou à venir (« 2 janvier » écrit fin décembre est celui de l'an prochain, « 30 décembre » écrit le 2 janvier celui qui vient de passer) |

Un nombre seul n'est pas un jour : « Paris 14 » est l'arrondissement. Sans ville, c'est celle
de la ligne Météo de la page Services.

**Plusieurs lieux du même nom.** Météo-France donne souvent plusieurs lieux pour un nom, sans
dire lequel est le plus grand. Le lieu choisi est, dans l'ordre :

1. celui du pays écrit après la ville, s'il y en a un (voir plus bas) ;
2. pour une grande ville étrangère écrite en français (« Londres », « Pékin », « Moscou »,
   « Varsovie », « Le Cap »… une cinquantaine), la ville de Météo-France (London, Beijing…),
   et non la première trouvée (Météo-France met d'abord un Londres d'Argentine, et Pekin en
   Illinois) ;
3. parmi les lieux dont le nom est celui écrit (accents et majuscules mis à part), celui du pays
   du lapin (celui de la ville de la ligne Météo, la France sinon) : « Paris » est Paris, pas
   celui du Texas, même pour un lapin réglé en anglais ;
4. sinon le premier de Météo-France, et la réponse ajoute une ligne quand un lieu du même nom
   existe dans un autre pays, par exemple pour « Rome » :

```text
Rome (Italie), lundi 14 décembre : …
Ce n'est pas le bon ? /meteo Rome, États-Unis lundi
```

Les grandes villes dont le nom français est aussi celui d'un lieu de France (« Vienne »,
« Venise », « Le Caire », « Cologne », « La Haye », « Berne ») restent celles de France ; la
réponse propose l'autre (« Ce n'est pas le bon ? /meteo Vienne, Autriche »).

Le pays s'écrit après la ville, avec ou sans virgule (« Londres, Royaume-Uni », « Londres
Canada », « Londres au Royaume-Uni »), en français ou en anglais (« Angleterre », « UK », « USA »
marchent aussi) ; « Congo » vaut pour les deux Congo, « RDC » pour celui de Kinshasa. Un pays où
Météo-France ne trouve aucun lieu de ce nom est laissé de côté : « Atlanta Georgia » est la ville
des États-Unis, et le pays affiché dit où est le lieu choisi.

Hors de France, Météo-France nomme souvent les lieux en anglais ; la réponse garde le nom écrit,
suivi de celui de Météo-France quand il est autre (« Aix-la-Chapelle (Aachen, Allemagne) ») ; une
grande ville écrite en français garde son nom (« Londres (Royaume-Uni) »).

**La langue.** La météo d'ailleurs répond dans la langue du lapin (celle de la rubrique Voix de
la page Lapin : en anglais pour un lapin réglé en anglais, en français sinon) : les jours, les
mois, le pays, le ciel et les messages ci-dessous. Les autres commandes répondent en français.

Les réponses quand la prévision ne peut pas être donnée :

- **plus de 9 jours plus tard** (ou au-delà de ce que Météo-France prévoit) : « Trop loin : la
  météo n'est prévue que jusqu'au lundi 21 décembre. » ;
- **un jour passé** : « C'est passé : je ne connais que les prévisions. » ;
- **une date qui n'existe pas** (« 31/04 », « 29 février » d'une année qui n'en a pas) :
  « Cette date n'existe pas. » ;
- **pas de ville, et aucune choisie dans la ligne Météo** : « La météo n'est pas réglée :
  choisis une ville dans la ligne Météo de la page Services du lapin, ou écris la ville après
  /meteo. » ;
- **un nom de plus de 80 caractères** : « Ce nom de ville est trop long. » ;
- **une ville introuvable** : jusqu'à trois noms proches donnés par Météo-France, puis un
  exemple avec le premier : « Je ne trouve pas « Mosco ». Peut-être : Moscow (Russie), Moscow
  (États-Unis), Moscow Mills (États-Unis). Écris par exemple /meteo Moscow dimanche. » ; sans
  nom proche : « Je ne trouve pas « Xyzzy » chez Météo-France. » ;
- **Météo-France injoignable, ou occupée** : « Météo-France ne répond pas : réessaie dans un
  moment. » ;
- **une réponse de Météo-France inattendue** : « Météo-France a donné une réponse que je ne
  comprends pas : réessaie plus tard. » ;
- **plus de 10 demandes dans l'heure** : « Trop de demandes de météo : réessaie dans 12
  minutes. »

Les lieux trouvés (ou introuvables) sont gardés un jour ; au plus 10 demandes par heure partent
chez Météo-France, pour tout le lapin. Une demande sans ville quand aucune n'est choisie dans
la ligne Météo, ou pour un nom déjà connu introuvable, n'en compte aucune.

### La pluie dans l'heure (1.24)

`/pluie` (ou le bouton Pluie) écrit la pluie prévue par Météo-France dans l'heure qui vient, à la
ville de la ligne Météo : un titre, « Pluie dans l'heure à Brest », puis dessous « Sec jusqu'à
18:10, puis pluie faible jusqu'à 19:00. », ou « Pas de pluie prévue. » Dessous, un bouton : **Me
prévenir quand il va pleuvoir**. Une fois appuyé, le bot écrit à ce compte, et à lui seul, quand
la pluie approche (« 🌧️ Pluie faible dans 15 minutes à Brest, jusqu'à 19:00. », ou « 🌧️ Il
commence à pleuvoir à Brest (pluie forte), jusqu'à 19:00. »), avec l'avance choisie dans la ligne
Météo (15, 30 ou 45 minutes). Le bouton devient alors **Ne plus me prévenir**. Chaque compte
choisit pour lui ; le choix est gardé dans la base (donc dans la sauvegarde).

Une seule alerte par averse, à son début : une pluie commencée depuis plus de 5 minutes n'est pas
annoncée, et une nouvelle averse l'est après 30 minutes de prévision sèche de suite (ou de pluie
plus lointaine que l'avance choisie). Rien pendant le sommeil du lapin. L'alerte écrite part même
si le lapin ne l'annonce pas à voix haute (un réglage à part, dans la ligne Météo). La pluie lue
est gardée 10 minutes : plusieurs `/pluie` de suite ne redemandent pas Météo-France.

Quand il n'y a pas de pluie à donner, le bot répond sans bouton. Sans ville : « La météo n'est pas
réglée : choisis une ville dans la ligne Météo de la page Services du lapin. » Hors de France
métropolitaine, où Météo-France ne donne pas la pluie dans l'heure : « La pluie dans l'heure n'est
donnée qu'en France métropolitaine : pas pour la ville du lapin. » Quand Météo-France est en
panne : « Météo-France ne répond pas : réessaie dans un moment. » `/pluie` répond aussi pendant le
sommeil (c'est écrit). La commande n'existe que sur Telegram, pas par Nostr.

### Les cadavres exquis (1.25)

`/cadavre` (ou le bouton Cadavre exquis) écrit tout de suite une phrase nouvelle, tirée au
hasard comme celles que dit le lapin : « Le saviez-vous ? Les pingouins ronflent dans le frigo. »
Elle suit les réglages de la ligne [Cadavres exquis](cadavres.md) (les sortes de phrases cochées,
les prénoms et les animaux) et la langue du lapin, même quand la ligne est éteinte. Rien n'est
dit à voix haute, et la commande répond aussi pendant le sommeil du lapin. Elle marche aussi par
la Garenne.

### Les podcasts

`/podcast` (ou le bouton Podcast) répond « Quel podcast ? » avec un bouton par podcast qui a un
épisode téléchargé, par nom (les 40 premiers caractères). Le lapin joue le dernier épisode de
celui choisi, et le bot répond « C'est parti ! 🎧 ». Sans épisode, le bot dit de s'abonner à un
podcast dans la ligne Podcasts de la page Services (voir [Podcasts](podcasts.md)). Un podcast
retiré depuis l'affichage des boutons donne « Ce podcast n'est plus suivi par le lapin. », un
podcast sans épisode « Ce podcast n'a plus d'épisode. »

### La radio

`/radio` (ou le bouton Radio) répond « Quelle radio ? » avec un bouton par radio de la liste,
par son nom (voir [Radios](radios.md)). Le lapin la joue comme un tag, et le bot répond tout de
suite « Le lapin lance la radio… 📻 ». Quelques secondes plus tard, il écrit ce qu'il en est, comme
le bouton **Écouter** de la page Radios : dès le jingle, le lapin cherche le serveur de la radio
(sept secondes au plus), puis s'y connecte (trois secondes au plus). Le bot écrit alors « C'est
parti : la radio joue. 📻 Si le lapin reste muet, essaie-en une autre. », ou pourquoi elle ne joue
pas, par exemple « Le serveur de cette radio a coupé la connexion. Réessaie plus tard, ou demande à
qui règle le lapin de chercher cette radio avec Trouver une radio (ligne Radio de la page
Services). » Quand l'adresse de la radio semble fausse (serveur introuvable, radio plus diffusée à
cette adresse), il dit plutôt « Vérifie son adresse, ou demande à qui règle le lapin de chercher
cette radio avec Trouver une radio. » Si le lapin joue déjà quelque chose, la radio attend son
tour, et le bot le dit tout de suite : « Le lapin finit ce qu'il joue, puis lance la radio. 📻 Si
une radio joue déjà, appuie sur sa tête pour l'arrêter. » Une radio arrêtée pendant l'attente (une
autre radio, un appui sur la tête) n'est pas une erreur : le bot n'en dit rien de plus. Le bot
répond aux autres commandes pendant
l'attente. Sans radio, le bot dit d'en ajouter une dans la ligne Radio de la page Services ;
une radio retirée depuis l'affichage des boutons donne « Cette radio n'existe plus. » Si le lapin
dort, le bot répond « Le lapin dort : réveille-le d'abord (/reveiller). », comme pour `/morceau` et
le bouton Écouter de la page, et ne lance rien (avant la 1.15, il répondait « En direct ! » sans
que la radio joue).

### Quel est ce morceau ?

`/morceau` (ou le bouton « Quel est ce morceau ? ») fait écouter le lapin pendant 10 secondes ; le
bot répond « J'écoute pendant 10 secondes… 🎵 Je t'écris le morceau dans un moment. », puis écrit
« 🎵 C'est « titre », de artiste. » avec le lien vers sa page chez Shazam, ou pourquoi il n'a pas
trouvé. Le service doit être activé dans sa ligne de la page Services ; sinon, ou si le lapin
dort, le bot le dit. Voir [Quel est ce morceau ?](morceau.md).

### Choisir tout de suite

`/danse`, `/podcast` et `/radio` acceptent aussi un numéro ou un nom : `/danse 2` joue la
deuxième chorégraphie de la liste, `/radio fip` la radio nommée « fip » (majuscules ou non), ou, à
défaut, la seule dont le nom contient « fip » (« fip-midfi »). Un nom qu'il ne trouve pas donne
« Je ne trouve pas « … ». », suivi des boutons.

### Redémarrer et éteindre

Ces deux commandes demandent confirmation : « Vraiment redémarrer le lapin ? », avec les boutons
**Oui, redémarrer** et **Non** (pour l'arrêt : « Vraiment éteindre le lapin ? » et
**Oui, éteindre**). La question vaut 2 minutes : passé ce délai, ou pour une
ancienne question, le bot répond « Demande expirée, recommence la commande. »

Attention : une fois éteint, le lapin ne se rallume qu'en le débranchant puis en le
rebranchant. Le bot le rappelle avant de demander confirmation.

### L'aide à distance (1.20)

Pour un proche qui aide de loin, par exemple pour le lapin d'un parent, les trois mêmes commandes
que par message privé Nostr, avec les mêmes règles (voir
[L'aide à distance](garenne.md#laide-à-distance)) :

- `/mettreajour` : lance la mise à jour du lapin, la même que le bouton de la page Système,
  après confirmation : « Vraiment mettre à jour le lapin ? », boutons **Oui, mettre à jour** et
  **Non** ;
- `/relancer` : propose ses services, un par bouton (nabz, nabd-rs, nabweb, nabz-bt), puis
  demande confirmation (« Vraiment relancer nabd-rs (lumières, oreilles, sons) ? », bouton
  **Oui, relancer**) ; `/relancer 2` ou `/relancer nabd-rs` choisit tout de suite ;
- `/journal` : répond « Je lis le journal du lapin… », puis envoie ses dernières erreurs dans un
  second message, adresses, réseaux Wi-Fi et jetons masqués. Sans confirmation (il ne change rien) ;
  une demande à la fois, une par minute au plus, Telegram et Nostr ensemble.

**Désactivée par défaut.** Sur le lapin, quelqu'un sur place allume la ligne **Garenne** (page
Services), puis, dans ses réglages, **Permettre l'aide à distance**. C'est le même interrupteur que
pour Nostr : il vaut pour les deux. Allumer la ligne Garenne suffit, sans marier le lapin ni ajouter
de personne. Tant que l'interrupteur est éteint, ou la ligne Garenne éteinte, les trois commandes
répondent « L'aide à distance n'est pas activée sur ce lapin… », et disent quoi faire. Un « oui »
tapé au lieu du bouton répond « Appuie sur le bouton « Oui » sous ma question (ou « Non »). », et la
question attend toujours son bouton. Le menu des commandes du bot (le bouton **Menu** de Telegram)
ne montre ces trois commandes que si l'aide à distance est allumée : le lapin le met à jour dès que
l'interrupteur, ou la ligne Garenne, change.

Comme `/redemarrer`, elles sont permises à **tout compte associé**. La question vaut 2 minutes :
passé ce délai, le bot répond « Demande expirée, recommence la commande. ». Chaque action est notée
dans la ligne Garenne, avant d'être demandée, avec le nom du compte Telegram suivi de
« (Telegram) », pour qu'il ne passe pas pour une personne de la Garenne (« Mise à jour lancée, par
Léa (Telegram) ») ; un nom trop long y est coupé. Les dernières erreurs passent par les serveurs de
Telegram, comme tout message du bot (une conversation avec un bot n'est pas chiffrée de bout en
bout) : c'est pour cela que tout ce qui pourrait nommer la maison y est masqué.

### Faire dire un message

1. Envoyez `/message` suivi du texte, par exemple `/message À table !`. Ou envoyez `/message`
   seul (ou le bouton Message) : le bot répond « Écris ton message : », et le texte suivant est
   le message.
2. Le bot demande « Qui doit dire « À table ! » ? », avec un bouton par lapin inscrit sur le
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
synthèse neutre ; le lapin destinataire le dit à sa prochaine relève (chaque minute par défaut,
ou tout de suite si le serveur a une [sonnette](messages.md#la-sonnette)).
Si le lapin n'est pas inscrit sur un serveur, le bot répond : « Ce lapin n'est pas inscrit sur
un serveur de messages (ligne Messages de la page Services du lapin). » Voir
[Messages](messages.md).

### Faire dire un message plus tard (1.8)

`/programmer` suivi du jour, de l'heure et du texte fait dire un message par **ce lapin**, à
l'heure dite : `/programmer demain 9h Bonjour mamie !`.

- **Le jour** s'écrit comme pour la météo : « aujourd'hui », « demain », « après-demain »,
  « samedi », « samedi prochain », « le 14 », « 14/12 », « 14 décembre », « 14 décembre 2027 ».
- **L'heure** : « 9h », « 9 h », « 9h30 », « 9h 30 », « 9 h 30 », « 9:30 », « 21h », « midi » ;
  « à » est accepté devant (« demain à 9h »). Le jour et l'heure viennent avant le texte, dans
  l'ordre qu'on veut.
- **Sans jour**, c'est la prochaine fois que vient cette heure : aujourd'hui, ou demain si elle
  est passée. De même, **un jour de la semaine seul** déjà passé aujourd'hui est celui de la
  semaine suivante : « lundi 9h » écrit un lundi à 10 h, c'est lundi prochain. Une date écrite
  (« le 14 », « 14/12 », « aujourd'hui ») passée est refusée. **Sans heure** (ou sans texte), le
  bot rappelle comment faire : « Écris /programmer, le jour, l'heure, puis le message : par
  exemple /programmer demain 9h Bonjour mamie ! »

Le bot demande ensuite le ton (« Sur quel ton ? », comme pour `/message`), puis répond « C'est
noté : je le dirai samedi 19 décembre, 09:00. » (« C'est noté (ton enjoué) : … » pour un ton
enjoué). Rien n'est programmé avant le choix du ton, qui vaut 10 minutes ; au-delà : « Message
expiré, renvoie-le avec /programmer. »

Les refus : « C'est déjà passé. », « Pas plus d'un an à l'avance. », « Cette date n'existe
pas. » (un 31 avril), « Écris un message de 1 à 300 caractères. », « Tu as déjà 10 messages
programmés qui attendent d'être dits : annules-en un avec /programmes, ou réessaie quand l'un
d'eux sera passé. » (dix au plus par compte), « 20 messages programmés attendent déjà d'être
dits par ce lapin : réessaie quand l'un d'eux sera passé. » (vingt au plus, d'où qu'ils
viennent). Avant même de demander le ton : sans serveur de messages, « Ce lapin n'est pas
inscrit sur un serveur de messages (ligne Messages de la page Services du lapin). » ; juste
après un redémarrage, tant que le lapin n'a pas l'heure du réseau (il n'a pas de pile, son
horloge serait fausse), « Le lapin n'a pas encore l'heure du réseau : réessaie dans une
minute. »

`/programmes` (ou le bouton Programmés) liste les messages que **ce compte** a programmés et
que le lapin n'a pas encore dits, du plus proche au plus lointain, avec un bouton **Annuler 1**,
**Annuler 2**… par message :

```text
Tes messages programmés :
1. samedi 19 décembre, 09:00 : « Bonjour mamie ! »
2. jeudi 24 décembre, 23:59 : « Joyeux Noël ! » (ton enjoué)
```

Un bouton **Annuler** répond « Message annulé : je ne le dirai pas. » ; pour un message déjà dit
ou annulé, « Ce message n'est plus programmé (déjà dit ou annulé). » Chaque compte ne voit et
n'annule que les siens. La ligne Messages de l'interface web les voit tous, avec leur origine
(« Telegram : Léa »), et peut les supprimer.

**La veille**, si la voix du message n'est toujours pas prête (le serveur de messages ne
répond plus depuis la programmation), le bot prévient, une seule fois, et au plus tôt une heure
après la programmation : « Je dois dire « Bonjour mamie ! » samedi 19 décembre, 09:00, mais sa
voix n'est pas encore prête (le serveur de messages ne l'a pas encore faite). Si elle manque
encore à l'heure, je ferai seulement sonner un carillon. » Si Telegram ne répond pas à ce
moment, le bot réessaie la minute suivante.

**Retirer un compte** (ou oublier le bot) supprime aussi ses messages programmés pas encore
dits : un accès retiré ne fait plus rien dire au lapin. Le reste (lapin endormi, éteint ou sans
Internet à l'heure dite, changement d'heure) se passe comme pour un message programmé dans
l'interface : voir [Messages](messages.md#faire-dire-un-message-plus-tard).

### L'état de santé : /etat

Le bot répond par un résumé, par exemple :

```text
Lapin du salon
État : réveillé
Allumé depuis : 3 j 4 h
Adresse : 192.0.2.20 (nabaztag-123.local)
Adresse sur Internet (celle de la box) : 192.0.2.77
Charge : 0.41 / 0.52 / 0.60
Mémoire : 70 / 477 Mo utilisés
Carte SD : 3.9 / 14.5 Go utilisés (27 %)
Température : 48 °C
Alimentation : OK
Wi-Fi : 90 %
Heure : synchronisée
Services : tous actifs
Système : Debian GNU/Linux 13 (trixie)
Carte : Raspberry Pi Zero W Rev 1.1
DietPi 9.20.2
nabz : 1.8.1 (1.9.0 disponible)
```

| Ligne | Signification |
|---|---|
| Nom | Le nom du lapin sur le serveur de messages, sinon son nom d'hôte. |
| État | réveillé, endormi, en train de jouer, à l'écoute (commande vocale) ou occupé. |
| Allumé depuis | Le temps depuis le dernier démarrage. |
| Adresse | L'adresse du lapin sur le réseau local, et son nom en `.local` : de quoi ouvrir son interface. |
| Adresse sur Internet | L'adresse de la box sur Internet, comme la page Système la montre : demandée à un service STUN de Cloudflare (voir [Ce que le lapin envoie](envois.md)), puis gardée 10 minutes (30 secondes si elle n'a pas été trouvée). Sans réponse en 2 secondes, la ligne dit « introuvable pour l'instant (renvoie /etat plus tard) ». `/etat` donne l'adresse internet de la box à toute personne autorisée sur le bot ; le message passe par les serveurs de Telegram. |
| Charge | La charge moyenne du processeur sur 1, 5 et 15 minutes. |
| Mémoire | La mémoire utilisée (mémoire totale moins mémoire disponible) sur la mémoire totale. |
| Carte SD | L'espace utilisé sur la carte SD, sur sa taille, en Go de 1024 Mo comme DietPi, et la part utilisée. |
| Température | La température du processeur. |
| Alimentation | « OK », ou « tension trop basse » quand le Pi la signale : bloc secteur trop faible, câble trop long ou mauvais contact. Première cause des plantages inexpliqués. Une baisse brève échapperait à une lecture ponctuelle du capteur : le lapin surveille donc la tension en continu, et la ligne dit combien de baisses il a vues, en combien de temps, et depuis combien de temps date la dernière (« OK maintenant, mais 3 baisses de tension en 5 h 00 (la dernière il y a 2 h 05). Cause probable : bloc secteur trop faible, câble trop long ou mauvais contact »). Le compte repart à chaque redémarrage du lapin ou mise à jour : `journalctl -k` garde les baisses précédentes (le journal est gardé d'un démarrage à l'autre sur l'image de nabz). Si le lapin ne donne pas son compte à temps, la ligne le dit (« OK pour l'instant (baisses passées inconnues) »). |
| Wi-Fi | La qualité de la liaison Wi-Fi. |
| Heure | « synchronisée » quand le lapin a reçu l'heure du réseau depuis son démarrage. Sinon, les messages programmés, les anniversaires et le coucher attendent. |
| Services | « tous actifs », ou la liste des services du système en panne. |
| Système | Le système d'exploitation (nom et version de Debian ou Raspbian). |
| Carte | Le modèle de Raspberry Pi. |
| DietPi | La version de DietPi, et « mise à jour disponible » quand DietPi en signale une. |
| Paquets à mettre à jour | Le nombre de paquets du système en attente, s'il y en a. |
| nabz | La version de nabz installée, et la dernière publiée si elle est plus récente (vérifiée au plus une fois par jour). |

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
- **Tous les comptes associés ont les mêmes droits**, redémarrage et extinction compris, et
  l'[aide à distance](#laide-à-distance-120) quand elle est permise. N'associez que des personnes
  de confiance, et retirez un compte dès qu'il n'en a plus besoin (téléphone perdu, départ).
- **Les actions lourdes sont confirmées** : redémarrer, éteindre, mettre à jour et relancer un
  service demandent d'appuyer sur le bouton **Oui** dans les 2 minutes. Une commande n'est jamais
  exécutée deux fois, même après une coupure.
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
