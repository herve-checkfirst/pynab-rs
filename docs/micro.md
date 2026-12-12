[English](en/micro.md) · **Français**

# Régler le micro

La page **Micro** de l'interface web vérifie le micro du lapin, dit quel canal utiliser, et
cherche le réglage de gain qui donne la voix la plus nette pour les
[commandes vocales](commandes-vocales.md). C'est un assistant pas à pas : il n'y a rien à
connaître du son pour s'en servir.

[Retour au sommaire](README.md)

## Pourquoi régler le micro

Le micro change d'un lapin à l'autre. Sur le lapin qui a servi à mettre au point nabz :

- le canal gauche est inutilisable : saturé, avec un décalage continu ;
- un fort bourdonnement se trouve entre 8 et 25 Hz ;
- trop de gain sature les deux canaux.

Le modèle des commandes vocales a été entraîné sur des prises faites avec un réglage précis
(capture 39, boost 3). Un micro trop faible, saturé, ou écouté sur le mauvais canal fait que
les mots sont mal compris.

Vérifiez le micro :

- si les commandes vocales sont souvent mal comprises ;
- après un changement de matériel (carte, micro) ;
- sur un nouveau lapin.

## Où la trouver

Interface web, page **Système**, section **Matériel** : bouton **Micro…**. Le bouton n'apparaît que si la carte son a une entrée. La page
est aussi à l'adresse `/micro/` de l'interface.

## Avant de commencer

- Choisissez un moment calme : pas de radio, de télévision ni de conversation à côté.
- Le lapin doit être au repos : réveillé, et ne rien jouer. S'il dort, réveillez-le d'abord.
- Placez-vous à environ 30 cm du lapin, et gardez la même distance pendant tout l'essai.
- Comptez une minute pour la vérification, et quelques minutes pour la recherche du meilleur
  réglage (neuf essais de deux prises chacun).

À chaque prise, le lapin joue un court signal sonore, puis son nez devient violet pendant
l'enregistrement.

## La démarche pas à pas

### 1. La vérification

1. Cliquez sur **Commencer la vérification**. La page affiche « Silence, s'il vous plaît : ne
   parlez pas pendant quelques secondes… ». Le lapin enregistre 3 secondes de silence : ne
   dites rien.
2. La page affiche ensuite « Placez-vous à environ 30 cm du lapin. Après son signal sonore,
   parlez normalement, par exemple : « quelle heure est-il ? » ». Cliquez sur **Je suis prêt**.
3. Après le signal sonore, dites la phrase d'une voix normale. Le lapin enregistre 4 secondes.
4. Le tableau des mesures s'affiche, une colonne par canal (gauche et droit), avec un verdict
   par canal et une phrase qui dit quoi faire. Voir [Lire le tableau](#lire-le-tableau).

Si le verdict du canal utilisé est « Nette », vous pouvez vous arrêter là.

### 2. La recherche du meilleur réglage

Après la vérification, la page propose **Chercher le meilleur réglage**. Le lapin essaie neuf
réglages de gain. Pour chacun :

1. « Réglage n sur 9 : silence, s'il vous plaît… » : ne dites rien ;
2. « Réglage n sur 9 : après le signal sonore, dites « quelle heure est-il ? » » : redites la
   même phrase, à la même distance, du même ton.

Une barre de progression suit les essais. **Arrêter** interrompt la recherche à la fin de
l'essai en cours ; la proposition se fait alors avec les réglages déjà essayés.

Les neuf réglages vont de +25 à +41 dB de gain total :

| Essai | Capture | Boost | Gain total |
|---|---|---|---|
| 1 | 39 | 1 | +25 dB |
| 2 | 31 | 2 | +26 dB |
| 3 | 23 | 3 | +29 dB |
| 4 | 47 | 1 | +31 dB |
| 5 | 39 | 2 | +32 dB |
| 6 | 31 | 3 | +35 dB |
| 7 | 55 | 1 | +37 dB |
| 8 | 47 | 2 | +38 dB |
| 9 | 39 | 3 | +41 dB |

« Capture » est le volume d'enregistrement de la carte son, « boost » l'amplification du micro
(0, +13, +20 ou +29 dB) ; le boost seul serait trop grossier, d'où les combinaisons.

À la fin, la page affiche un tableau des essais (pour chaque canal : le pic de la voix et
l'écart entre la voix et le bruit) et sa proposition, par exemple : « Réglage proposé :
capture 39, boost 3 (41 dB), canal droit (1). »

La proposition est l'essai au meilleur rapport entre la voix et le bruit, sans saturation, avec
un pic de voix entre −12 et −3 dBFS. Si aucun essai ne convient, la page le dit : « Aucun
réglage ne donne une voix nette sans saturation : parlez un peu plus fort ou plus près, puis
réessayez. »

### 3. Appliquer

**Appliquer** enregistre la proposition : le gain du micro et le canal des commandes vocales.
La page confirme : « Le réglage est enregistré. Les commandes vocales l'utilisent dès
maintenant. » Rien à redémarrer.

Tant que vous n'avez pas cliqué sur **Appliquer**, rien n'est enregistré : pendant les essais,
les gains ne changent que le temps de la prise, puis reprennent leur valeur d'avant, même après
une erreur.

### 4. Revenir en arrière

La première fois que vous appliquez un réglage, l'ancien est mis de côté. **Rétablir le réglage
précédent**, en bas de la page, le remet. La page répond « Le réglage précédent est rétabli. »,
ou « Le réglage en place est déjà celui d'origine. » s'il n'y a rien à rétablir.

Le retour ne touche qu'au micro : le volume du haut-parleur reste tel que vous l'avez réglé
depuis.

## Lire le tableau

| Ligne | Ce que c'est | Bon signe |
|---|---|---|
| Bruit de fond (dBFS) | Le niveau du silence, après le filtre qui coupe sous 100 Hz. | Bas : −50 dBFS ou moins. |
| Bourdonnement sous 100 Hz | La part du silence sous 100 Hz, coupée avant la reconnaissance. | Sans importance tant que le bruit de fond reste bas. |
| Décalage continu | La moyenne du signal, en part de la pleine échelle. | Près de 0 ; au-delà de 10 % : inutilisable. |
| Saturation dans le silence | La part des échantillons écrêtés pendant le silence. | 0 ; au-delà de 0,1 % : inutilisable. |
| Niveau de la voix (dBFS) | La seconde et demie la plus forte de la parole : ce qu'écoute la reconnaissance. | |
| Pic de la voix (dBFS) | L'échantillon le plus fort de la parole. | Entre −12 et −3 dBFS ; sous −20 dBFS : « Trop faible ». |
| Saturation de la voix | La part des échantillons écrêtés pendant la parole. | 0, sinon « Saturée ». |
| Voix au-dessus du bruit (dB) | Le niveau de la voix moins le bruit de fond. | 15 dB ou plus, sinon « Trop faible ». |

Le dBFS mesure un niveau par rapport au maximum que la carte son peut enregistrer : 0 dBFS est
ce maximum, les valeurs sont donc négatives, et plus elles sont proches de 0, plus le son est
fort.

### Les verdicts

| Verdict | Couleur | Signification | Que faire |
|---|---|---|---|
| Nette | vert | La voix est nette, bien au-dessus du bruit de fond. | Rien. |
| Trop faible | orange | La voix est trop faible, ou trop proche du bruit de fond. | Parler plus près, ou chercher le meilleur réglage. |
| Saturée | orange | La voix est trop forte et se déforme. | Chercher le meilleur réglage. |
| Inutilisable | rouge | Le canal sature ou est décalé même en silence, ou n'enregistre rien. | Rien si l'autre canal est bon : la page le choisira. Si aucun canal n'est utilisable, vérifier le micro, ou chercher le meilleur réglage. |

Le meilleur canal est celui au meilleur verdict, puis au meilleur rapport entre la voix et le
bruit. Sous le tableau, la page dit lequel les commandes vocales utilisent : « Les commandes
vocales utilisent le meilleur canal, … », ou, si ce n'est pas le meilleur, « Le meilleur canal
est le …, mais les commandes vocales utilisent le … : cherchez le meilleur réglage, puis
appliquez-le. »

### Deux seuils différents

Le verdict dit « Trop faible » sous −20 dBFS de pic (ou sous 15 dB au-dessus du bruit), alors
que la recherche vise un pic entre −12 et −3 dBFS. Ainsi :

- une voix « Nette » à −15 dBFS de pic n'est pas retenue par la recherche, qui préfère un
  réglage un peu plus fort ;
- la recherche peut proposer un essai « Trop faible » : au bon niveau de pic, sans saturation,
  mais à moins de 15 dB du bruit, quand aucun essai ne fait mieux. Le lapin est bruyant :
  parler plus près aide.

## Le canal

Le micro du lapin enregistre deux canaux, gauche (0) et droit (1). Les commandes vocales n'en
écoutent qu'un : le droit par défaut, ou celui choisi sur cette page.

Un administrateur peut aussi imposer le canal par la variable `NABD_KWS_CHANNEL` du service
`nabd-rs`. Dans ce cas elle l'emporte, et la page le signale : « NABD_KWS_CHANNEL est défini
dans nabd-rs.service : c'est lui qui choisit le canal, quoi que cette page applique. »

## Messages d'erreur

| Message | Que faire |
|---|---|
| « Le lapin est occupé, nouvel essai… » | Rien : le lapin joue quelque chose (l'heure, un message…). La page réessaie, cinq fois à trois secondes d'intervalle. |
| « Le lapin est occupé : attendez qu'il soit au repos, puis réessayez. » | Attendre la fin de ce qu'il joue ; s'il dort, le réveiller. |
| « Le lapin est occupé : la recherche s'arrête avec les réglages déjà essayés. » | Le lapin s'est endormi, ou est resté occupé trop longtemps. La proposition porte sur les essais faits ; relancer plus tard pour les autres. |
| « Le micro n'a pas pu enregistrer (voir le journal de nabd). » | Voir le journal : `journalctl -u nabd-rs`. |
| « Nabd ne fonctionne pas. » | Le programme du matériel est arrêté : `systemctl status nabd-rs`. |

## Ce que fait la page, en coulisse

Pour qui veut savoir, ou revenir en arrière à la main :

- **Appliquer** réécrit seulement trois lignes de `/var/lib/tagtagtag-sound/mixer.conf`, le
  fichier du démon qui règle la carte son au démarrage : `microphone-enabled=true`,
  `input1-base=<boost>` et `capture-base=<capture>`. Les autres lignes et les commentaires
  restent tels quels. La première fois, une copie est faite :
  `mixer.conf.avant-calibration`. Le démon relit le fichier aussitôt.
- Le canal va dans `/var/lib/nabz/micro.json` (par exemple `{"channel": 1}`), relu à chaque
  commande vocale.
- Aucun enregistrement n'est gardé : chaque prise est mesurée, puis oubliée.
- Pendant une prise, comme pendant une commande vocale, le lecteur NFC des cartes 2022 s'arrête
  de chercher les tags : son champ brouille le micro gauche. Il reprend aussitôt après. Un tag
  déjà sur le nez n'est pas compté deux fois ; un tag posé pendant la pause est vu à la fin.

Revenir en arrière à la main, en root : remettre dans `mixer.conf` les lignes
`microphone-enabled`, `input1-base` et `capture-base` de `mixer.conf.avant-calibration` (la
copie entière ramènerait aussi l'ancien volume du haut-parleur), puis :

```sh
rm -f /var/lib/tagtagtag-sound/mixer.conf.avant-calibration /var/lib/nabz/micro.json
kill -USR1 "$(cat /run/tagtagtag-mixerd.pid)"
```

Mesurer le micro à la main, en SSH (rien d'autre ne doit écouter le micro au même moment) :

```sh
arecord -q -D plughw:CARD=tagtagtagsound -f S16_LE -r 16000 -c 2 -t raw -d 3 | /opt/nabz/bin/nabz-kws micro measure
```

Le détail technique (paquets échangés avec `nabd-rs`, calcul des verdicts) est dans
[nabz-rs/kws/README.md](../nabz-rs/kws/README.md), « Régler le micro ».
