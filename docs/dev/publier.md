[English](../en/dev/publier.md) · **Français**

# Publier une version

Pour les mainteneurs : publier une version, ce que contient son paquet, comment le lapin se met
à jour, et la signature. Les chemins sont ceux du dossier `nabz-rs/`, sauf mention contraire.
Les gestes à la main sur un lapin (première mise en place de `nabz-upgrade`, PostgreSQL,
binaires posés un à un) sont dans [Déployer à la main](deployer-a-la-main.md).

[Retour au sommaire](README.md)

## En bref

1. **La version** : le numéro dans le `Cargo.toml` de chaque crate de l'espace de travail (et
   celui de la racine, `[workspace.package]`), dans `applis/sudoku/Cargo.toml` et son
   `manifeste.json`, puis `Cargo.lock` (`./build.sh build --workspace` le met à jour) ; un
   commit à lui. Les exemples de version de la documentation suivent : messages de la mise à jour
   ([mise-a-jour.md](../mise-a-jour.md)), commande de fabrication de l'image
   ([compilation.md](../compilation.md)), en français et en anglais.
2. **Les notes de version** : les écrire dans [docs/versions.md](../versions.md) et
   [docs/en/versions.md](../en/versions.md), alignées.
3. **La batterie** passe, une fois, sur la version finale : `nabz-rs/batterie.sh` si la version
   publie une image, sinon `nabz-rs/batterie.sh --sans-image` (voir [La batterie](batterie.md)).
4. **L'étiquette** `vX.Y.Z` poussée sur le dépôt public : `github-release.yml` crée la release
   en brouillon, sans corps (voir [Signature des versions](#signature-des-versions)). Y mettre les
   notes : `gh release edit vX.Y.Z --notes-file …`, jamais un corps vide.
5. **La signature** : `paquet/signer-version.sh vX.Y.Z`, sur le PC de celui qui publie ; la
   release est alors publiée, et les lapins la voient.
6. **L'image de carte SD**, si elle est fabriquée : `paquet/signer-version.sh --image vX.Y.Z`
   (`--image vX.Y.Z armv7` pour celle du Zero 2 W) une fois l'image jointe (voir [Fabriquer et tester l'image](image.md)). Puis changer le lien
   unique vers l'image et le nom de son fichier : [docs/installation.md](../installation.md),
   « Télécharger l'image », [README.md](../../README.md) (et leurs versions anglaises), et
   l'étape « Télécharger l'image » du site (`site/index.html`, `site/fr/index.html`).
7. **Le site** : sa ligne de version, une fois la version publiée (voir [Le site](#le-site)).

## Le paquet et la mise à jour

Le lapin se met à jour depuis les versions publiées et signées (releases) du dépôt public, sans
Python ni git ni jeton. Les fichiers sont dans `paquet/` (l'image de carte SD, elle, dans
`image/` : voir [image/README.md](../../nabz-rs/image/README.md)) :

### `fabriquer-paquet.sh VERSION`

L'archive `nabz-VERSION-armv6.tar.gz` (dossier `nabz-VERSION/` : `bin/` les binaires (`nabz-wifi` et
`nabzctl` compris) et `nabz-upgrade`, `share/nabweb/static`, `share/kws`,
`share/nabz-upgrade/signature-versions.pub`, `share/nabz-wifi/` (`bascule.sh` et `nabz-wifi.conf`,
la configuration par défaut), `share/applis/resolv.conf` (les résolveurs DNS publics des services
tiers), `systemd/` les unités (`nabz-wifi.service` comprise, et `nabblockly.service.d/nabz.conf`, la
surcharge de l'unité de NabBlockly pour son nouveau dossier), `systemd-shutdown/nabboot`,
`nginx/nabz`, `applis/` les applications tierces (chaque dossier `nabz-rs/applis/<nom>` qui a un
manifeste : manifeste et programme `nabz-<nom>`, leurs unités dans `systemd/`), `sbin/` les outils
(dont `nabweb-appli`, et `nabzctl`, qui lance `/opt/nabz/bin/nabzctl`), `sudoers/`, `donnees/` les
sons ajoutés depuis l'archive des données (`sons-paquet.txt`), les scripts d'installation,
`VERSION`, `SHA256SUMS` du contenu), `nabz-donnees-VERSION.tar.gz` (sons et chorégraphies du dossier
`donnees/` du dépôt, déballés dans `/opt/nabz/donnees` sur un lapin neuf) et `SHA256SUMS` des deux.
Reproductible. Échoue sans la clé publique (`signature-versions.pub`). Le modèle des commandes
vocales (`kws/modele/kws-v1.onnx` et `.json`, ou le dossier `MODELE_KWS`) est dans le dépôt depuis
la 1.11, mais reste facultatif : sans lui, pas de `share/kws` dans l'archive (« paquet sans
commandes vocales »), et la mise à jour garde le modèle déjà installé sur le lapin. Avec lui, sa
licence `LICENCE-MODELE.md` est obligatoire, à côté des deux fichiers : sans elle, la fabrication
échoue.

### `installer-paquet.sh`

Pose le contenu d'une archive déballée : règles sudo vérifiées par visudo d'abord, chaque fichier
écrit à côté puis renommé, `VERSION` en dernier ; l'outil du volume `/usr/local/sbin/nabz-volume`
(`paquet/nabz-volume`) seulement s'il manque, la règle du volume seulement s'il est à root seul ;
`/etc/nabz-wifi.conf` (600) seulement si elle n'existe pas, jamais écrasée. Active
`nabz-upgrade-reprise.service` et `nabzctl-reprise.service`, rien d'autre (pas nabz-wifi, ni les
applications tierces, posées arrêtées). D'abord, **déménage les données** encore dans `/opt/pynab`
(jusqu'à la 0.1.3) vers le dossier des données `/opt/nabz/donnees` : les dossiers `sounds`,
`choreographies` et `etat` de chaque `nab*/`, et `nabblockly` en entier, chacun par `mv` (atomique,
droits gardés). Tout est vérifié avant de rien arrêter ni déplacer : même système de fichiers,
aucune destination déjà là (rien n'est écrasé), dossiers à déménager (NabBlockly compris)
modifiables seulement par root et le propriétaire de `/opt/pynab`. Root ne parcourt jamais les
dossiers que nabz et nabweb écrivent (messages reçus, vœux, épisodes, `nabchor/`, `nabtags/`). nabz
et nabweb (service et socket) sont arrêtés pendant le déménagement, NabBlockly aussi s'il tourne ;
la socket de nabweb est relancée (`--no-block`) à la sortie, réussie ou non, nabz par l'appelant, et
NabBlockly par une unité passagère
(`systemd-run … flock /run/nabz-upgrade.lock systemctl start --no-block nabblockly.service`) qui
attend la fin de la mise à jour, retour arrière de la 0.1.3 compris : il part alors du bon dossier.
Seuls les liens absolus de la release de NabBlockly sont réécrits (`find -P -xdev … -exec`), et
seulement s'il en reste ; les sons et chorégraphies des services passent à root (en root
seulement) ; un lien qui ne mène nulle part, un lien laissé à la place d'un dossier de données
(jamais déplacé) et `/opt/pynab` encore écrit dans NabBlockly sont signalés au journal, sans
caractères de contrôle. Relancé, il reprend. Le code Python reste. Crée aussi les dossiers écrits
par nabz et nabweb (seule liste du paquet, à laquelle correspondent les `ReadWritePaths` de
`nabz.service` et les `WRITTEN_FOLDERS` de nabzctl, comparés par un test). `--liste` donne les
chemins remplacés ou créés, et les données à déménager à leur ancien endroit (`/opt/pynab/…`), après
avoir vérifié que `/var/backups` a la place de les copier (la sauvegarde d'un `nabz-upgrade` de la
0.1.3 ou d'avant les copie, et son retour arrière les remet) ; `--donnees-pynab` donne les données
vivantes encore dans `/opt/pynab` (pour `retrait-python.sh`).

### `nabz-upgrade`

La mise à jour (POSIX sh, en root, lancée par `nabweb-upgrade.service`) : dernière release par l'API
(HTTPS seulement), comparaison avec `/opt/nabz/VERSION`, téléchargement, **signature** de
`SHA256SUMS` vérifiée par le `nabweb-rs` et la clé publique installés (`verify-signature`), somme de
l'archive, archive refusée si elle contient un lien, un chemin absolu ou `..`, sommes du contenu,
sauvegarde de la version en place dans `/var/backups/nabz-<ancienne>` (root seul, les deux dernières
gardées ; sans le dossier des données `/opt/nabz/donnees`, que le retour arrière ne vide jamais),
installation, `nabweb-rs migrate`, redémarrage de nabd-rs puis nabz, arrêt de nabweb (sa socket le
relance), `nginx -t` et rechargement, puis, en dernier, nabz-wifi s'il est activé (jamais de bascule
depuis comitup : voir plus bas) ; puis contrôle pendant 20 s (4 mesures) : nabd-rs, nabz, nabz-wifi
s'il est activé, et `nabweb.socket` actifs à chaque mesure, aucun redémarrage automatique
(`NRestarts`), et une requête à `http://127.0.0.1/` à travers nginx qui répond. Sinon, retour
automatique à la sauvegarde ; les données déménagées par l'installation reviennent d'abord à
`/opt/pynab` par `mv` (`ramener`), liens de NabBlockly réécrits dans l'autre sens, et `tar` n'écrit
jamais dans `/opt/pynab`. En pratique, c'est le `nabz-upgrade` de la 0.1.3 qui fait la mise à jour
suivante : il ne connaît pas le déménagement, sa sauvegarde copie les données listées, et son retour
arrière (qui vide `/opt/nabz`) remet cette copie ; celui-ci ne ramène des données qu'en reprenant au
démarrage une installation coupée après sa propre pose. Un témoin (`/var/lib/nabz/upgrade-en-cours`)
couvre une installation interrompue (coupure, signal) : la sauvegarde est remise au lancement
suivant ou au démarrage (`nabz-upgrade reprendre`, par `nabz-upgrade-reprise.service`). Une seule à
la fois (verrou `/run/nabz-upgrade.lock`, à root seul, que `nabzctl restore` et `nabzctl backup`
prennent aussi). Journal : `/var/lib/nabz/nabz-upgrade.log` (hors de `/var/log`, que le RAMlog de
DietPi vide chaque heure ; ouvert en ajout), terminé par « Échec à l'étape n : … » après un échec.
`nabz-upgrade verifier` (sans root) donne la version installée et la dernière publiée (section Mise
à jour de la page Système).

### `nabz-upgrade-reprise.service`

Au démarrage (sans les dépendances par défaut, qui faisaient un cycle d'ordre avec `nabweb.socket` ;
voir `test-systemd.sh`), avant nginx, les services (nabz-wifi compris), leurs sockets et
NabBlockly : recrée `/var/log/nginx` (RAMlog de DietPi) et remet la sauvegarde d'une mise à jour
interrompue, puis défait ou finit une mise à jour du système coupée (`nabz-systeme reprendre`).
Remplace `nabweb-boot.service`.

### `signer-version.sh vX.Y.Z`

Sur le PC de celui qui publie : signe et publie le brouillon de la CI ; avec `--image`, signe
ensuite la somme de l'image de carte SD (voir « Signature des versions »).

### `signature-versions.pub`

La clé publique des versions (Ed25519, PEM), livrée dans l'archive.

### `test-paquet.sh`

L'essai à blanc (Docker) : comparaison des versions, archive reproductible, mise à jour sur une
arborescence jetable avec une fausse forge (faux `curl`), de faux `systemctl`, `nginx`, `visudo`,
`psql` et `nabweb-rs verify-signature` (simulé par OpenSSL 3), et une clé de signature jetable :
signature absente, d'une autre clé ou d'un `SHA256SUMS` changé, `nabweb-rs` installé trop ancien ;
archives refusées (somme, tronquée, mauvaise version ou dossier, lien, `..`, adresse en http) ;
retours arrière (services en panne ou en boucle, interface muette, `migrate`, visudo, `nginx -t`) ;
paquet sans modèle des commandes vocales (le modèle installé est gardé, retour arrière compris) ;
nabz-wifi (fichiers posés, configuration jamais écrasée, redémarré et contrôlé seulement s'il est
activé, pas de bascule, retour arrière avec ou sans configuration d'avant) ; installation tuée puis
reprise ; SIGTERM ; deux mises à jour à la fois ; rotation des sauvegardes ; déménagement des
données depuis un lapin en 0.1.3 dont le `nabz-upgrade` est celui de la 0.1.3 tel que publié
(`essais/nabz-upgrade-0.1.3`) : propriétaires, droits et liens gardés, liens de NabBlockly réécrits,
retour arrière par l'ancien et par le nouveau `nabz-upgrade`, coupure puis reprise par l'un ou
l'autre, déménagement ou retour à moitié faits finis, destination déjà pleine (rien d'écrasé),
données ni copiées ni touchées par les mises à jour suivantes ; `retrait-python.sh` et
`export-public.sh` à blanc.

### `test-systemd.sh [UNITÉ]`

L'essai sous un vrai systemd (conteneur Debian 11 privilégié, systemd 247 comme sur le lapin, image
épinglée par empreinte, effacée à la fin ; il faut le réseau) : lapin en 0.1.3 (unités, données dans
`/opt/pynab`, NabBlockly activé, nginx et binaires factices), sauvegarde et témoin comme la 0.1.3,
vraie installation (`installer-paquet.sh` d'une archive de `fabriquer-paquet.sh`), puis six fois
coupure (`docker kill`) et démarrage (`docker start`) : reprise faite, aucun « ordering cycle » au
journal, aucune tâche en attente, système « running », NabBlockly parti de `/opt/pynab` ; puis une
installation suivie du retour arrière de la 0.1.3 : NabBlockly relancé ensuite, dans `/opt/pynab`.
`UNITÉ` essaie une autre unité de reprise : `essais/nabz-upgrade-reprise-0.1.3.service` (celle de la
0.1.3) le fait échouer.
Ensuite, dans un conteneur Debian 13 Trixie avec le vrai PostgreSQL 17 (sans réseau), un lapin mis
à jour par le paquet : PostgreSQL lancé par le générateur (`Type=notify`, récupération après une
coupure pendant des écritures, `pg_ctlcluster`, rechargement, cluster recréé, second cluster,
générateur retiré puis remis), nabd-rs démarré avant la base puis ses réglages lus au plus 10 s
après elle, nabz sans réseau sans aucun service qui tombe, nabzctl sans `/usr/bin/psql`.

### `install.sh`

L'installation d'un lapin neuf, sans Python, depuis l'archive déballée et celle des données
(signature vérifiée par le `nabweb-rs` et la clé de l'archive, sommes) : paquets du système
(NetworkManager compris, installé sans être démarré s'il manque), pilotes du noyau, utilisateurs,
clé, PostgreSQL (accès « peer »), programmes, `migrate`, données (dans `/opt/nabz/donnees`),
services, et nabz-wifi activé à la place de comitup (démarré tout de suite si le lapin est déjà
client Wi-Fi de NetworkManager, sinon au redémarrage ; l'identifiant du lapin est généré par
nabz-wifi lui-même). Relançable. Avec `--image` (dans le chroot de la fabrication de l'image) : rien
n'est démarré, la signature n'est pas revérifiée (la fabrication l'a fait), les noyaux sont ceux de
`/lib/modules`, PostgreSQL est arrêté à la sortie. Essayé sur un vrai lapin par l'image
(`--image`) ; sans `--image`, sur un lapin déjà en marche, pas encore.

### `nabz-pilotes`, `pilotes.txt`

Sous Debian 13 Trixie, le crochet du noyau (`/etc/kernel/postinst.d` et `header_postinst.d`, posé
depuis `/opt/nabz/share/nabz-pilotes` par `installer-paquet.sh`) qui recompile les pilotes de la
carte TagTagTag pour chaque noyau installé par apt, et la liste de ces pilotes, chacun épinglé par
commit (lue aussi par `install.sh` et la fabrication de l'image). `--strict` : code ≠ 0 au moindre
échec (`install.sh`). `--aligner` (mise à jour de nabz, `install.sh`) ne recompile que pour le noyau
en service et le plus récent de chaque variante (`sort -V`), celui que le Pi démarrera.
`--strict VERSION` compile aussi pour un noyau dont seuls les en-têtes sont installés (pas encore
l'image : `nabz-systeme`), et pose alors le lien `/lib/modules/VERSION/build`. Le crochet de
l'image ne recompile pas si la marque de ce noyau a les commits de `pilotes.txt` et est plus
récente que ses en-têtes.

### `nabz-systeme`, `noyaux.txt`, `nabweb-systeme.service`

La mise à jour du système du lapin (le noyau), sous Debian 13 Trixie ; tout est dans l'en-tête de
`paquet/nabz-systeme`, et le parcours dans [Les mises à jour](../mise-a-jour.md#la-mise-à-jour-du-système-du-lapin).

- **Blocage** : `nabz-systeme bloquer` (lancé par `installer-paquet.sh`, donc à chaque
  installation et mise à jour de nabz, et par l'image avant son premier démarrage) met en
  `apt-mark hold` les métapaquets `linux-image-rpi-*` et `linux-headers-rpi-*` installés. Jamais
  de retour en arrière : un noyau déjà en avance reste où il est.
- **`noyaux.txt`** (posé dans `/opt/nabz/share/nabz-pilotes`) : les séries validées (`6.18`).
  Un correctif d'une série de la liste est proposé ; une autre série attend une version de nabz.
- **Disponibilité** : le crochet d'apt `/etc/apt/apt.conf.d/80nabz-systeme`
  (`paquet/apt-nabz-systeme.conf`) lance `nabz-systeme noter`, au plus bas pour le processeur et la carte (`nice`, `ionice`), après chaque `apt-get update` ;
  `nabz-systeme verifier` (sans root, sans apt) le compare au noyau installé et à celui en
  service, à chaque affichage de la page Système.
- **Installation** : `nabweb-systeme.service` (règle sudo de mots fixes, sans argument) lance
  `nabz-systeme installer` : tout télécharger, les en-têtes seuls, `nabz-pilotes --strict`, puis
  seulement l'image (blocage levé puis reposé). Même verrou que `nabz-upgrade`
  (`/run/nabz-upgrade.lock`, code 75). Un témoin (`/var/lib/nabz/systeme-en-cours`) permet la
  reprise au démarrage ; l'échec est noté dans `/var/lib/nabz/nabz-systeme-echec`, lu par la page
  (`nabweb-rs/src/pages/system_update.rs`).
- **Paquets ajoutés** : `nabz-systeme ajouter` installe ceux des paquets de Debian de sa liste
  (`PAQUETS` : `espeak-ng` depuis la 1.23.0) qui manquent, rien d'autre (aucun argument), après
  un `dpkg --configure -a` ; `install.sh` les installe aussi. Si `nabz-systeme manque` en trouve,
  `installer-paquet.sh` le lance dans une unité passagère (`nabz-paquets`, comme la relance de
  NabBlockly) qui attend le verrou des mises à jour : après la mise à jour, même faite par le
  `nabz-upgrade` d'une version d'avant, au plus bas pour le processeur et la carte. Un échec
  (pas d'Internet, apt occupé : `journalctl -u nabz-paquets`) ne défait pas la mise à jour et se
  reprend seul : tant qu'il manque un paquet, `nabz-systeme noter` (le crochet d'apt, après
  chaque `apt-get update`, chaque jour et au démarrage) relance la même unité. Un retour arrière
  laisse les paquets.

### `nabz-netplan`

Posé par `installer-paquet.sh` à la place de `/usr/sbin/netplan`, détourné par `dpkg-divert` vers
`/usr/sbin/netplan.debian` (les mises à jour de netplan.io y vont) : `netplan generate` sans aucun
fichier `.yaml` rend 0 tout de suite (le NetworkManager de Raspberry Pi le lance à chaque
démarrage) ; tout le reste passe au vrai. Repris si le détournement est déjà là, fini après une
coupure, retiré si netplan.io est désinstallé ; un détournement ou un fichier d'un autre n'est
jamais touché. Voir [Démarrage](../demarrage.md).

### `nabz-cle-secrete`

La clé secrète de l'interface (`/etc/pynab/secret_key`), générée si elle manque : par `install.sh`,
ou au premier démarrage d'un lapin flashé avec l'image.

### `retrait-python.sh`

Pour un lapin passé de pynab à nabz : à lancer depuis le dossier déballé de l'archive (il se sert
d'`installer-paquet.sh --donnees-pynab`, même règle que le déménagement) ; refuse si une mise à jour
tourne (même verrou), si la base n'est pas adoptée par `nabweb-rs migrate`, si nginx ne sert pas les
statiques de `/opt/nabz`, si `/opt/nabz/donnees` manque, s'il reste une donnée vivante dans
`/opt/pynab` (déménagement pas fait : mettre nabz à jour d'abord ; ou un lien à la place d'un
dossier de données, à ranger à la main) ou un lien de `/opt/nabz/donnees` vers `/opt/pynab` (vérifié
encore juste avant de supprimer), signale les fichiers de `/etc` qui citent encore `/opt/pynab`, dit
ce qu'il va supprimer (unités Python, et `/opt/pynab` en entier : code Python, `venv`,
`venv.avant-main`), demande confirmation (`--oui` pour ne pas demander), garde les données
(`/opt/nabz/donnees`, NabBlockly et son unité compris), `comitup-callback.sh` (seul dans
`/opt/pynab`) tant que comitup est là ou que `/etc/nabz-wifi.conf` l'appelle, la base ; ne touche à
rien dont nabz-wifi se sert (`/var/lib/comitup`, NetworkManager). À lancer à la main, une fois tout
validé.

### `github-release.yml`

Le workflow du dépôt public (`.github/workflows/release.yml`) : sur une étiquette `v*`, tests,
binaires ARMv6, archive, release GitHub **en brouillon** avec le `GITHUB_TOKEN`.

L'API interrogée par défaut est
`https://api.github.com/repos/herve-checkfirst/pynab-rs/releases/latest` ; une autre (HTTPS)
se règle dans `/etc/nabz/upgrade.conf` (`releases_url=…`) ou par `NABZ_RELEASES_URL`.

Pourquoi un script shell plutôt que du Rust : la mise à jour enchaîne des commandes du système
(`curl`, `sha256sum`, `tar`, `install`, `systemctl`, `nginx -t`), remplace les
binaires Rust eux-mêmes, et s'essaie à blanc comme `bascule.sh`. Le script lit le JSON de l'API
avec `sed` (champs `tag_name` et `browser_download_url`, communs à GitHub et Forgejo) et refuse
toute étiquette qui n'est pas `X.Y.Z` ou `vX.Y.Z`.

Les migrations du schéma ne reviennent pas en arrière : une version doit garder un schéma
lisible par la précédente (voir `nabweb-rs/README.md`, « Schéma de la base »).

## Le site

Le site du projet, <https://herve-checkfirst.github.io/pynab-rs/> (le français sous `fr/`), est
dans `site/` à la racine du dépôt : du HTML écrit à la main, une page par langue
(`site/index.html`, `site/fr/index.html`, avec les mêmes ancres), `site/404.html`, et dans
`site/assets/` la feuille de style, un petit script (le bouton qui arrête l'animation du lapin,
l'ancre gardée quand on change de langue) et l'icône. Rien n'est chargé d'un autre site. Le
lapin animé est écrit dans chacune des deux pages (dans une balise `<img>`, il ne prendrait ni
les couleurs du thème ni le bouton) : un changement du dessin se fait dans les deux.

Les polices sont celles de l'interface : `site/assets/polices/` ne contient que des liens
symboliques vers `nabweb-rs/static/nabweb/nabz/polices/`, et `site.css` reprend les `@font-face`
de `nabz.css`. Une police qui change de nom (son empreinte) : changer les liens et les
`@font-face` des deux côtés.

**Le regarder en local** : `python3 -m http.server -d site 8000`, puis `http://localhost:8000/`
(le serveur suit les liens symboliques). `404.html` attend d'être servie sous `/pynab-rs/` (sa
balise `<base>`) : pour elle, servir un dossier qui contient un lien `pynab-rs` vers `site/`.

**La mise en ligne** : `nabz-rs/paquet/github-site.yml` (`.github/workflows/site.yml` du dépôt
public), à chaque push sur `main` qui touche `site/`, les polices ou le compteur de lapins, chaque
jour à 00:40 UTC, et à la demande. Il copie le site en suivant les liens (un lien cassé l'arrête), y
écrit le nombre de lapins (ci-dessous), passe une garde (pas de `releases/latest`, pas d'adresse IP
privée écrite en entier, rien de chargé d'un autre site), puis le met en ligne avec les actions de
GitHub Pages, épinglées par commit. Dans le dépôt public, Pages est réglé sur « GitHub Actions ». Un
changement du site seul part sans release : le dépôt privé le pousse au dépôt public tel quel, à
condition que rien d'autre ne change (ni code, ni doc d'une fonction pas encore publiée) ; le
compteur de lapins (`nabz-rs/paquet/compte-lapins.py`, son test et ses dépendances) peut partir avec
lui.

**Le nombre de lapins** (« Au moins 42 lapins utilisent nabz chaque jour », sous la ligne de
version) : chaque page en a le modèle dans un commentaire HTML, `<!-- lapins : … -->`, sur la
ligne qui suit `class="latest"`, avec `{lapins}`, `{jour}` (AAAA-MM-JJ) et `{date}` (en toutes
lettres). Le workflow a deux jobs. Le premier, `compte`, en lecture seule (aucun droit sur
Pages), lance `nabz-rs/paquet/compte-lapins.py --nombre` : il lit les événements du comptage
(voir [Ce que le lapin envoie](../envois.md)) sur les relais de la Garenne par défaut, compte les
lapins de chaque relais par jour, garde pour chaque jour la médiane des relais qui ont répondu
(un relais menteur ne change rien tant que les autres sont plus nombreux ; entre deux relais, le
plus petit), puis fait la moyenne des 7 derniers jours complets (UTC), un jour sans aucun lapin
mis à part (relais qui l'ont perdu, premiers jours du comptage). Il ne rend que cette moyenne et
la date, et seulement de 10 à 100 000. Le second, `site`, part même si le premier échoue : il
vérifie ces deux sorties (un entier de 10 à 100 000, une date AAAA-MM-JJ), puis lance
`compte-lapins.py --site DOSSIER --lapins N --jour AAAA-MM-JJ`, qui remplace le commentaire par
la phrase sans lire les relais ; sinon la page reste telle quelle et la phrase masquée. Le
nombre n'est jamais écrit dans le dépôt, seulement dans ce qui part en ligne, et le compte ne
peut pas empêcher la mise en ligne. Les relais sont des données non fiables : un événement dont
l'`id` n'est pas le sien (NIP-01), hors de la fenêtre demandée ou mal formé est écarté, une page
coupée à 500 événements, un relais coupé après 30 s. Les dépendances sont épinglées par
empreinte dans `nabz-rs/paquet/compte-lapins-dependances.txt` (roues Python pures). Sans option,
l'outil affiche un tableau par jour (cartes, versions, relais ; chaque case est la médiane des
relais) :

```sh
python3 -m venv /tmp/compte
/tmp/compte/bin/pip install --require-hashes --only-binary :all: --no-deps \
  -r nabz-rs/paquet/compte-lapins-dependances.txt
/tmp/compte/bin/python -I nabz-rs/paquet/compte-lapins.py --jours 14
```

Ses tests (`nabz-rs/paquet/test_compte_lapins.py`, avec pytest) simulent les relais : aucun
n'en contacte un vrai.

**La ligne de version** (« Dernière version 1.19.0, 31 décembre 2026 · Les nouveautés ») : une
ligne par page, repérée par `class="latest"`, qui porte le numéro, la date de publication
(`<time datetime="AAAA-MM-JJ">`) et le lien `releases/tag/vX.Y.Z`. Elle change une fois la
version publiée, signée et vérifiée, dans les deux pages, en un commit ; jamais un lien vers
`releases/latest`.

## Valider une série de noyaux

Une nouvelle série de noyaux (7.1 après 6.18, par exemple) n'arrive sur les lapins que par une
version de nabz. **On n'ajoute une série à `paquet/noyaux.txt` qu'après que la CI l'a compilée et
qu'un lapin l'a essayée.**

1. **La CI** : `paquet/test-pilotes-noyaux.sh` (et `github-pilotes-noyaux.yml`, chaque semaine)
   compile les quatre pilotes de `pilotes.txt` pour la branche `rpi-<série>.y` de chaque série de
   `noyaux.txt`, et pour les deux branches les plus récentes de Raspberry Pi : une nouvelle série
   y est donc déjà essayée avant d'être ajoutée. Pour en essayer une à la main :
   `paquet/test-pilotes-noyaux.sh rpi-7.1.y`.
2. **Un lapin** : sur un lapin d'essai, lever le blocage à la main (`apt-mark unhold
   linux-image-rpi-v6 linux-headers-rpi-v6`), installer le noyau de la nouvelle série, vérifier
   que `nabz-pilotes` a compilé (`/var/lib/nabz/pilotes/<noyau>`), redémarrer, puis essayer le
   son, les oreilles et un tag. Remettre le blocage : `/opt/nabz/bin/nabz-systeme bloquer`.
3. **La version** : ajouter la série à `noyaux.txt` (une ligne), la noter dans
   [versions.md](../versions.md) et [en/versions.md](../en/versions.md), et publier. Les lapins de
   cette version proposent alors la nouvelle série.

Une série n'est retirée de la liste que si ses pilotes ne compilent plus ; les lapins déjà passés
n'en reviennent pas.

## nabz-bt et la mise à jour

Chaque version contient nabz-bt : son binaire, ses unités (`nabz-bt.socket`, `nabz-bt.service`)
et `/opt/nabz/share/nabz-bt` (`activer-bluetooth.sh` et la règle udev `99-nabz-serial1.rules`).
La mise à jour n'active ni ne démarre rien, n'installe aucun paquet et ne touche ni à la liste
noire de DietPi ni à udev : c'est `activer-bluetooth.sh`, lancé à la main une fois, qui prépare
le Bluetooth et active la socket (voir [docs/accueil.md](../accueil.md)) ; l'image de carte
SD le lance à la fabrication (`activer-bluetooth.sh --image`). Un nabz-bt qui
tourne est arrêté avant le redémarrage de nabz : sa socket lance le nouveau à la demande
suivante, et elle est relancée si elle est activée (après un retour arrière qui l'avait laissée
arrêtée, par exemple). Le retour arrière arrête socket et service avant de remettre les fichiers,
puis relance la socket (`--no-block`) si la version remise la connaît et qu'elle est activée ; une
version qui ne la connaît pas la laisse arrêtée.

## nabz-wifi et la mise à jour

Chaque version contient nabz-wifi ; la mise à jour remplace son binaire, son unité et
`/opt/nabz/share/nabz-wifi/bascule.sh`, pose `/etc/nabz-wifi.conf` (600) si elle manque et ne
l'écrase jamais. Elle **ne bascule jamais** de comitup à nabz-wifi d'elle-même :

- **nabz-wifi activé** (bascule déjà faite) : il est redémarré après tous les autres services et
  après nginx, puis contrôlé comme eux (actif à chaque mesure, `NRestarts`). Le redémarrage ne
  coupe pas le Wi-Fi par lequel passe souvent la mise à jour : arrêté, nabz-wifi laisse le réseau
  tel quel ; relancé, il trouve la connexion active et ne fait que la surveiller.
- **comitup en place** : les fichiers sont posés, rien n'est activé ni démarré (le journal le
  dit). La bascule reste à la main, le lapin connecté : `/opt/nabz/share/nabz-wifi/bascule.sh
  activer` (voir [nabz-wifi/README.md](../../nabz-rs/nabz-wifi/README.md)).

Le contrôle ne regarde jamais le réseau : les processus (actifs, `NRestarts`) et l'interface en
local (`http://127.0.0.1/`). Une brève reconnexion du Wi-Fi ne fait donc pas revenir en arrière :
nabz-wifi reste actif pendant ce temps, attend 30 s que NetworkManager se reconnecte, et
n'arrête nginx (ce qui ferait échouer la requête) qu'en point d'accès, après la recherche et
l'essai des réseaux connus, d'ordinaire après la fin du contrôle. Une coupure longue au même
moment peut faire revenir en arrière, sans danger. Un nabz-wifi qui plante en boucle fait
revenir en arrière : mieux vaut l'ancien qu'un lapin qui ne saurait plus ouvrir son point
d'accès. Le retour arrière remet l'ancien binaire et l'ancienne unité, et la configuration
telle qu'elle était (retirée si la version défaite l'avait créée).

## Signature des versions

Chaque version publiée porte `SHA256SUMS.sig`, la signature Ed25519 de son `SHA256SUMS`.

- **Signature** : sur le PC de celui qui publie, jamais en CI (la clé privée ne le quitte pas),
  par `openssl` 3 (`pkeyutl -sign -rawin`), pas de minisign.
- **Vérification sur le lapin** : par `nabweb-rs verify-signature CLÉ FICHIER SIGNATURE`
  (code 0 si valide, 1 sinon), pas par openssl : l'OpenSSL 1.1.1 de Raspbian 11 n'a pas
  `pkeyutl -rawin` et ne vérifie pas l'Ed25519 en ligne de commande. `nabz-upgrade` emploie le
  `nabweb-rs` et la clé publique **déjà installés** (`/opt/nabz/bin/nabweb-rs`,
  `/opt/nabz/share/nabz-upgrade/signature-versions.pub`), jamais ceux de l'archive
  téléchargée, avant toute extraction ; il refuse une version non signée ou mal signée, et
  aussi quand le `nabweb-rs` installé ne connaît pas encore `verify-signature` : la première
  version signée s'installe à la main (`installer-paquet.sh`, voir
  [Déployer à la main](deployer-a-la-main.md#première-mise-en-place-sur-le-lapin)).
- **Installation neuve** (`install.sh`) : `SHA256SUMS.sig` est obligatoire, vérifié par le
  `nabweb-rs` et la clé publique **de l'archive** elle-même. La confiance repose donc sur cette
  clé : avant de lancer `install.sh`, comparer son empreinte (aussi affichée par `install.sh`)
  avec celle du dépôt public :

  ```sh
  sha256sum share/nabz-upgrade/signature-versions.pub     # dans l'archive déballée
  sha256sum nabz-rs/paquet/signature-versions.pub          # dans le dépôt (ou sa page web)
  ```

Une fois, créer la clé (phrase de passe demandée), la ranger, et mettre la clé publique dans le
dépôt :

```sh
mkdir -p ~/.config/nabz
openssl genpkey -algorithm ed25519 -aes-256-cbc -out ~/.config/nabz/signature-versions.pem
chmod 600 ~/.config/nabz/signature-versions.pem
# Sauvegarde hors du PC (clé USB, gestionnaire de mots de passe) : sans elle, plus de version
# que les lapins acceptent.
openssl pkey -in ~/.config/nabz/signature-versions.pem -pubout -out nabz-rs/paquet/signature-versions.pub
```

Puis, pour chaque version :

1. étiquette `vX.Y.Z` poussée sur le dépôt public : la CI (`github-release.yml`) crée la
   release **en brouillon** avec les archives et `SHA256SUMS` ;
2. sur le PC : `nabz-rs/paquet/signer-version.sh vX.Y.Z` (demande `gh` connecté, OpenSSL 3
   au moins, `sha256sum` ; `NABZ_CLE_SIGNATURE` désigne une autre clé). Il télécharge le brouillon,
   vérifie les sommes, signe, vérifie la signature avec `signature-versions.pub`, joint
   `SHA256SUMS.sig` et publie le brouillon. Les lapins la voient alors ;
3. si l'image de carte SD est fabriquée (`github-image.yml`, une fois activé) : quand elle est
   jointe à la release, `nabz-rs/paquet/signer-version.sh --image vX.Y.Z` (ou `… armv7`) télécharge l'image,
   vérifie sa somme, signe son `.sha256` et joint `.sha256.sig` (docs/installation.md,
   « Vérifier l'image »).

Changer de clé : la nouvelle clé publique doit d'abord arriver sur les lapins dans une version
signée par l'ancienne.
