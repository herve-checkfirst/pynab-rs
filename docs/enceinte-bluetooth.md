[English](en/enceinte-bluetooth.md) · **Français**

# L'enceinte Bluetooth

Un téléphone appairé avec le lapin joue sa musique par lui, comme par une enceinte Bluetooth. Les
alertes et le réveil attendent la fin de la musique ; l'heure du coucher l'arrête. L'enceinte est
**éteinte par défaut** : on l'allume dans la page **Services** de l'interface web.

[Retour au sommaire](README.md)

## Avant de commencer

- Le Bluetooth du lapin doit être préparé, comme pour
  [l'accueil au retour à la maison](accueil.md#préparer-le-bluetooth-une-fois) : c'est déjà fait
  sur un lapin installé depuis l'image de nabz.
- Le système du lapin doit être Raspbian 13 (Trixie), celui de l'image de nabz : Raspbian 11 n'a
  pas BlueALSA, le programme qui reçoit la musique.
- La première fois, le lapin doit être connecté à Internet : il installe BlueALSA (quelques Mo).

## Allumer l'enceinte

Dans l'interface web, page **Services**, rubrique **Maison**, ligne **Enceinte Bluetooth** :
cliquez sur **Allumer**. La ligne dit « Allumage… » le temps qu'il faut (quelques minutes la
première fois), puis montre l'enceinte allumée. Elle reste allumée après un redémarrage du lapin.

Si elle ne s'allume pas, la ligne dit pourquoi :

| Ce que dit la ligne | Que faire |
|---|---|
| Le Bluetooth n'est pas installé sur ce lapin. | Le préparer une fois (voir [Préparer le Bluetooth](accueil.md#préparer-le-bluetooth-une-fois)), puis réessayer. |
| Le Bluetooth du lapin ne répond pas. | Redémarrer le lapin (page Système), puis réessayer. |
| Le système de ce lapin est trop ancien pour l'enceinte. | Passer le lapin à Raspbian 13 (voir [Installation](installation.md)). |
| Le lapin n'a pas pu installer ce qu'il faut à l'enceinte. | Vérifier que le lapin est connecté à Internet, puis réessayer. |
| L'enceinte ne démarre pas. | Redémarrer le lapin, puis réessayer ; sinon, le journal : `journalctl -u nabz-enceinte-bluetoothd -u nabz-enceinte-bluealsa`. |

## Appairer un téléphone

1. Dans la ligne **Enceinte Bluetooth**, cliquez sur **Appairer un téléphone**. Le lapin devient
   visible pendant 2 minutes ; la LED du bas du lapin est bleue pendant ce temps. Gardez le
   téléphone en main.
2. Sur le téléphone, ouvrez les réglages Bluetooth et choisissez le lapin, sous son nom : celui de
   la ligne **Messages** (le nom du lapin), ou « Nabaztag » s'il n'en a pas.
3. Le lapin joue un son : le téléphone est appairé. La fenêtre se referme, et le téléphone
   apparaît dans la liste **Téléphones appairés**.

Le premier téléphone qui s'appaire est gardé ; un autre doit attendre une nouvelle fenêtre. Le
lapin garde **4 téléphones** au plus : pour en appairer un cinquième, oubliez-en un d'abord.
Aucun code n'est demandé (pas d'écran ni de clavier sur le lapin) : c'est pour cela que la
fenêtre est courte.

## Écouter

Lancez une musique sur le téléphone : elle sort par le lapin, avec la chorégraphie d'une radio.
Le volume du téléphone et celui du lapin s'appliquent tous les deux.

- **Arrêter** : un appui sur la tête du lapin, ou **Arrêter** dans la page Lapin ; la musique se
  met aussi en pause sur le téléphone.
- **Pause** sur le téléphone : le lapin redevient libre au bout de quelques secondes.
- **Deux téléphones** : le premier qui joue garde le lapin jusqu'à sa pause ; l'autre joue sur son
  propre haut-parleur.
- **Une alerte, le réveil, un message** attendent la fin de la musique, comme pendant une radio.
- **L'heure du coucher** (ligne Horloge) arrête la musique, puis le lapin s'endort.
- **Dormir** (page Lapin, Telegram, la voix…) arrête aussi la musique.
- **Pendant le sommeil**, relancer la musique sur le téléphone réveille le lapin le temps de la
  musique (pour une personne alitée, par exemple) ; il se rendort ensuite, si c'est encore
  l'heure de dormir.

## Oublier un téléphone

**Oublier**, à côté d'un téléphone, ouvre une fenêtre qui demande « Oublier ce téléphone ? » ;
**Oublier**, dans la fenêtre, efface son appairage. Pour le retrouver, il faudra l'appairer à
nouveau. Pensez aussi à oublier le lapin dans les réglages Bluetooth du téléphone.

## Éteindre l'enceinte

**Éteindre**, dans la ligne : éteinte, l'enceinte ne reçoit plus les téléphones, même après un
redémarrage. Les téléphones appairés restent dans la liste : rallumez l'enceinte pour les
retrouver.
BlueALSA reste installé.

## Vie privée et sécurité

- Le **nom que donne un téléphone** (souvent le nom de son propriétaire) est affiché dans la ligne
  seulement : nabz ne le garde pas et ne l'écrit dans aucun journal. Son **adresse** Bluetooth
  non plus : nabz ne l'écrit nulle part, et les démons Bluetooth de l'enceinte ne gardent dans
  le journal que leurs messages critiques.
- Enceinte allumée, le lapin est **joignable** en Bluetooth de tous ceux qui sont à portée, comme
  toute enceinte, mais **invisible** hors de la fenêtre d'appairage, et il refuse tout appairage
  hors d'elle. Après chaque fenêtre, nabz vérifie auprès de la puce que le lapin n'est plus
  visible.
- Seuls les services d'une enceinte sont offerts (lecture de musique et ses commandes) : ni
  téléphone mains libres, ni réseau, ni clavier.
- Un téléphone appairé peut jouer de la musique sur le lapin à toute heure : les heures calmes ne
  s'appliquent pas, c'est la personne qui lance la musique.

## Avec l'accueil au retour à la maison

L'enceinte et [l'accueil](accueil.md) partagent la puce Bluetooth : les deux marchent ensemble.
Enceinte allumée, le lapin reste joignable des téléphones appairés entre deux questions de
l'accueil ; un téléphone qui joue est vu à la maison.

## Limites

- Le Wi-Fi et le Bluetooth partagent une antenne : pendant la musique, le Wi-Fi est plus lent, et
  un gros téléchargement (mise à jour, podcast) peut faire hacher le son.
- Le son arrive avec un peu de retard : sensible avec une vidéo.
- Pas d'appel téléphonique sur le lapin : l'appel reste sur le téléphone.

La conception, l'essai et leurs mesures : [notes de conception](dev/enceinte-bluetooth.md).
