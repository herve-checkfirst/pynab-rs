[English](en/choregraphies.md) · **Français**

# Les chorégraphies

La page « Chorégraphies » de l'interface web sert à composer une danse des lumières et des
oreilles du lapin : on la regarde d'abord dans la page, sur un lapin dessiné, puis on la fait
jouer au vrai lapin.

[Retour au sommaire](README.md)

## La page

Elle est dans le menu de l'interface, entre « Tags NFC » et « Connexions ». Elle montre :

- une **palette** de couleurs, avec « Autre couleur » pour en choisir une librement, « Éteinte »
  et « Inchangée » ;
- la **durée d'un temps**, en millisecondes (de 10 à 2550, par pas de 10 ; 100 par défaut) ;
- la **frise** : une colonne par étape, une ligne par LED (nez, gauche, centre, droite, bas),
  une par oreille, et la durée de l'étape en temps ;
- à droite, le **lapin dessiné** et les boutons « Aperçu ici », « Jouer sur le lapin » et
  « Arrêter ».

La durée totale s'affiche à côté de la durée d'un temps ; elle passe en rouge au-delà de
5 minutes.

![La partie Composition de la page : la palette de couleurs, la durée d'un temps et la durée totale, la frise des étapes avec les LED colorées, les oreilles et les temps de chaque étape ; à droite le lapin dessiné et les boutons Aperçu ici, Jouer sur le lapin et Arrêter.](images/choregraphie-editeur-1.11.png)

## Composer

1. Choisissez une couleur dans la palette, puis cliquez sur les cases des LED à allumer. La
   couleur « Éteinte » éteint la LED ; « Inchangée » efface la case : la LED garde alors l'état
   de l'étape précédente.
2. Pour une oreille, choisissez une position de 0 à 16 (0 : oreille dressée, vers le haut ; un
   tour complet compte 17 positions), et le sens du mouvement : « en avant » ou « en arrière ».
   Le tiret laisse l'oreille où elle est.
3. Réglez la durée de chaque étape, en temps (de 1 à 255).
4. Au-dessus de chaque colonne, quatre boutons : déplacer l'étape vers la gauche ou la droite,
   la dupliquer (« + »), la supprimer (« × »). « Ajouter une étape » en ajoute une vide à la fin.
   « Tout recommencer », puis « Tout effacer ? », repart d'une seule étape vide.
   « Au hasard » invente une chorégraphie : de 8 à 16 étapes, de 5 à 15 secondes, en 2 ou 3
   couleurs qui vont ensemble ; recliquez pour en tirer une autre. Si la chorégraphie en cours a
   été retouchée, « Remplacer ? » demande confirmation. Le titre et le nom sont vidés, pour ne
   pas écraser par mégarde une chorégraphie enregistrée.

Ce qu'une étape ne règle pas reste comme à l'étape précédente : une étape vide est une pause.

La chorégraphie en cours est gardée par le navigateur : on la retrouve en revenant sur la page,
dans le même navigateur. Pour la garder sur le lapin, enregistrez-la (voir « Mes
chorégraphies »).

## Regarder, puis jouer

- **Aperçu ici** joue la chorégraphie sur le lapin dessiné ; la colonne en cours est surlignée.
  Chaque oreille fait un tour complet en quatre secondes environ. Si elle est dressée,
  sa pointe vient vers vous quand vous choisissez « en avant ». Le mouvement se poursuit
  d'une étape à l'autre jusqu'à la position demandée ou jusqu'à un nouvel ordre.
  Le mouvement suivant part de la position en cours. À la fin, les oreilles reviennent
  en position dressée. Si la réduction des animations est
  activée, les oreilles passent directement à chaque position. L'aperçu commence avec les LED
  éteintes et les oreilles dressées. Le vrai lapin part de son état du moment.
  Pour voir un tour complet dans l'aperçu, partez de la position dressée et choisissez
  **10**, puis **0** dans le même sens. À 100 ms par temps, prévoyez 20 temps par étape
  (deux secondes).
- **Jouer sur le lapin** l'envoie au lapin, qui la joue aussitôt ; le dessin la suit en même
  temps. Le lapin doit être au repos : s'il dort, ou s'il est occupé (une annonce, la radio…),
  la page le dit, et il suffit de réessayer plus tard.
- **Arrêter** interrompt les deux.

<img src="images/choregraphie-apercu-1.11.png" width="180" alt="Le lapin dessiné pendant l'aperçu, ses LED allumées aux couleurs de la chorégraphie.">

À la fin, le lapin reprend de lui-même son état habituel : les oreilles reviennent à leur
position et les LED à leur animation (météo, qualité de l'air…).

## Mes chorégraphies

La deuxième section de la page garde les chorégraphies sur le lapin.

- **Enregistrer** : donnez un titre (de 1 à 60 caractères) ; le nom pour les services se
  remplit tout seul à partir du titre (« Fête de Noël » donne `fete-de-noel`), et peut être
  changé : de 1 à 40 lettres minuscules sans accent, chiffres, `-` ou `_`, en commençant par une
  lettre ou un chiffre. Si le nom existe déjà, le bouton devient « Remplacer ». Le titre ne peut
  pas contenir de caractères invisibles (marques de sens d'écriture, espaces de largeur nulle).
- **La liste**, rangée par titre, montre pour chaque chorégraphie son titre, son nom pour les
  services (`nabchor/<nom>.chor`) et sa durée, avec quatre actions :
  - « Ouvrir » la remet dans la frise, à la place de la chorégraphie en cours, pour la regarder,
    la jouer ou la modifier ;
  - « Renommer » demande le nouveau nom ; un nom déjà pris est refusé ; les moments et les tags
    NFC qui l'utilisaient suivent ;
  - « Télécharger » donne le fichier `.chor`, au format des chorégraphies de pynab ;
  - « Supprimer », puis « Supprimer ? » pour confirmer ; les moments qui l'utilisaient
    reprennent leur chorégraphie habituelle, et les tags NFC qui la jouaient ne jouent plus
    rien (à réécrire avec une autre).

Le lapin garde au plus 100 chorégraphies. Elles sont dans
`/opt/nabz/donnees/nabchor/choreographies/nabchor/` : pour chacune, le fichier `.chor` que joue
le lapin, sa version en boucle dans `boucle/`, et un fichier `.json` (le titre et la frise) pour
la rouvrir dans la page. Les choix de la section suivante et des tags NFC (200 au plus) sont dans
`/opt/nabz/donnees/nabchor/etat/usages.json`. Les mises à jour de nabz n'y touchent pas. Chaque
fichier est écrit à côté, forcé sur la carte SD, puis renommé : une coupure de courant laisse
l'ancien ou le nouveau, jamais un fichier à moitié écrit. Si `usages.json` devient illisible, la
page le dit et n'écrit plus rien par-dessus, pour ne pas perdre les choix.

## Quand le lapin danse

La troisième section choisit, pour chaque moment, une chorégraphie enregistrée, ou garde la
chorégraphie habituelle du service :

| Moment | Avec un son | Habituellement |
|---|---|---|
| Messages lus | oui | des lumières au hasard |
| Anniversaires | oui | des lumières au hasard |
| Carillon de l'heure | oui | des lumières au hasard |
| Réveil, coucher | oui | des lumières au hasard |
| Humeurs (surprises) | oui | des lumières au hasard |
| Tai chi | non | le tai chi de pynab |

Avec un son, la chorégraphie tourne en boucle jusqu'à la fin du son : une chorégraphie de deux
secondes accompagne ainsi tout un message. Elle ne couvre que le son principal : pour un message
ou une humeur, les respirations avant et après gardent leurs lumières habituelles. Le tai chi,
sans son, la joue une fois. Le choix compte dès le moment suivant, sans redémarrer, dans la page
comme dans Telegram (`/taichi`, `/humeur`) ; une chorégraphie supprimée rend l'habituelle, et
une chorégraphie renommée garde ses moments.

Trois autres façons de la faire jouer :

- **un tag NFC** : dans la page **Tags NFC**, posez un tag, choisissez l'application
  « Chorégraphie », puis la chorégraphie, et écrivez le tag. Le lapin la joue chaque fois qu'il
  voit ce tag. Un tel tag se partage avec un lapin de la famille (1.16 : voir
  [Partager un tag](garenne.md#partager-un-tag-116)) ;
- **Telegram** : `/danse` propose les chorégraphies enregistrées, un bouton chacune (voir
  [Telegram](telegram.md)) ;
- **Home Assistant** : la liste « Chorégraphie » de l'appareil Nabaztag (voir [MQTT](mqtt.md)).

## Les limites

| Quoi | Limite |
|---|---|
| Étapes | de 1 à 500 |
| Durée d'une étape | de 1 à 255 temps |
| Durée d'un temps | de 10 à 2550 ms, par pas de 10 ms |
| Durée totale | 5 minutes au plus |
| Position d'une oreille | de 0 à 16 |
| Chorégraphies enregistrées | 100 au plus |
| Titre | de 1 à 60 caractères |
| Tags NFC « Chorégraphie » | 200 au plus |

## Côté technique

La page envoie le modèle (la durée d'un temps et les étapes, en JSON) à `nabweb-rs`, qui le
vérifie et le traduit au format binaire des chorégraphies de pynab (format « MTL » : tempo, LED,
oreilles), puis le passe à `nabd-rs` dans une commande. La version en boucle finit par un saut
inconditionnel vers la première étape (code 18 du format). Le modèle, son encodage et tout ce
que `nabweb-rs` (qui écrit) et `nabz` (qui lit) doivent comprendre de la même façon (noms,
moments, chemins, `usages.json`) sont dans une petite bibliothèque commune, `nabz-rs/nabchor`.
Les services lisent `usages.json` au moment de jouer (`nabz-rs/src/choreographies.rs`) ; les
tags NFC « Chorégraphie » portent le numéro d'application 14, propre à nabz. Seuls les dossiers
`choreographies/nabchor` et `etat` appartiennent au service web : `nabd-rs`, qui tourne en root,
cherche chaque son et chaque chorégraphie dans tous les dossiers de `/opt/nabz/donnees`, et n'y
suit pas un lien qui en sort. Le détail est dans
[nabz-rs/nabweb-rs/README.md](../nabz-rs/nabweb-rs/README.md) (« Chorégraphies »).
