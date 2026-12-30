[English](en/commandes-vocales.md) · **Français**

# Les commandes vocales

On maintient le bouton du lapin, on dit un mot-clé, et le lapin agit : il donne l'heure, la
météo, lance la radio… La reconnaissance se fait sur le lapin lui-même, sans Internet, et rien
de ce qui est dit n'est gardé.

[Retour au sommaire](README.md)

## Ce qui change par rapport à pynab

pynab reconnaissait des phrases libres (Kaldi et Snips), au prix d'environ 150 Mo de mémoire,
qui finissaient dans le swap du Pi Zero. nabz reconnaît une **liste fermée de mots-clés** avec un
petit réseau de neurones : le programme de reconnaissance (`nabz-kws`) n'est chargé que le temps
d'une écoute, et prend 10 Mo au plus pendant quelques secondes.

En échange, il faut dire l'un des mots de la liste ci-dessous, pas une phrase quelconque.

## Comment faire

1. Le lapin doit être **au repos** : réveillé, et ne rien jouer.
2. **Maintenez le bouton** sur sa tête. Au bout de 2 secondes, le lapin joue un signal sonore et
   son nez devient violet : il écoute.
3. **Dites le mot-clé**, d'une voix normale, à une trentaine de centimètres.
4. **Relâchez le bouton.** L'écoute dure au moins 3 secondes, même si le bouton est relâché tout
   de suite, et au plus 5 secondes, même s'il reste enfoncé.
5. Le lapin joue un second son pendant qu'il reconnaît le mot (quelques secondes au plus), puis
   agit.

## Les mots reconnus

| On dit | Le lapin |
|---|---|
| « dis-moi », « dis-moi lapin » | répond comme le Gourou. |
| « dodo », « au dodo ! » | s'endort. |
| « quelle heure », « quelle heure est-il ? » | donne l'heure, comme à chaque heure : l'heure seulement, ou avec une petite phrase (carte Horloge de la page Lapin). |
| « météo », « la météo » | donne la météo du jour. |
| « météo demain », « la météo de demain » | donne la météo de demain. |
| « pollution », « la pollution » | donne la qualité de l'air. |
| « radio », « la radio » | lance la radio (nouveau, absent de pynab). |
| « surprise », « surprise ! » | joue une surprise. |
| « taï-chi », « le taï-chi » | fait son tai chi. |

Les services concernés doivent être réglés dans l'interface web : un lieu pour la météo (la
qualité de l'air prend la station la plus proche de ce lieu)… La commande « radio » joue la
première radio de la liste, la première favorite s'il y en a une (voir [Radios](radios.md)) ;
sans radio, le lapin joue le son d'échec.

## Quand le lapin ne comprend pas

Si le lapin n'a pas reconnu de mot-clé, il joue un son d'échec puis revient au repos, sans rien
faire d'autre. C'est le cas :

- d'un mot hors de la liste, ou d'une phrase quelconque ;
- du silence, ou d'un bruit de fond seul ;
- d'un mot reconnu avec trop peu de certitude (sous le seuil, voir plus bas).

Le modèle a appris des mots proches des mots-clés pour mieux les écarter (« métro », « rodéo »,
« radis », « dodu », « surpris », « taxi », « c'est l'heure »…).

Si les mots sont souvent mal compris, réglez le micro : voir [Micro](micro.md). Parler plus près
du lapin aide aussi : il est bruyant.

## Le seuil

Pour chaque écoute, la reconnaissance donne le mot le plus probable et sa probabilité, entre 0
et 1. En dessous du **seuil**, 0,6 par défaut, le lapin considère qu'il n'a pas compris.

Un administrateur peut le changer par la variable `NABD_KWS_THRESHOLD` du service `nabd-rs`,
en root sur le lapin :

```sh
systemctl edit nabd-rs
# ajouter les deux lignes :
# [Service]
# Environment=NABD_KWS_THRESHOLD=0.7
systemctl restart nabd-rs
```

Un seuil plus haut fait moins d'erreurs mais comprend moins souvent ; un seuil plus bas
l'inverse. Le journal donne, pour chaque écoute, le mot entendu et sa probabilité :
`journalctl -u nabd-rs | grep "voice command"`.

## Le modèle

Le modèle est dans le dépôt (`nabz-rs/kws/modele/`) et dans chaque version depuis la 1.11 :
la mise à jour l'installe dans `/opt/nabz/share/kws/` (`kws.onnx` et `kws.json`). Il a été
entraîné uniquement sur des voix de synthèse (58 voix), rejouées puis réenregistrées par le
micro d'un Nabaztag, avec des sons du lapin comme bruits de fond. À cause de ces voix, il est
sous licence CC BY-NC 4.0, qui interdit l'usage commercial : voir
[sa licence](../nabz-rs/kws/modele/LICENCE-MODELE.md). Le reste du dépôt reste sous GPL 3.

Sans modèle, les commandes vocales sont simplement désactivées : l'appui long revient aux
services (voir plus bas), et tout le reste fonctionne. Une mise à jour qui ne livre pas de
modèle garde celui qui est installé.

On peut entraîner son propre modèle, par exemple avec les voix de la maison, qui aident
beaucoup plus que des voix de synthèse de plus : voir
[nabz-rs/kws/README.md](../nabz-rs/kws/README.md), « Entraîner un modèle » et « Ajouter des
voix ».

## Sans les commandes vocales

Les commandes vocales sont facultatives. Si le programme `nabz-kws` ou le modèle manque, le
lapin fonctionne normalement, et l'appui long sur le bouton reste transmis aux services comme
avec pynab.

## Vie privée

- La reconnaissance se fait entièrement sur le lapin : rien ne part sur Internet.
- Rien de l'enregistrement n'est gardé, ni sur disque ni en mémoire après l'écoute.
- Le lapin n'écoute que pendant l'appui sur le bouton (et le court délai minimal de 3 secondes).
