[English](README.en.md) · **Français**

# kws : les commandes vocales du lapin

Reconnaissance de **mots-clés** embarquée, à la place de Kaldi et Snips (trop lourds pour le
Pi Zero) : un vocabulaire fermé, un petit réseau convolutif (DS-CNN) exporté en ONNX et exécuté
par [tract](https://github.com/sonos/tract) (pur Rust), sur le lapin lui-même.

Les caractéristiques (log-mel 16 kHz, 40 bandes, 148 trames pour 1,5 s : `src/features.rs`)
sont calculées par le **même code Rust** à l'entraînement et sur le lapin : le modèle voit
toujours les mêmes nombres.

Classes du modèle `kws-v1` (`modele/`) :

| Classe | On dit | Intention envoyée par nabd-rs |
|---|---|---|
| `dis_moi` | « dis-moi », « dis-moi lapin » | `nab8balld/8ball` |
| `dodo` | « dodo », « au dodo ! » | `nabclockd/sleep` |
| `heure` | « quelle heure », « quelle heure est-il ? » | `nabclockd/clock` |
| `meteo` | « météo », « la météo » | `nabweatherd/forecast` (aujourd'hui) |
| `meteo_demain` | « météo demain », « la météo de demain » | `nabweatherd/forecast` (demain) |
| `pollution` | « pollution », « la pollution » | `nabairqualityd/forecast` |
| `radio` | « radio », « la radio » | `nabradio/play` |
| `surprise` | « surprise », « surprise ! » | `nabsurprised/surprise` |
| `taichi` | « taï-chi », « le taï-chi » | `nabtaichid/taichi` |
| `autre` | tout autre mot ou phrase | rien (pas compris) |
| `silence` | rien, bruit de fond | rien (pas compris) |

## Le binaire `nabz-kws`

Un seul binaire, outil d'entraînement sur le serveur et d'écoute sur le lapin :

```sh
nabz-kws dataset --speech DIR [--background DIR] --out DIR   # jeu d'entraînement
nabz-kws classify MODELE.onnx CLASSES.json FICHIER…          # reconnaît des wav ou mp3
nabz-kws bench MODELE.onnx [N]                               # vitesse et mémoire
nabz-kws listen [--model M] [--classes C] [--rate 16000] [--channels 2] [--channel 1]
nabz-kws micro measure [--json] [--channels 2]               # niveaux du micro (voir plus bas)
```

`listen` est lancé par nabd-rs pendant l'appui sur le bouton : il lit du PCM brut S16_LE sur
l'entrée standard jusqu'à sa fin, garde les 4 dernières secondes d'un canal (le **droit** par
défaut : le gauche du lapin est très bruité), en prend la fenêtre de 1,5 s la plus forte et écrit
une ligne JSON :

```json
{"class":"meteo","probability":0.97}
```

Code de sortie 0 si la reconnaissance a tourné, autre chose sinon (modèle absent, options
fausses…). Chemins par défaut : `/opt/nabz/share/kws/kws.onnx` et `kws.json`.

Le léger souffle de l'entraînement (±0,001) est ajouté à chaque enregistrement : sans lui, un
silence numérique (entrée vide, micro muet) était pris pour « météo » à 99 %.

## Côté nabd-rs

Bouton maintenu 2 s quand le lapin est au repos : état `recording`, nez violet, son
`asr/listen.mp3`, puis `arecord -D plughw:CARD=tagtagtagsound -f S16_LE -r 16000 -c 2 -t raw`
écrit dans un tube lu par `nabz-kws listen`. Au relâchement (ou après 5 s), arecord reçoit
SIGTERM, `asr/acquired.mp3` est joué pendant la reconnaissance (5 s au plus, sinon nabz-kws est
tué), puis l'événement `asr_event` part vers les services (`asr/<app>`, `asr/*`), ou le son
`asr/failed/*.mp3` si rien n'est compris (classe `autre` ou `silence`, ou probabilité sous le
seuil). Rien de l'enregistrement n'est gardé ; le journal donne la classe, la probabilité et
les durées.

Réglages, par variables d'environnement de `nabd-rs.service` (`Environment=`), tous facultatifs :

| Variable | Défaut |
|---|---|
| `NABD_KWS` | `/opt/nabz/bin/nabz-kws` |
| `NABD_KWS_MODEL` | `/opt/nabz/share/kws/kws.onnx` |
| `NABD_KWS_CLASSES` | `/opt/nabz/share/kws/kws.json` |
| `NABD_KWS_THRESHOLD` | `0.6` (probabilité minimale, de 0 à 1) |
| `NABD_KWS_CHANNEL` | canal du micro, `0` (gauche) ou `1` (droit) ; sans elle, celui choisi sur la page « Micro » (`micro.json`), sinon `1` |
| `NABD_MICRO_FILE` | `/var/lib/nabz/micro.json` (le canal choisi sur la page « Micro ») |
| `NABD_TONE_FILE` | `/var/lib/nabz/tone.json` (les basses et aigus, réglés sur la page « Lapin ») |
| `NABD_MIXER_CONF` | `/var/lib/tagtagtag-sound/mixer.conf` (réglages de tagtagtag-mixerd, page « Micro ») |
| `NABD_MIXERD_PID` | `/run/tagtagtag-mixerd.pid` (PID de tagtagtag-mixerd, page « Micro ») |

Si l'un des trois fichiers manque, nabd-rs le dit au démarrage (journal `info`) et l'appui long
reste un `button_event` `hold` pour les services, comme avant.

## Régler le micro

### Quand l'utiliser

Le micro change d'un lapin à l'autre. Sur celui de production, le canal gauche est inutilisable
(saturé, avec un décalage continu), un fort bourdonnement se trouve entre 8 et 25 Hz, et trop de
gain sature les deux canaux. Le modèle a été entraîné sur des prises faites avec capture 39 et
boost 3. Si les commandes vocales sont souvent mal comprises, après un changement de matériel,
ou pour un nouveau lapin : vérifier le micro.

### Comment

Dans l'interface web, page **Système**, section Matériel : bouton **Micro…**
(`/micro/`). Un assistant, pas à pas :

1. « Commencer la vérification », puis le silence : le lapin (au repos) joue un court signal
   sonore, son nez devient violet, il enregistre 3 s ; ne rien dire.
2. « Je suis prêt », puis, après le signal sonore, parler normalement à 30 cm (« quelle heure
   est-il ? ») : 4 s. Le tableau par canal s'affiche, avec un verdict par canal et ce qu'il faut
   faire.
3. **Chercher le meilleur réglage** : 9 essais (boost 1, 2 ou 3, avec quelques valeurs de
   capture, de +25 à +41 dB), pour chacun un silence puis la même phrase après le signal
   sonore ; la progression s'affiche, **Arrêter** interrompt. La proposition : le meilleur
   rapport signal sur bruit sans saturation, la voix culminant entre −12 et −3 dBFS. Si le lapin
   est occupé (l'heure, un message…), la page attend et réessaie ; s'il s'endort ou que cela
   dure, elle s'arrête et propose le meilleur des réglages déjà essayés.
4. **Appliquer** garde la proposition ; **Rétablir le réglage précédent** la défait.

Pendant les essais, les gains ne sont changés que le temps de la prise, puis remis comme avant
(même après une erreur). Rien n'est écrit avant « Appliquer », et aucun enregistrement n'est
gardé.

Qui fait quoi : nabweb-rs (utilisateur `nabweb`, sans accès au son) envoie les paquets
`mic_test`, `mic_apply` et `mic_restore` à nabd-rs (voir `PROTOCOL.md`), qui règle amixer,
enregistre avec arecord et fait mesurer chaque prise par `nabz-kws micro measure --json` (le PCM
sur l'entrée, une ligne JSON en sortie : les niveaux de chaque canal). Le jugement (verdicts,
meilleur canal, meilleur réglage) est dans la bibliothèque, `src/micro.rs`, utilisée par
nabweb-rs sans le modèle (`default-features = false`).

À la main, en SSH (nabd-rs ne doit pas écouter au même moment : le micro n'accepte qu'un
lecteur) :

```sh
arecord -q -D plughw:CARD=tagtagtagsound -f S16_LE -r 16000 -c 2 -t raw -d 3 | nabz-kws micro measure
```

### Lire le tableau

| Ligne | Ce que c'est | Bon signe |
|---|---|---|
| Bruit de fond | niveau du silence, après le filtre qui coupe sous 100 Hz | bas : −50 dBFS ou moins |
| Bourdonnement sous 100 Hz | part de l'énergie du silence sous 100 Hz (coupée avant la reconnaissance) | sans importance tant que le bruit de fond reste bas |
| Décalage continu | moyenne du signal, en part de la pleine échelle | près de 0 ; au-delà de 10 % : inutilisable |
| Saturation dans le silence | part des échantillons écrêtés (valeur absolue ≥ 32 700) | 0 ; au-delà de 0,1 % : inutilisable |
| Niveau de la voix | la seconde et demie la plus forte de la parole, ce que lit la reconnaissance | |
| Pic de la voix | l'échantillon le plus fort de la parole | entre −12 et −3 dBFS (cible de la recherche) ; sous −20 dBFS : « Trop faible » |
| Saturation de la voix | part des échantillons écrêtés de la parole | 0, sinon « Saturée » |
| Voix au-dessus du bruit | niveau de la voix moins bruit de fond | 15 dB ou plus, sinon « Trop faible » |

Verdicts : **Nette** (vert), **Trop faible** ou **Saturée** (orange : changer le gain),
**Inutilisable** (rouge : saturé ou décalé même en silence, ou muet). Le meilleur canal est celui
au meilleur verdict, puis au meilleur rapport voix sur bruit.

Deux seuils différents : le verdict dit « Trop faible » sous −20 dBFS de pic (ou sous 15 dB
au-dessus du bruit), alors que la recherche vise un pic entre −12 et −3 dBFS. Une voix
« Nette » à −15 dBFS n'est donc pas retenue par la recherche ; à l'inverse, la recherche peut
proposer un essai « Trop faible » : au bon niveau de pic, sans saturation, mais à moins de 15 dB
du bruit, quand aucun essai ne fait mieux (le lapin est bruyant : parler plus près aide).

### Ce que fait « Appliquer »

- Dans `/var/lib/tagtagtag-sound/mixer.conf` (lu par `tagtagtag-mixerd`, le démon de
  tagtagtag-sound qui règle le mixer au démarrage), seules les clés du micro sont réécrites :
  `microphone-enabled=true`, `input1-base=<boost>`, `capture-base=<capture>` ; les autres lignes
  et les commentaires restent tels quels. Écriture par un fichier temporaire renommé ; la
  première fois, une copie `mixer.conf.avant-calibration` est faite (vide s'il n'y avait pas de
  fichier).
- mixerd relit le fichier (SIGUSR1, PID dans `/run/tagtagtag-mixerd.pid`, nom du processus
  vérifié).
- Le canal des commandes vocales va dans `/var/lib/nabz/micro.json` (`{"channel": 0}`), lu par
  nabd-rs à chaque écoute. La variable `NABD_KWS_CHANNEL` de `nabd-rs.service`, si elle est
  définie, passe avant (la page le signale).

### Revenir en arrière

- Sur la page : **Rétablir le réglage précédent**. Les trois clés du micro de `mixer.conf`
  reprennent les valeurs de la copie (retirées si elle n'en a pas) ; les autres lignes, dont le
  volume du haut-parleur (`speaker-base`, réécrit par `nabz-volume`), restent telles qu'elles
  sont. La copie et `micro.json` sont retirés, mixerd relit. Sans copie, la page répond que le
  réglage en place est déjà celui d'origine.
- À la main, en root : remettre dans `/var/lib/tagtagtag-sound/mixer.conf` les lignes
  `microphone-enabled`, `input1-base` et `capture-base` de `mixer.conf.avant-calibration` (la
  copie entière ramènerait aussi l'ancien volume du haut-parleur), puis :

  ```sh
  rm -f /var/lib/tagtagtag-sound/mixer.conf.avant-calibration /var/lib/nabz/micro.json
  kill -USR1 "$(cat /run/tagtagtag-mixerd.pid)"
  ```

## Chiffres de `kws-v1`

- Test sur des voix jamais entendues à l'entraînement : **95 %**.
- Sur le lapin (Pi Zero W) : chargement du modèle 0,36 s (pendant qu'on parle), caractéristiques
  et inférence 0,61 s, pic de mémoire 10 Mo.
- Modèle : 92 Kio.

## Entraîner un modèle

Tout se passe sur le serveur. Les données restent **hors du dépôt** :

- `~/dev/kws-donnees/<classe>/<voix>-<n>[-<variante>].wav` : les exemples parlés, un dossier par
  classe (sauf `silence`, fabriquée à partir des fonds). Le préfixe avant le premier `-` est la
  voix : le test se fait sur des voix jamais vues à l'entraînement.
- `~/dev/kws-fonds/` : 250 sons de fond (sons du lapin et de ses services…), wav ou mp3.

### 1. Exemples parlés

Les exemples de `kws-v1` sont des voix de synthèse et des enregistrements, en français : deux
formulations par classe (celles du tableau, plus « météo ! » pour une partie des voix),
rééchantillonnées en 16 kHz mono ; 116 à 148 fichiers par classe. La classe `autre` (290
fichiers) prend quelques paroles par voix dans une liste de mots et phrases quelconques, dont
des pièges proches des mots-clés (« métro », « rodéo », « radis », « dodu », « surpris »,
« taxi », « c'est l'heure »…). Les exemples ne sont pas dans le dépôt : seule l'arborescence
ci-dessus compte ici.

### 2. Jeu d'entraînement

```sh
nabz-kws dataset --speech ~/dev/kws-donnees --background ~/dev/kws-fonds --out ~/dev/kws-jeu
```

Chaque exemple est ramené à sa seconde et demie la plus forte, puis copié 8 fois
(`--variants`) avec des changements au hasard : vitesse ±10 %, volume, place dans la fenêtre,
fond sonore 5 à 25 dB sous la voix, souffle. 1500 fenêtres de fond seul (`--silences`) font la
classe `silence`. Sortie : `features.npy`, `labels.npy`, `meta.json`.

### 3. Entraînement et export

```sh
python entrainer.py ~/dev/kws-jeu kws-v2.onnx [--epoques 30] [--voix-test 8]
```

Avec torch (et onnx pour l'export). 8 voix sont tirées pour le test ; la précision par classe et
les confusions sont affichées à la fin. Le script écrit `kws-v2.onnx` (normalisation incluse :
le Rust donne les caractéristiques brutes) et `kws-v2.json` (les classes, dans l'ordre des
sorties). `entrainer.py` passe `ruff check` et `ruff format --check`.

### 4. Vérification

```sh
nabz-kws classify kws-v2.onnx kws-v2.json enregistrement.wav…
nabz-kws bench kws-v2.onnx            # sur le lapin : temps et mémoire
```

## Ajouter des voix

Les voix réelles aident beaucoup plus que des voix de synthèse de plus.

1. Enregistrer chaque mot-clé plusieurs fois (5 à 10 prises, à des distances et tons variés),
   et quelques phrases quelconques pour `autre`. N'importe quel format wav ou mp3 et n'importe
   quelle fréquence (rééchantillonné à 16 kHz), mono ou stéréo (les canaux sont moyennés). Sur le
   lapin, garder seulement le canal droit (par exemple `sox prise.wav droite.wav remix 2`).
2. Les ranger dans `~/dev/kws-donnees/<classe>/` sous le nom `<prénom>-<n>.wav` : le prénom est
   la voix (sans `-` dedans).
3. Refaire le jeu (étape 2) et l'entraînement (étape 3). Les voix de test étant tirées au hasard,
   une de ces voix peut tomber dans le test : la précision affichée la mesure alors.

## Installer sur le lapin

Les fichiers, depuis le serveur (voir aussi
[Déployer à la main](../../docs/dev/deployer-a-la-main.md#déployer)) :

| Sur le serveur | Sur le lapin |
|---|---|
| `target/arm-unknown-linux-musleabihf/release/nabz-kws` | `/opt/nabz/bin/nabz-kws` (755) |
| `kws/modele/kws-v1.onnx` | `/opt/nabz/share/kws/kws.onnx` (644) |
| `kws/modele/kws-v1.json` | `/opt/nabz/share/kws/kws.json` (644) |

```sh
install -d /opt/nabz/share/kws
install -m 755 nabz-kws /opt/nabz/bin/nabz-kws
install -m 644 kws-v1.onnx /opt/nabz/share/kws/kws.onnx
install -m 644 kws-v1.json /opt/nabz/share/kws/kws.json
/opt/nabz/bin/nabz-kws listen < /dev/null    # doit écrire une ligne JSON
systemctl restart nabd-rs                     # les fichiers sont cherchés au démarrage
```

Les sons `asr/listen.mp3`, `asr/acquired.mp3` et `asr/failed/*.mp3` sont ceux de pynab
(`/opt/nabz/donnees/nabd/sounds/`), déjà sur le lapin. Pour changer de modèle, remplacer
`kws.onnx` et `kws.json` ensemble (les classes doivent correspondre aux sorties) : nabz-kws les
relit à chaque écoute, sans redémarrer nabd-rs. Le redémarrage n'est utile qu'à la première
installation : nabd-rs ne cherche les fichiers qu'à son démarrage, et sans eux laisse l'appui
long aux services.
