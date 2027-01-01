[English](en/interface-web.md) · **Français**

# L'interface web

L'interface web sert à régler le lapin depuis un navigateur : son état, ses horaires et sa
voix, ses services, ses tags NFC, ses chorégraphies, ses connexions, son système. Elle reprend
les réglages de pynab, réécrits en Rust (`nabweb-rs`), avec quelques nouveautés : un mot de
passe, la page Micro, la page Chorégraphies, et les réglages des nouveaux services.

Depuis nabz 1.4, l'interface a sa propre feuille de style, sans bibliothèque (plus de
Bootstrap ni de jQuery) : un panneau d'appareil,
des réglages en lignes fines, un seul accent orange pour les actions. Elle s'affiche aussi bien
sur un téléphone que sur un ordinateur, et ne charge rien d'Internet (ses polices, Overpass et
Overpass Mono, sont servies par le lapin).

[Retour au sommaire](README.md)

## S'y rendre

Depuis un ordinateur ou un téléphone sur le même réseau que le lapin, ouvrez
**`http://nabaztag.local/`**, ou son adresse IP, que la box indique dans la liste des appareils.

### L'adresse du lapin

Chaque lapin a son nom à lui sur le réseau, `nabaztag-<nnn>` (les trois chiffres de son point
d'accès Wi-Fi, `Nabaztag-<nnn>`) : `http://nabaztag-123.local/`. Depuis la 1.9.1, il répond
aussi à `http://nabaztag.local/`, plus facile à retenir : avec un seul lapin à la maison, c'est
toujours lui. Avec plusieurs, le premier allumé garde `nabaztag.local` ; les autres s'ouvrent
par leur nom à lui (le portail Wi-Fi le donne, et le bot Telegram aussi, commande `/etat`). Si
le premier s'éteint, un autre prend `nabaztag.local` en quelques minutes.

L'interface s'ouvre à ces adresses, et aussi au nom que la box donne au lapin (par exemple
`nabaztag-123.home` ou `nabaztag-123.lan`). À une autre, elle répond « Adresse inconnue : ouvrez
l'interface au nom du lapin (qui finit par .local) ou à son adresse IP. » Cela empêche une page
d'un autre site de se faire passer pour le lapin.

### Derrière un proxy

Pour ouvrir l'interface sous un autre nom, par exemple `lapin.maison` servi par votre propre
nginx, le proxy doit présenter le lapin sous son adresse IP, et traduire l'origine des pages
vers cette adresse. Sans la première ligne, le lapin répond « Adresse inconnue » ; sans la
seconde, les boutons qui changent quelque chose (Éteindre, Enregistrer…) répondent « La requête
ne vient pas d'une page du lapin. » Avec un lapin en `192.0.2.20` :

```nginx
# Dans le bloc http : l'origine de lapin.maison, et elle seule, traduite.
map $http_origin $lapin_origine {
  "http://lapin.maison" "http://192.0.2.20";
  default $http_origin;
}

server {
  listen 80;
  server_name lapin.maison;
  location / {
    proxy_pass http://192.0.2.20;
    proxy_http_version 1.1;
    proxy_set_header Host 192.0.2.20;
    proxy_set_header Origin $lapin_origine;
    proxy_read_timeout 20m;  # une sauvegarde peut être longue à télécharger
  }
}
```

Ne remplacez pas l'origine par une valeur fixe : une page d'un autre site passerait alors la
vérification. Réservez aussi l'adresse du lapin dans la box, pour qu'elle ne change pas.

nabblockly a son propre port, 8080 : le lien « Ouvrir nabblockly » garde le nom de la page et
ajoute `:8080`. Derrière un proxy, relayez aussi ce port (même nom, port 8080, vers le port 8080
du lapin), ou ouvrez nabblockly par le nom du lapin (`http://nabaztag.local:8080/`).

L'interface démarre à la première requête et s'arrête d'elle-même après 15 minutes sans
visite, pour libérer la mémoire : la première page peut mettre un instant à s'afficher.

## Le mot de passe

Facultatif, comme sous pynab : sans mot de passe, l'interface est ouverte à tout appareil de
votre réseau, sans page de connexion.

### Protéger l'interface

Page **Système**, section **Accès**, ligne **Mot de passe de l'interface** : tapez
deux fois le mot de passe (8 à 1024 caractères), puis **Choisir ce mot de passe**. La page de
connexion s'ouvre ensuite. Notez-le : sans lui, il faudra une manipulation technique pour
retrouver l'accès (voir « Mot de passe oublié »). En SSH, `/opt/nabz/bin/nabweb-rs password`
fait la même chose. Un lapin qui avait déjà un mot de passe le garde.

### Se connecter

La page « Connexion » demande le mot de passe. Une fois connecté, le navigateur le reste
30 jours. Après un mot de passe faux, la réponse attend une seconde, ce qui freine les essais
au hasard. Le bouton « Déconnexion » est en haut à droite.

### Changer le mot de passe

Page **Système**, section **Accès**, ligne **Mot de passe de l'interface** :

1. « Mot de passe actuel » : le mot de passe en usage ;
2. « Nouveau mot de passe » et « Confirmez le nouveau mot de passe » : deux fois le nouveau ;
3. **Changer le mot de passe**.

Les refus s'affichent sous le formulaire : « Le mot de passe actuel est faux. », « Le nouveau mot de
passe et sa confirmation diffèrent. », ou un mot de passe trop court ou trop long. Le
changement ferme toutes les sessions ouvertes, sur tous les appareils : la page de connexion
s'ouvre avec le message « Le mot de passe a été changé : connectez-vous avec le nouveau. »

### Retirer le mot de passe

Même ligne : le mot de passe actuel, puis **Retirer le mot de passe**. L'interface est de
nouveau ouverte.

### Mot de passe oublié

Il faut un accès SSH au lapin, activé avant l'oubli (voir [Accès avancé (SSH)](#accès-avancé-ssh)).
Connectez-vous en SSH, puis lancez en root la commande du premier mot de passe,
`/opt/nabz/bin/nabweb-rs password` : elle remplace l'ancien. Sans accès SSH, il ne reste qu'à
réinstaller le lapin depuis l'image.

## Le cadre

En haut, le nom du lapin sur le réseau, le choix du **thème** et **Déconnexion**. Le thème : **Comme
l'appareil** (clair ou sombre selon le réglage de l'ordinateur ou du téléphone, par défaut),
**Clair**, **Sombre**, **Psyché** (l'habillage années 70 de nabz, avec son décor), **Aqua** (voir
[plus bas](#le-thème-aqua)) ou **VT323** (du nom de sa police à pixels : un écran à phosphore ambre
des années 80 avec la mise en page d'un Minitel ; texte ambre sur fond noir, verre bombé et lignes
de balayage, titres en double hauteur avec un curseur, boutons en touches de clavier). Le choix est
gardé par le navigateur ; `#nabz=psyche`, `#nabz=aqua` ou `#nabz=vt323` à la fin de l'adresse
l'impose pour une visite.

Les polices sont servies par le lapin, sous licence SIL Open Font License 1.1 (le texte de
chaque licence est à côté d'elles, dans `nabweb-rs/static/nabweb/nabz/polices/`) : Overpass et
Overpass Mono (The Overpass Project Authors, Red Hat), pour tous les thèmes ; DynaPuff
(Toshi Omagari et Jennifer Daniel) et DM Sans (Colophon Foundry), pour Psyché ; VT323 (Peter
Hull), pour VT323, réduite aux lettres latines (20 Ko).

Les couleurs du thème VT323 et leur contraste (WCAG 2.2 AA : 4,5 pour un texte, 3 pour un bord
ou l'anneau du focus). La dernière colonne donne le pire cas sous le verre : une ligne de
balayage (12 % plus sombre), le bord haut ou bas de l'écran (7 % plus sombre au plus) et le
reflet du haut (4,5 % plus clair), ensemble. Les coins et les côtés, nettement plus sombres,
restent dans la marge de la page, où il n'y a pas de texte ; aucun liseré n'est tracé au bord
du verre, sous lequel le texte défile.

| Couleur | Rôle | Sur le noir `#000000` | Sur les cases `#140b04` | Au pire sous le verre |
|---|---|---|---|---|
| `#ff8c33` | le texte, les cadres, le fond des boutons principaux | 9,05 | 8,39 | 5,57 |
| `#ffb877` | les titres | 12,37 | — | 8,02 |
| `#e8883d` | les textes secondaires | 8,02 | 7,43 | 5,02 |
| `#ffd08a` | ce qui va bien | 14,64 | 13,56 | 8,59 |
| `#ffa64d` | ce qui est à vérifier | 10,81 | 10,02 | 6,54 |
| `#ff6a45` | ce qui a échoué | 7,40 | 6,86 | 4,65 |
| `#b8621f` | le bord des champs et des interrupteurs | 4,80 | 4,45 | 3,24 |
| `#ffd9b3` | l'anneau du focus | 15,83 | — | 10,01 |
| `#000000` | le texte des boutons principaux et des pastilles, sur `#ff8c33` | 9,05 | — | 7,60 |

Une ligne survolée ou choisie a le fond `#261404` : le texte `#ff8c33` y garde 7,64 (5,04 au
pire), le texte secondaire 6,77 (4,54 au pire).

Un état ne se dit pas qu'avec une nuance d'ambre : il se dit aussi par son mot, comme dans tous
les thèmes, et par une forme (le voyant de l'état : un disque plein éveillé, un anneau endormi,
un losange inconnu) ou un trait (les messages : plein, tirets, pointillés, double pour un
échec). Le dessin du lapin est ambre comme le reste de l'écran, mais ses LED et les couleurs
choisies gardent leurs vraies couleurs. Avec « réduire les animations », rien ne bouge : ni
l'allumage de l'écran, ni le curseur (qui ne clignote de toute façon que quatre secondes). Avec
« augmenter le contraste », le halo et les lignes de balayage disparaissent. En couleurs
forcées, le verre et les lignes de balayage disparaissent aussi. Le signe de la touche Entrée,
`[<-']`, après le nom du bouton principal, n'est montré qu'avec une souris.

### Le thème Aqua

Inspiré de la couleur Pantone de l'année 2027, PANTONE 14-4812 Aqua Splash, dans une ambiance
méditerranéenne : blanc chaulé, turquoise, terracotta, sable. Il ne change que les couleurs : les
polices, les mots qui disent les états, les couleurs des LED et le dessin du lapin restent ceux des
autres thèmes, comme le respect des couleurs forcées et de « réduire les animations ». Il a une
version jour et une version nuit, qui suivent le réglage clair ou sombre de l'appareil. Le jour :
un fond blanc chaulé, une encre bleu de mer presque noire, l'aqua en aplats (la page en cours du
menu, le cadre d'état du lapin, la bande sous les titres, les interrupteurs allumés, les lignes
choisies), les boutons pleins en terracotta, le sable pour les pastilles, les boutons survolés et
le week-end. La nuit : un bleu nuit profond, un texte clair un peu aqua, l'aqua pour les boutons,
les interrupteurs allumés et la bande sous les titres, le terracotta pour les pastilles, les
boutons survolés et les lignes choisies.

Chaque paire est calculée selon WCAG 2.2 : au moins 4.5:1 pour un texte, 3:1 pour un bord de
champ, un trait fort et l'anneau de focus. La bande aqua sous les titres est décorative : le
titre suffit.

| Paire | Jour | Nuit |
|---|---|---|
| Texte (`--ink`) sur le fond, la surface, une ligne choisie, le cadre d'état, le sable ou le terracotta | #0a2530 : 14.4, 15.7, 8.9, 8.9, 10.1 | #e4f3f3 : 15.7, 13.8, 11.6, 13.8 (pastilles : texte foncé, ci-dessous) |
| Texte secondaire (`--ink-2`), mêmes fonds (sauf pastilles) | #304a54 : 8.5, 9.3, 5.3, 5.3 | #aaabc4 : 7.9, 7.0, 5.9, 7.0 |
| Bon (`--ok`), mêmes fonds | #1d5a40 : 7.3, 8.0, 4.5, 4.5 | #6fcfa6 : 9.5, 8.3, 7.0, 8.3 |
| Attention (`--warn`), mêmes fonds ; `--action-ink` dessus | #604600 : 8.0, 8.7, 5.0, 5.0 ; 8.9 | #e0b84a : 9.5, 8.3, 7.0, 8.3 ; 9.5 |
| Problème (`--bad`), mêmes fonds ; `--action-ink` dessus | #99113a : 7.6, 8.3, 4.7, 4.7 ; 8.4 | #f2779a : 6.7, 5.9, 5.0, 5.9 ; 6.7 |
| Action et anneau de focus (`--action`) sur le fond, la surface ; l'anneau sur l'aqua | #a84d27 : 5.1, 5.5 ; 3.1 | #86ced1 : 10.0, 8.8 ; 7.4 sur une ligne choisie |
| Texte d'un bouton plein (`--action-ink` sur `--action`) | #ffffff : 5.6 | #0b1828 : 10.0 |
| Pastilles, boutons survolés : texte sur leur fond | #0a2530 sur #dfcbb2 : 10.1 | #0b1828 sur #e08a5f : 6.8 |
| Page en cours du menu : texte sur son fond ; son liseré d'encre contre le fond de la page | #0a2530 sur #86ced1 : 8.9 ; 14.4 | #0b1828 sur #e4f3f3 : 15.7 (comme les autres thèmes) |
| Interrupteur allumé : son bord contre le fond ; son bouton sur l'aqua ; éteint, bord (`--control-line`) | #0a2530 : 14.4 ; #0a2530 : 8.9 ; 3.8 | aqua contre le fond : 10.0 ; #0b1828 : 10.0 ; 4.7 |
| Bord des champs (`--control-line`) sur le fond, la surface | #857a6b : 3.8, 4.1 | #76849b : 4.7, 4.1 |
| Trait fort (`--line-strong`) sur le fond | #0a2530 : 14.4 | #e4f3f3 : 15.7 |

Fonds : jour #f7f3ec (blanc chaulé), surface #fffdf9, aqua #86ced1 (lignes choisies, cadre
d'état, page en cours, bande, interrupteurs), sable #dfcbb2 ; nuit #0b1828, surface #12243a,
lignes choisies #45291f (terracotta assombri), terracotta #e08a5f.

## Les pages

| Page (menu) | Adresse | Contenu |
|---|---|---|
| Lapin | `/` | Tant que la question n'a pas de réponse, un encadré en haut demande si ce lapin peut être compté parmi les lapins nabz (**Oui, compter ce lapin** ou **Non merci**, lien **En savoir plus**) ; une réponse le fait disparaître, voir [Ce que le lapin envoie](envois.md). Le lapin tel qu'il est : son dessin, qui suit le lapin en direct tant que la page est visible : la couleur de ses LED, qui pulsent comme sur le lapin, et le mouvement de ses oreilles (une oreille dont on ne connaît pas la position reste immobile ; avec « réduire les animations », les oreilles vont directement à leur place et les couleurs changent au plus une fois par seconde ; si la connexion au lapin est coupée, le dernier dessin reste, avec un message, le temps qu'elle revienne). Avec un lapin resté sur pynab, ou quand quatre pages suivent déjà le lapin, le dessin n'est pas suivi : il montre la position des oreilles et le battement de cœur choisi, et il est rafraîchi quand la page s'ouvre ou redevient visible, et après **Arrêter**, **Dormir** ou **Réveiller**. La page montre aussi son état, ses heures de réveil et de coucher du jour, le volume, qui est à la maison ; la température et l'humidité de la **pièce** (si la carte a un capteur) ; les actions rapides **Tai chi**, **Une humeur**, **Dire la météo** (tant qu'aucune ville n'est choisie, un lien **Choisir la ville** vers la ligne Météo de la page Services le remplace), **Dire la température** (si la carte a un capteur), puis **Dormir** ou **Réveiller** en dernier (endormi, le lapin éteint ses lumières). Pendant que le lapin joue quelque chose (une radio, un podcast…), **Arrêter** apparaît en tête : il fait comme un appui sur sa tête. Après une action, un message dit quoi regarder (« C'est parti : regardez le lapin danser. ») ; si le lapin dort, il dit de le réveiller d'abord, car le lapin ne fait rien pendant son sommeil. Tant que l'accueil au retour à la maison est éteint, un lien mène à son réglage. Puis l'**Horloge** (horaires, un par jour si besoin ; l'annonce des heures : l'heure seulement, comme le Nabaztag d'origine, ou l'heure avec une petite phrase au hasard, comme pynab, avec **Écouter** pour l'entendre tout de suite ; sons, fuseau), la **Pièce** (voir [plus bas](#la-pièce)), la **Voix** (langue, volume du haut-parleur, **basses et aigus**, écoute des sons du lapin) et la **Lumière** : la couleur du **battement de cœur**, la LED du bas qui pulse quand le lapin est au repos (violet par défaut, comme le premier Nabaztag et pynab ; cyan, comme le fork f-laurens d'où vient nabz, bleu, vert, rose, blanc, ou une autre couleur), enfin les **Gestes** (voir [plus bas](#les-gestes)). |
| Services | `/services/` | Ce que fait le lapin de lui-même, rangé par rubriques : **Maison** (accueil au retour à la maison, enceinte Bluetooth, anniversaires), **Infos** (météo, qualité de l'air, podcasts, radios, livres), **Jeux et surprises** (tai chi, humeurs, Gourou, Quel est ce morceau ?, [Cadavres exquis](cadavres.md), et les [applications](applications-tierces.md) livrées avec nabz : le Sudoku), **Messages** (messages vocaux, Telegram, Mastodon, [Garenne](garenne.md)). Une ligne par service : son nom, un résumé, son état (actif, arrêté, à vérifier) et, quand le service a un interrupteur marche/arrêt (Gourou, accueil au retour à la maison, Garenne, Quel est ce morceau ?, Cadavres exquis), l'interrupteur lui-même, visible sans ouvrir la ligne ; un clic ailleurs ouvre la ligne sur ses réglages. |
| Tags NFC | `/rfid/` | Lire et écrire les tags NFC, ou les faire retenir par le lapin (voir [Tags NFC](tags-nfc.md)). En bas, comment éteindre le lapin avec un tag. |
| Chorégraphies | `/choreographies/` | Composer une danse des LED et des oreilles, la voir sur le dessin du lapin et la jouer sur le lapin. |
| Connexions | `/connections/` | Les liens du lapin avec d'autres systèmes : **MQTT et Home Assistant**, **Automatisations**, **IFTTT**, **nabblockly**, les applications installées depuis une adresse, et **Installer depuis une adresse** (interdite par défaut). Le webhook se règle tag par tag, dans la page Tags NFC ; les radios ont leur ligne dans la page Services. |
| Système | `/system-info/` | La **mise à jour** (version installée, dernière publiée, **Mettre à jour**, journal de la dernière mise à jour), **Compter les lapins** (un interrupteur : le lapin envoie ou non son compte, une fois par jour ; « Pas encore répondu » tant que rien n'est choisi), l'**état** (nom, adresse sur le réseau de la maison, adresse internet, Wi-Fi, système, nabd, **Voix du lapin** : qui prépare ses voix, ou pourquoi pas encore, voir [Messages](messages.md#le-serveur-de-messages) ; l'adresse internet est celle de la box, demandée à un service STUN de Cloudflare à l'ouverture de la page et gardée 10 minutes (30 secondes si elle n'a pas été trouvée), affichée sans faire attendre la page, voir [Ce que le lapin envoie](envois.md)), le **matériel** (capteur de température : Oui ou Non ; la tension d'alimentation : OK, trop basse, ou le nombre de baisses de tension, en combien de temps, et depuis combien de temps date la dernière ; le compte repart à chaque redémarrage du lapin ou mise à jour ; tests des oreilles et des LED, lien vers la page Micro), l'**accès** (SSH, mot de passe de l'interface), la **sauvegarde** (la télécharger, la commande de restauration), l'**alimentation** (**Redémarrer**, **Éteindre**, chacun avec une confirmation ; **Confier ce lapin…**, qui oublie les réseaux Wi-Fi puis l'éteint, voir [Confier le lapin à quelqu'un d'autre](wifi.md#confier-le-lapin-à-quelquun-dautre)). |
| Aide | `/help/` | Les animations de la météo et de la qualité de l'air, les commandes vocales, éteindre et redémarrer le lapin, la couleur de la LED du bas au repos (le battement de cœur, violet ou la couleur choisie page Lapin ; orange ou rouge : un problème de connexion), celle du nez pendant le réglage du Wi-Fi (rouge, orange, vert, voir [Wi-Fi](wifi.md)), et les liens vers la documentation et le dépôt. |
| L'histoire du Nabaztag | `/history/` | Le Nabaztag de 2003 à aujourd'hui, avec ses sources (en bas du menu). |

Les anciennes adresses restent valables : `/upgrade/` mène à la section Mise à jour de la page
Système (`/system-info/#upgrade`). Une ligne de service s'ouvre directement par son adresse, par
exemple `/services/#nabpresenced` pour l'accueil au retour à la maison.

Pages et réglages nouveaux ou refaits, chacun décrit à part :

- **Chorégraphies** : voir [Chorégraphies](choregraphies.md).
- **SSH** (page Système, section Accès) : l'état du serveur SSH du lapin (**Démarré** ou
  **Arrêté**, démarre ou non avec le lapin), à partir des unités que systemd charge :
  `dropbear.service` (sur le lapin, un script SysV, dont `systemctl is-enabled` dit s'il démarre
  avec le lapin), ou OpenSSH (`ssh.socket`, `ssh.service`) ; une unité masquée est laissée de
  côté. Les boutons **Activer SSH** (démarré, et au démarrage du lapin ; le mot de passe de
  l'interface est redemandé) et **Désactiver SSH** (arrêté, et plus au démarrage) passent par
  l'outil `nabweb-appli` (sudo) ; la ligne montre la fin de son journal. Sans SSH, l'interface
  est le seul accès au lapin. Désactiver alors qu'une connexion SSH est ouverte (port 22)
  demande confirmation : elle reste peut-être ouverte, mais personne ne pourra se reconnecter
  avant de réactiver SSH ici.
- **Accès avancé (SSH)** (page Système) : voir [plus bas](#accès-avancé-ssh).
- **Installer depuis une adresse** (page Connexions) : voir [Applications
  tierces](applications-tierces.md#installer-depuis-une-adresse).
- **Sauvegarde** (page Système, section Sauvegarde) : **Télécharger une sauvegarde…** ouvre une
  fenêtre qui redemande le mot de passe de l'interface ; **Télécharger** et le navigateur reçoit
  `nabz-sauvegarde-AAAAMMJJ-HHMM.tar.gz` (date et heure du lapin), l'archive de
  [`nabzctl backup`](nabzctl.md#sauvegarder) : réglages, chorégraphies, tags retenus, messages,
  épisodes des podcasts. Le téléchargement commence une fois la base copiée (une minute ou plus
  sur un Pi Zero) ; l'archive est envoyée à mesure qu'elle s'écrit, sans jamais être écrite sur
  la carte SD : seule la copie de la base y passe (dans `/var/backups`), retirée à la fin, aussi
  quand le téléchargement est abandonné (elle ne reste qu'après un arrêt brutal de nabzctl ; la
  sauvegarde suivante la retire). Une
  sauvegarde à la fois ; une mise à jour est refusée pendant qu'une sauvegarde se télécharge. Un
  refus (mot de passe faux, autre sauvegarde, mise à jour ou restauration en cours, échec de
  nabzctl) renvoie à la page Système avec le message ; le détail d'un échec est dans le journal
  de l'interface (`journalctl -u nabweb`). Un échec en cours d'envoi fait échouer le
  téléchargement : jamais d'archive tronquée qui aurait l'air bonne. **L'archive contient vos
  jetons et mots de passe, et de quoi ouvrir une session sur l'interface (la clé des sessions et
  l'empreinte du mot de passe) : gardez-la en lieu sûr.** Si elle est perdue ou partagée,
  changez le mot de passe de l'interface : cela ferme toutes les sessions.
- **Restaurer une sauvegarde** (depuis la 1.9.3) : page Système, section Sauvegarde, bouton
  **Restaurer une sauvegarde…**. Choisissez le fichier (`nabz-sauvegarde-….tar.gz`, de ce lapin
  ou d'une autre carte), cochez la case qui dit que tout est remplacé, puis **Restaurer**. Sont
  remplacés : les réglages du lapin et de ses services, le mot de passe de l'interface (vous vous
  connecterez ensuite avec celui de la sauvegarde), les chorégraphies, tags, messages et épisodes
  de podcast. L'archive (200 Mo au plus) est envoyée au lapin, vérifiée en entier, puis
  restaurée par `nabzctl restore` ; au moindre problème, rien ne change et la page dit pourquoi.
  Les services s'arrêtent quelques minutes ; à la fin, la page dit « Restauré : le lapin
  redémarre », et revient d'elle-même à la page de connexion. Pendant une mise à jour : « Une
  mise à jour est en cours : réessayez dans quelques minutes. » Journal :
  `/var/lib/nabz/nabz-restore.log`. En SSH, c'est toujours possible :
  [Restaurer](nabzctl.md#restaurer).
- **Micro** : depuis la page Système, section Matériel, bouton **Micro…** (affiché seulement si
  la carte son a une entrée). Voir [Micro](micro.md).
- **Mise à jour** : voir [Mises à jour](mise-a-jour.md). Une pastille dans le menu signale une
  nouvelle version.
- **Telegram** : voir [Telegram](telegram.md).
- **Messages** : voir [Messages](messages.md). Sans serveur de messages, la ligne commence par
  la rubrique « Écrire à mon lapin » : un message pour ce lapin seulement, dit quand il a préparé
  sa voix lui-même, quelques minutes plus tard (voir
  [Sans serveur : écrire à mon lapin](messages.md#sans-serveur--écrire-à-mon-lapin)) ; le serveur,
  facultatif, vient en dernier. Une fois le lapin inscrit, la ligne a les
  rubriques « Écrire à un lapin » et « Derniers messages » : des dix derniers messages reçus, elle
  montre les trois plus récents ; les autres sont repliés sous « Messages plus anciens », qui
  s'ouvre d'un clic. Chacun se retire de la liste par son bouton **Retirer**, ou tous par **Tout
  retirer**, après confirmation ; leur son reste dans le lapin jusqu'à deux jours. Dessous, inscrit ou non, la rubrique « Faire dire par ce lapin, plus tard » :
  la liste des messages programmés, avec leur origine et l'état de leur voix, puis le formulaire,
  grisé tant que personne ne peut préparer la voix (voir
  [Faire dire un message plus tard](messages.md#faire-dire-un-message-plus-tard)).
- **Anniversaires** : voir [Anniversaires](anniversaires.md). Chaque anniversaire indique l'état
  de son vœu : « Vœu prêt », « voix en préparation… », « le lapin prépare la voix lui-même… » ou
  « voix pas encore prête ». Depuis la
  1.20, la ligne montre aussi la Journée internationale du lapin (« Phrase prête »…), et la
  partie **Journée internationale du lapin** l'éteint ou change sa phrase (voir [La Journée
  internationale du lapin](anniversaires.md#la-journée-internationale-du-lapin-120)).
- **Podcasts** : voir [Podcasts](podcasts.md).
- **Livres audio** : voir [Livres audio](livres-audio.md). Le bouton **Choisir des livres** de la
  ligne ouvre la page **Livres audio** (recherche, bibliothèque, crédits) ; le menu y garde
  **Services** en surbrillance.
- **Radio** : voir [Radios](radios.md). Le lien **Trouver une radio** de la ligne ouvre la page
  **Trouver une radio** (recherche dans le monde entier, crédits) ; le menu y garde **Services**
  en surbrillance.
- **Accueil au retour à la maison** : voir [Accueil au retour à la maison](accueil.md). La rubrique
  « Phrases de l'accueil » donne, par personne, la case « Dire une phrase en l'accueillant » et
  ses phrases, puis les « Phrases pour tout le monde » ; grisée tant que personne ne peut préparer
  leurs voix (voir
  [Dire une phrase](accueil.md#dire-une-phrase)).
- **Enceinte Bluetooth** : voir [Enceinte Bluetooth](enceinte-bluetooth.md). La ligne, sous
  l'accueil, allume et éteint l'enceinte, ouvre la fenêtre d'appairage (2 minutes) et liste les
  téléphones appairés, chacun avec **Oublier** ; elle se recharge seule pendant l'allumage et
  pendant la fenêtre.
- **MQTT et Home Assistant** : voir [MQTT](mqtt.md).
- **Automatisations** (n8n, Node-RED, Home Assistant sans MQTT…) : voir
  [Automatisations](automatisations.md).
- **Basses et aigus** : voir ci-dessous.
- **Pièce** : voir ci-dessous.
- **Gestes** : voir ci-dessous.
- **nabblockly** : voir ci-dessous.
- **Applications tierces** : voir ci-dessous.

### Basses et aigus

Page **Lapin**, rubrique **Voix**, sous le volume : deux curseurs, **Basses** et **Aigus**, de
−6 à +6 dB. À 0 (le réglage de départ), le son reste tel quel. Le réglage vaut pour tous les sons
du lapin (ses sons, la radio, les podcasts, les chorégraphies), s'applique aussitôt, même au son
en cours, et reste après un redémarrage. La carte son du lapin n'a pas de réglage de tonalité :
c'est nabd-rs qui filtre le son, pour un coût très faible sur le Pi Zero. Monter les basses ou
les aigus baisse d'abord tout le son d'autant (jusqu'à 6 dB), pour qu'il ne sature pas : montez
le volume si besoin.

### La pièce

Page **Lapin**, rubrique **Pièce** (depuis la 1.12) : la température et l'humidité de la pièce,
mesurées chaque minute par le capteur de la carte du lapin (un Si7020 ou un Si7021, sur les
cartes qui en ont un). Un lapin dont la carte n'en a pas le dit en une ligne (« La carte de ce
lapin n'a pas de capteur de température. »), sans rien d'autre ; le haut de la page n'a alors ni
la mesure ni le bouton **Dire la température**.

- **Maintenant** : la température (une décimale) et l'humidité (en %), puis le mot de l'air :
  **Air sec**, **Air agréable** ou **Air humide**, selon les deux seuils des alertes (qu'elles
  soient allumées ou non). Juste après le démarrage du lapin, la carte chauffe encore : la page
  dit dans combien de minutes la mesure sera juste (45 minutes après le démarrage du Pi). Si le
  capteur ne répond plus depuis 3 minutes : « Le capteur ne répond pas. Le lapin réessaie chaque
  minute. »
- **L'historique**, **24 heures** ou **7 jours** : la température en haut, l'humidité en bas, avec
  les bandes « trop sec » et « trop humide » grisées ; heures du fuseau de l'Horloge. Une coupure
  (lapin éteint) coupe la ligne. La chaleur du lapin lui-même est écartée : quand il joue un son,
  son amplificateur chauffe le capteur ; pendant le son et les 10 minutes qui suivent, la
  température garde sa dernière valeur sûre (l'humidité, recalculée à cette température, reste
  juste), et elle ne monte jamais de plus de 0,5 °C par quart d'heure (une pièce ne se réchauffe pas
  plus vite) ; une baisse passe toujours. C'est vrai aussi pour « Maintenant », les alertes et ce
  que dit le lapin. Sous le graphique, un résumé : « Sur 24 heures : de 18,9 à 21,2 °C, humidité de
  52 à 66 %. » (c'est lui que lit un lecteur d'écran). Le choix de la période reste après un
  enregistrement de la carte. Sur un téléphone, le graphique est plus haut, avec moins d'heures
  (toutes les 6 heures) et les jours en abrégé. Un navigateur ancien (iPhone avant iOS 15.4) montre
  les deux graphiques l'un sous l'autre, chacun sous son titre. Une mesure par minute est gardée 8
  jours ; la semaine montre la moyenne de chaque quart d'heure. Rien n'est gardé pendant la mise en
  température, ni tant que l'horloge du lapin n'a pas été réglée par le réseau. L'historique n'est
  pas dans la sauvegarde.
- **Corriger la température** : le lapin chauffe un peu l'air autour de lui, la mesure de la
  carte est donc corrigée d'origine (−7,7 °C, à environ 1 °C près). Pour être plus juste, tapez la
  température que montre un thermomètre de la pièce (« 19,5 » ou « 19.5 »), le lapin allumé depuis
  45 minutes au moins, et, s'il l'affiche, l'humidité, puis **Corriger**. Plus tôt, la page refuse
  et dit dans combien de minutes réessayer. La correction vaut aussi pour l'historique.
  « Correction : −7,7 °C (réglage d'origine) » ou « (réglée le 12 janvier) » dit où elle en est ;
  **Revenir au réglage d'origine** l'efface, après une confirmation. Un chiffre trop loin de la
  mesure du lapin (une faute de frappe, le plus souvent) est refusé, avec la température que le
  lapin mesure. Chaque erreur s'affiche sous son champ.
- **Prévenir si l'air est trop sec ou trop humide** (éteint au départ) : le lapin le dit à voix
  haute (« L'air est trop sec. »), une fois par jour au plus, quand il est réveillé, si l'air est
  au-delà du seuil depuis une demi-heure (une douche ne suffit pas). Le jour est celui du
  calendrier : une alerte le soir et une autre juste après minuit restent possibles. Rien tant que
  l'horloge du lapin n'a pas été réglée par le réseau. Seuils : **Trop sec en dessous
  de** 30 % et **Trop humide au-dessus de** 70 % au départ, à 10 points d'écart au moins. La phrase
  est une voix préparée à l'avance par le serveur de messages, ou sans lui par le lapin lui-même,
  la nuit : tant qu'elle n'est pas prête, la page dit que le lapin la prépare (ou pourquoi
  personne ne le peut encore), et il ne dit rien.

**Dire la température** (en haut de la page, ou un geste) : le lapin dit la température au degré,
avec les sons de la météo, puis le mot de l'air (« L'air est agréable. ») si sa voix est prête.
L'unité est celle de la météo : °F partout si vous l'avez choisie pour la météo. `/etat` sur
Telegram ajoute une ligne « Pièce : 20 °C, humidité 61 % ».

Les services tiers lisent la mesure dans le paquet `gestalt` de nabd (voir
[PROTOCOL.md](../PROTOCOL.md#le-capteur-de-la-pièce)). Les réglages sont dans la base (table
`nabd_climate`), donc dans la sauvegarde ; un lapin simulé mesure toujours 30,0 °C et 35 % sur
sa carte.

### La pluie dans l'heure

Page **Services**, ligne **Météo** (depuis la 1.24) : sous **Dans l'heure**, une phrase résume la
pluie prévue par Météo-France à la ville choisie, demandée à l'ouverture de la ligne (« Sec
jusqu'à 18:10, puis pluie faible jusqu'à 19:00. » ; si Météo-France ne répond pas dans les
5 secondes, la ligne le dit). Dessous :

- **Annoncer la pluie à voix haute** (éteint par défaut) : le lapin dit « Il va pleuvoir dans
  15 minutes. » (de 5 à 45 minutes), ou « Il commence à pleuvoir. », une fois par averse, quand il
  est réveillé. Il prépare d'abord ces dix phrases (par le serveur de messages, ou lui-même la
  nuit) : tant qu'elles ne sont pas prêtes, la ligne le dit, et il ne dit rien ;
- **Prévenir de la pluie** : 15 (par défaut), 30 ou 45 minutes avant, à voix haute et sur
  Telegram, où chacun demande l'alerte avec [/pluie](telegram.md#la-pluie-dans-lheure-124).

Seul le début d'une averse est annoncé : une pluie commencée depuis plus de 5 minutes (le lapin
démarre, se réveille…) n'est pas annoncée. Une nouvelle averse est annoncée après 30 minutes de
prévision sèche de suite, ou de pluie plus lointaine que l'avance choisie. Sans ville, ces réglages
sont grisés et la ligne dit « Choisissez d'abord une ville. » ; hors de France métropolitaine
(Météo-France n'y donne pas la pluie dans l'heure), ils sont grisés aussi : « Pas disponible hors
de France métropolitaine ». La lueur bleue « pluie dans l'heure » reste celle de l'animation
choisie ; elle pulse deux fois plus vite quand la pluie est à 15 minutes ou moins (comptées comme
le lapin les dit, de 5 en 5), ou qu'elle a commencé. Les réglages sont dans la base (table
`nabweatherd_config`), donc dans la sauvegarde.

### Les gestes

Page **Lapin**, rubrique **Gestes** (depuis la 1.12) : penchez ou tapotez le lapin pour lui
demander quelque chose, sans bouton ni voix. Six gestes, nommés pour la personne qui fait face au
lapin : **Pencher vers votre gauche**, **Pencher vers votre droite**, **Pencher vers vous**,
**Pencher loin de vous** (penché un peu, le temps de dire « un », puis redressé), **Tapoter une
fois** et **Tapoter deux fois** (une petite tape sur sa tête ou son dos, le lapin immobile).

Pour chacun, une liste : **Rien** (au départ, pour tous), **Dire l'heure**, **Dire la météo du
jour**, **Dire la météo de demain**, **Dire la qualité de l'air**, **Lancer la radio (la première
favorite, sinon la première de la liste)**, **Jouer une humeur**, **Faire le tai chi**, **Dormir**,
**Répondre comme le Gourou**, **Dire la température de la pièce** ou **Recaler les oreilles (un tour
chacune)** : les actions des [commandes vocales](commandes-vocales.md), qui marchent de la même
façon (un lieu pour la météo, une radio dans la liste…), celle du bouton Dire la température (voir
[La pièce](#la-pièce)), et le recalage des oreilles. Le choix s'enregistre aussitôt. Deux gestes
peuvent faire la même chose. Endormi par un geste, le lapin se réveille d'un appui sur sa tête.

**Recaler les oreilles** (depuis la 1.14) : quand une oreille ne revient plus droite au repos, le
lapin a perdu le compte de ses crans. Faites le geste choisi : les LED passent au cyan, chaque
oreille fait un tour complet, comme au démarrage du lapin, puis les deux reviennent à leur place
de repos (droites, sauf si un service en a choisi une autre). Une oreille qu'on tient ou qui
coince pendant ce tour est déclarée en panne, comme au démarrage : redémarrez le lapin. Il faut
le pilote des oreilles de nabz 1.14 ; avec un pilote plus ancien, le geste ne fait rien. Depuis la
1.20, la commande `/recaler` des bots [Telegram](telegram.md) et de la [Garenne](garenne.md) fait
la même chose, sans geste.

Le lapin obéit à un geste quand il est réveillé et ne fait rien d'autre, comme pour la voix : un
geste fait pendant qu'il joue une radio, parle ou écoute ne fait rien, et n'est pas gardé pour plus
tard. Après une action, il attend 5 secondes avant d'obéir au geste suivant : un double tapotement
ne fait l'action qu'une fois. Pendant un [livre audio](livres-audio.md#écouter-sans-écran),
pencher le lapin change de chapitre, quoi que disent les listes.

**Essayer** : tant que la page suit le lapin en direct, l'encadré Essayer dit le geste reconnu et ce
que le lapin a fait (« Reconnu : Tapoter deux fois. Action : Jouer une humeur. »), ou qu'aucune
action n'est choisie, ou que le lapin était occupé, avec l'heure du geste entre parenthèses. Quand
le lapin dort, un encadré le dit à la place ; quand la page ne peut pas suivre le lapin (quatre
pages le suivent déjà), elle le dit aussi : les gestes marchent quand même. Un lapin dont la carte
n'a pas d'accéléromètre le dit, sans listes. Tant qu'aucun geste ne fait rien, le haut de la page
dit que le lapin peut obéir aux gestes, avec un lien vers la rubrique.

**Si le lapin vous comprend mal** (depuis la 1.14), sous les listes : **Sensibilité aux
inclinaisons** et **Sensibilité aux tapotements**, chacune **Faible** (il faut le pencher davantage,
ou tapoter un peu plus fort), **Normale** (le réglage d'origine, conseillé) ou **Forte** (le pencher
un peu, une tape légère suffisent). S'il rate vos gestes, choisissez Forte ; s'il voit des gestes
que vous n'avez pas faits, Faible ; vérifiez avec Essayer. **Inverser gauche et droite**, pour une
carte montée autrement : à activer si, quand vous penchez le lapin vers votre gauche, Essayer
affiche « Pencher vers votre droite ». Chaque choix s'enregistre aussitôt et vaut tout de suite,
sans redémarrer le lapin. **Revenir au réglage d'origine** remet les deux sensibilités à Normale et
n'inverse plus rien, après confirmation ; le bouton est grisé tant que rien n'a changé.

Les réglages sont dans la base (tables `nabd_gesture` et `nabd_gesture_tuning`), donc dans la
sauvegarde. C'est nabd-rs qui
fait l'action (voir [PROTOCOL.md](../PROTOCOL.md#paquets-gesture_event)) ; un lapin simulé fait
les gestes par `nabzctl sim gesture tap` (voir [nabzctl](nabzctl.md)).

## Accès avancé (SSH)

Seulement pour qui se connecte au lapin en SSH : rien ici n'est nécessaire pour se servir du
lapin. Sur l'image, SSH est arrêté au départ.

Page **Système**, section repliée **Accès avancé (SSH)** :

- **Mot de passe de root et de dietpi** : tapez-le deux fois (8 à 128 caractères), puis
  **Changer le mot de passe**. Tant que vous n'en choisissez pas, c'est celui de l'image de
  DietPi, connu de tous : choisissez-en un avant d'activer SSH.
- **Clé publique SSH** : collez le contenu d'un fichier `.pub` (une ligne), puis **Ajouter la
  clé** ; elle est autorisée pour root et dietpi. Les clés déjà autorisées sont listées, chacune
  avec **Retirer** (une fenêtre demande confirmation).
- Puis **Activer SSH**, section **Accès** (voir la ligne SSH plus haut).

Si l'interface a un mot de passe, il est redemandé pour ces actions, qui donnent des droits sur
le lapin. Rien de ce qui est tapé ici n'est écrit dans un journal.

## nabblockly

nabblockly est un jeu de programmation par blocs, comme Scratch : depuis un navigateur, on
assemble des blocs pour faire bouger les oreilles du lapin, le faire parler et allumer ses
LED. C'est une application à part (dans `/opt/nabz/donnees/nabblockly`), qui sert sa propre page sur
le port 8080 du lapin. Quand il tourne, il occupe environ 30 Mo de la mémoire du lapin, qui
n'en a que 477 Mo : c'est pourquoi **il est arrêté par défaut**, y compris au démarrage du lapin.

La ligne **nabblockly**, sur la page Connexions, montre son état : **En marche** (le programme
tourne) ou
**Arrêté**, et s'il démarre ou non avec le lapin. Arrêté et sans démarrage avec le lapin est
l'état normal.

| Bouton | Effet |
|---|---|
| **Démarrer** | Lance nabblockly, qui démarrera aussi à chaque démarrage du lapin. Il peut mettre une minute à répondre. |
| **Arrêter** | L'arrête et ne le relance plus au démarrage du lapin : sa mémoire est libérée. |
| **Redémarrer** | Seulement s'il est en marche : le relance, par exemple s'il ne répond plus. |

Quand il est en marche, le lien **Ouvrir nabblockly** ouvre sa page dans un nouvel onglet, à la
même adresse que l'interface, port 8080 (par exemple `http://nabaztag.local:8080/`).

L'image de nabz installe nabblockly, arrêté ; un lapin venu de pynab garde le sien. Il tourne
sans droits root, et sa distribution Erlang n'écoute que sur le lapin lui-même (sous pynab,
elle était ouverte au réseau local, avec un cookie public). Si le lapin n'a pas nabblockly
(installé avec `install.sh`, par exemple), la ligne dit « nabblockly n'est pas installé sur ce
lapin » et n'a aucun bouton.

Tant que la page de nabblockly est ouverte, nabblockly peut prendre la main sur le lapin (mode
interactif) : les LED s'éteignent, les oreilles ne bougent plus et les animations habituelles
s'arrêtent, le temps que les blocs commandent le lapin. Ce n'est pas une panne : fermez la page,
ou arrêtez nabblockly, et le lapin reprend sa vie normale.

Quand le lapin ouvre son point d'accès Wi-Fi (voir [Wi-Fi](wifi.md)), nabz-wifi arrête
nabblockly ; il le relance une fois le lapin reconnecté, seulement s'il était démarré par la
ligne (activé au démarrage).

## Les applications tierces

Chaque [application tierce](applications-tierces.md) installée a sa ligne, construite à partir de
son manifeste : sur la page Services (rubrique Jeux et surprises) pour celles livrées avec nabz (le
[Sudoku](sudoku.md)), sur la page Connexions pour celles installées depuis une adresse : nom,
description et version, état, boutons **Démarrer** et **Arrêter**, et, quand elle est démarrée, le
lien **`Ouvrir <nom affiché>`** (nouvel onglet). Son état se dit **Démarrée** ou **Arrêtée**, et non
« En marche » comme nabblockly : *Démarrée* veut dire que sa socket écoute, son programme ne
tournant que pendant qu'on s'en sert. Démarrer et arrêter passent par l'outil `nabweb-appli` (sudo),
qui vérifie le nom contre les applications installées.

## Les autres changements

Les réglages de pynab sont repris, dans le nouveau style. Quelques comportements changent, tous dans
le sens de la prudence :

- une valeur invalide (une heure hors `HH:MM`, une langue hors de la liste, un champ manquant)
  est refusée sans rien enregistrer, au lieu d'une erreur ou d'un enregistrement faux ;
- l'enregistrement d'un réglage ne réécrit plus les valeurs tenues par les services eux-mêmes
  (prochaine exécution, dernière relève…) ;
- dans les réglages de la météo, les noms de lieux avec une apostrophe ne cassent plus la
  recherche ;
- la liste des livres est triée.

Le détail est dans [nabz-rs/nabweb-rs/README.md](../nabz-rs/nabweb-rs/README.md), « Différences
voulues avec Django ».

## Sécurité, en bref

- Le mot de passe est conservé sous forme d'empreinte (Argon2id), jamais en clair, et ne
  passe jamais sur une ligne de commande ni dans un journal.
- Toute modification venue d'une autre origine que l'adresse du lapin est refusée (protection
  contre les requêtes intersites).
- L'interface tourne sous un utilisateur à elle, sans droits d'administration ; ses quelques
  actions privilégiées (volume, fuseau horaire, rechargement des services, mise à jour, mot de
  passe, démarrage et arrêt de nabblockly et des applications tierces, sauvegarde) passent par des
  règles sudo limitées, aux mots figés : celle de la sauvegarde ne permet que
  `/opt/nabz/bin/nabzctl backup -`.
