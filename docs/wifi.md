[English](en/wifi.md) · **Français**

# Le Wi-Fi

`nabz-wifi` gère le Wi-Fi du lapin, à la place de comitup, qu'utilisait pynab. Le principe ne
change pas : le lapin se connecte à un réseau qu'il connaît ; s'il n'en trouve aucun, il ouvre
son propre point d'accès Wi-Fi, auquel on se connecte avec un téléphone pour lui donner le bon
réseau. nabz-wifi est plus léger (comitup occupait 18 Mo de mémoire en permanence) et plus
prudent avec les réseaux déjà enregistrés.

Un lapin installé depuis l'image de carte SD a nabz-wifi dès le premier démarrage : il ouvre son
point d'accès tant qu'il ne connaît aucun réseau (voir
[Installation](installation.md#pas-à-pas)). Ne passez pas par `dietpi-config` (Network
Options) : il rendrait le Wi-Fi à DietPi, et nabz-wifi ne pourrait plus rien.

[Retour au sommaire](README.md)

## Ce que fait le lapin

1. **Connecté** : il surveille la connexion.
2. **Connexion perdue, ou au démarrage** : il laisse 30 secondes au système pour se reconnecter
   tout seul, puis essaie les réseaux qu'il connaît et qui sont en vue, le plus récemment
   utilisé d'abord, 45 secondes au plus chacun.
3. **Rien ne marche** : il ouvre son point d'accès, nommé `Nabaztag-<nnn>` (par exemple
   `Nabaztag-123`), et un **portail** pour choisir le réseau.
4. **En point d'accès**, il réessaie de temps en temps ses réseaux connus (au bout de
   5 minutes si personne n'utilise le portail, au plus tard au bout de 15 minutes) : après une
   coupure de courant, la box revient souvent après le lapin. Pendant un réessai, le point
   d'accès disparaît une minute environ.

### La couleur du nez

| Nez | Signification |
|---|---|
| Rouge | Point d'accès ouvert : le lapin attend qu'on lui donne un réseau. |
| Orange | Le lapin essaie de se connecter. |
| Vert | Connecté. |

Pendant la première installation (image), deux signes de plus, avec un petit son toutes les
30 secondes : nez **orange**, le réseau choisi n'a pas Internet (le point d'accès revient,
choisissez-en un autre) ; nez **rouge**, l'installation n'a pas pu se faire (regravez la
carte).

## Donner un réseau au lapin

1. Attendez que le nez soit **rouge**.
2. Sur un téléphone, ouvrez les réglages Wi-Fi et rejoignez le réseau `Nabaztag-<nnn>`.
3. Le portail « Wi-Fi du lapin » s'ouvre tout seul. Sinon, ouvrez n'importe quelle adresse en
   `http://` dans le navigateur : elle mène au portail.
4. Dans « Réseaux visibles », cochez votre réseau (par exemple `Freebox-XXXX`), tapez son « Mot
   de passe », puis **Connecter**. Pour un réseau caché, tapez son nom dans « Réseau caché (nom à
   saisir) ». **Actualiser la liste** relance la recherche des réseaux.
5. La page affiche « Le lapin essaie de se connecter à … ». Reconnectez le téléphone à votre
   réseau habituel.
6. **Nez vert** : c'est gagné. L'interface du lapin est à l'adresse que donnait le portail,
   `http://nabaztag.local/` ; avec plusieurs lapins à la maison, chacun garde aussi son nom à
   lui, `http://nabaztag-<nnn>.local/` (voir [L'adresse du
   lapin](interface-web.md#ladresse-du-lapin)).
7. **Échec** (mot de passe refusé, réseau introuvable, réseau sans Internet pendant la
   première installation) : le point d'accès revient au bout d'une minute environ (trois pour
   un réseau sans Internet). Reconnectez le téléphone à `Nabaztag-<nnn>` : le portail dit
   pourquoi.

Le mot de passe d'un réseau Wi-Fi fait de 8 à 63 caractères ASCII imprimables (pas d'accents),
ou 64 chiffres hexadécimaux.

## Un réseau connu, un nouveau mot de passe

Si vous choisissez sur le portail un réseau que le lapin connaît déjà (par exemple après un
changement du mot de passe de la box), nabz-wifi **met à jour la fiche de ce réseau** au lieu
d'en créer une seconde : nouveau mot de passe, le reste gardé.

Le changement n'est enregistré qu'une fois la connexion réussie. En cas d'échec, la fiche est
remise telle qu'elle était, ancien mot de passe compris : un mot de passe mal tapé sur le portail
ne peut pas abîmer une connexion qui marchait.

## Confier le lapin à quelqu'un d'autre

Vous avez installé le lapin chez vous pour l'offrir ou le prêter : il connaît vos réseaux Wi-Fi
et leurs mots de passe. Avant de le donner, faites-les-lui oublier.

1. Page **Système**, partie « Alimentation », **Confier ce lapin…**. La page donne le nom du
   point d'accès que le lapin ouvrira chez son nouveau propriétaire (par exemple
   `Nabaztag-664`) : notez-le pour lui.
2. **Oublier et éteindre**. Le lapin oublie tous ses réseaux Wi-Fi et leurs mots de passe, puis
   s'éteint : ses lumières deviennent magenta, ses oreilles se baissent, puis tout s'éteint.
   Attendez encore 10 secondes, puis débranchez-le. La page ne répond plus : c'est normal.
3. Chez son nouveau propriétaire, le lapin ne connaît plus aucun réseau : une minute environ
   après le branchement, son nez devient **rouge** et son point d'accès s'ouvre. Suivez [Donner
   un réseau au lapin](#donner-un-réseau-au-lapin).

Pour le remettre sur votre Wi-Fi, il faut le régler à nouveau, comme au premier jour.

Seuls le Wi-Fi et la réponse à « Compter ce lapin ? » sont oubliés : le lapin demandera à son
nouveau propriétaire s'il peut être compté parmi les lapins nabz ([Ce que le lapin
envoie](envois.md)). Un câble Ethernet reste utilisable, et le reste ne change pas (vos
services, votre ville, vos comptes reliés comme Mastodon ou Telegram, vos messages programmés,
le mot de passe de l'interface). Retirez d'abord ce que vous ne voulez pas lui laisser. Donnez au
nouveau propriétaire le mot de passe de l'interface s'il y en a un, et celui du point d'accès si
vous en avez mis un (`ap_password`, ci-dessous).

Les réseaux oubliés sont ceux de NetworkManager et, s'ils existent, ceux d'anciens fichiers que
nabz ne lit pas mais qui gardent les mots de passe en clair sur la carte :

- `/etc/wpa_supplicant/wpa_supplicant.conf` et `wpa_supplicant-wlan0.conf` (un lapin installé
  autrefois avec pynab sur Raspberry Pi OS) : leurs blocs `network` sont retirés, le reste est
  gardé ;
- `dietpi-wifi.txt` de la carte (`/boot`, ou `/var/lib/dietpi/dietpi-wifi.db` si DietPi l'a déjà
  déplacé) : les noms de réseaux et les mots de passe sont vidés, le reste est gardé.

La page refuse tout de suite, et le dit, pendant une mise à jour, une mise à jour du système,
une restauration ou une sauvegarde, et tant que le lapin n'a pas fini son installation : rien
n'est oublié. Si une mise à jour, une restauration ou une sauvegarde a été lancée autrement (en
SSH, par exemple), la page ne la voit pas : c'est le lapin qui refuse alors, rien n'est oublié et
il reste allumé.

Le lapin reste allumé aussi quand quelque chose échoue en route. Il lit d'abord tous les
fichiers : un fichier illisible arrête tout, rien n'est oublié. Si un réseau de NetworkManager
ne peut pas être oublié, les fichiers ne sont pas touchés. Si c'est un fichier qui ne peut pas
être réécrit, les réseaux de NetworkManager sont déjà oubliés : le lapin ouvre alors son point
d'accès ; redonnez-lui votre réseau, puis recommencez. Le détail est dans le journal :

```sh
journalctl -u nabweb-hand-over
```

## Sécurité du point d'accès

Le point d'accès est **sans mot de passe**, comme avec comitup : c'est ce qui permet de
configurer un lapin neuf avec n'importe quel téléphone. Deux conséquences :

- le mot de passe Wi-Fi tapé sur le portail passe en clair par radio : quelqu'un à portée, à ce
  moment-là, pourrait le lire ;
- quelqu'un à portée pourrait, en privant le lapin de sa box, lui faire rejoindre son propre
  réseau ;
- quelqu'un connecté au point d'accès peut joindre le lapin. C'est pourquoi SSH est **coupé**
  dans l'image : il ne s'allume que si vous l'activez (page Système, « Accès avancé (SSH) »),
  après avoir choisi un mot de passe (sinon, c'est celui de l'image de DietPi, connu de tous).

La parade : un mot de passe pour le point d'accès. En root sur le lapin, dans
`/etc/nabz-wifi.conf`, décommentez la ligne `ap_password` et donnez-lui un mot de passe (de 8 à
63 caractères ASCII), puis redémarrez le service :

```text
ap_password: unMotDePasseSolide
```

```sh
systemctl restart nabz-wifi
```

Notez ce mot de passe sous le lapin : sans lui, plus de portail.

Le nom du point d'accès se règle de même, avec `ap_name` (par défaut `Nabaztag-<nnn>`, où
`<nnn>` prend les premiers chiffres de l'identifiant du lapin). Voir le modèle commenté
[nabz-wifi.conf](../nabz-rs/nabz-wifi/nabz-wifi.conf).

## Installation et passage depuis comitup

- **Lapin neuf** installé par `install.sh` : nabz-wifi est en place d'emblée, sans comitup.
- **Lapin mis à jour** par la section Mise à jour de la page Système : chaque version contient nabz-wifi, mais la mise
  à jour ne passe **jamais** d'elle-même de comitup à nabz-wifi. Elle pose les fichiers ; si
  nabz-wifi est déjà activé, elle le met à jour et le redémarre sans couper le Wi-Fi.
- **Passer de comitup à nabz-wifi**, le lapin **connecté** au Wi-Fi (la commande refuse
  sinon), en root :

  ```sh
  /opt/nabz/share/nabz-wifi/bascule.sh activer
  ```

  comitup est désactivé, pas désinstallé. Le retour à comitup se fait en une commande :

  ```sh
  /opt/nabz/share/nabz-wifi/bascule.sh retour
  ```

Avant la bascule, lisez le [Dépannage](#dépannage) et gardez à portée de main un ordinateur sous
Linux qui lit les cartes SD : si le Wi-Fi se passe mal, le lapin devient injoignable.

## Dépannage

**Le lapin est injoignable.** Regardez la couleur du nez, **3 minutes au moins après
l'allumage** (démarrage, 30 secondes d'attente, recherche, 45 secondes par réseau connu essayé).

- **Rouge** : le point d'accès est ouvert. Donnez-lui un réseau, comme plus haut. Si le point
  d'accès disparaît, c'est un réessai : attendez une minute qu'il revienne.
- **Orange** : il essaie ses réseaux connus. Attendez 2 minutes : vert, ou rouge.
- **Vert, mais injoignable** : il est connecté. Cherchez son adresse IP dans la liste des
  appareils de la box, essayez `http://nabaztag.local/`, ou débranchez-le et rebranchez-le.
- **Rien ne marche** : par la carte SD, depuis un ordinateur sous Linux, on peut revenir à
  comitup ou écrire une connexion Wi-Fi à la main. La marche à suivre est dans
  [nabz-rs/nabz-wifi/README.md](../nabz-rs/nabz-wifi/README.md), « Dépannage ».

Avec un clavier et un écran branchés sur le lapin :

```sh
nmcli device wifi connect Freebox-XXXX password MotDePasse
```

Le journal : `journalctl -u nabz-wifi -b`. La commande `/opt/nabz/bin/nabz-wifi check` affiche la
configuration, l'état du Wi-Fi, les connexions connues et les réseaux visibles, sans rien
changer.

## Différences avec comitup

- Seuls les réseaux connus **en vue** sont essayés : sans la box, le point d'accès s'ouvre plus
  vite.
- Un réseau connu donné sur le portail met à jour sa fiche au lieu d'en créer une seconde.
- Le point d'accès n'est jamais enregistré sur la carte SD.
- Le lapin est joignable sous son nom d'hôte, `nabaztag-<nnn>.local` (`nabaztag.local` pour un
  lapin installé sans l'image), et depuis la 1.9.1 aussi sous `nabaztag.local`, tant qu'aucun
  autre lapin du réseau ne l'a pris.

Le reste (configuration, durcissement du service, tests) est dans
[nabz-rs/nabz-wifi/README.md](../nabz-rs/nabz-wifi/README.md).
