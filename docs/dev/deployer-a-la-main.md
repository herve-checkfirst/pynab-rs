[English](../en/dev/deployer-a-la-main.md) · **Français**

# Déployer à la main

Pour qui pose nabz pièce par pièce sur un lapin, sans passer par une version entière : la
première mise en place de `nabz-upgrade`, les réglages de PostgreSQL, et le passage d'un lapin
de pynab à nabz, binaire par binaire. Une fois `nabz-upgrade` en place, c'est la section Mise à
jour de la page Système qui pose une version entière (voir [Publier une version](publier.md)).
Les chemins sont ceux du dossier `nabz-rs/` du dépôt ; les commandes se lancent en root sur le
lapin, sauf mention contraire.

[Retour au sommaire](README.md)

## Première mise en place sur le lapin

Avant, la page Mise à jour lançait `upgrade.sh` de pynab. Copier `paquet/nabz-upgrade`,
`paquet/signature-versions.pub`, `paquet/nabz-upgrade-reprise.service`,
`nabweb-rs/nabweb-upgrade.service`, `nabweb-rs/nabweb.sudoers` et
`nabweb-rs/nabweb-volume.sudoers`, puis, en root :

```sh
install -m 755 nabz-upgrade /opt/nabz/bin/nabz-upgrade
install -d /opt/nabz/share/nabz-upgrade
install -m 644 signature-versions.pub /opt/nabz/share/nabz-upgrade/signature-versions.pub
install -m 644 nabweb-upgrade.service nabz-upgrade-reprise.service /etc/systemd/system/
visudo -c -f nabweb.sudoers && install -m 440 nabweb.sudoers /etc/sudoers.d/nabweb
# La règle du volume a son fichier : seulement si l'outil est à root seul (root, pas de w
# pour le groupe ni les autres, son dossier aussi).
ls -ld /usr/local/sbin /usr/local/sbin/nabz-volume
visudo -c -f nabweb-volume.sudoers && install -m 440 nabweb-volume.sudoers /etc/sudoers.d/nabweb-volume
systemctl daemon-reload && systemctl enable nabz-upgrade-reprise.service
/opt/nabz/bin/nabz-upgrade verifier     # version installée et dernière publiée
```

Sans `/opt/nabz/VERSION`, la version installée compte pour 0.0.0. Le `nabweb-rs` du lapin doit
connaître `verify-signature` : sinon `nabz-upgrade` refuse toute version (« nabweb-rs installé
trop ancien »), et la première version signée s'installe à la main, après vérification de son
`SHA256SUMS.sig` par le `nabweb-rs` de l'archive (en root, dans le dossier déballé, les
fichiers publiés dans le dossier parent) :

```sh
./bin/nabweb-rs verify-signature /opt/nabz/share/nabz-upgrade/signature-versions.pub ../SHA256SUMS ../SHA256SUMS.sig &&
  (cd .. && sha256sum -c --ignore-missing SHA256SUMS) && sha256sum -c --quiet SHA256SUMS &&
  ./installer-paquet.sh . && /opt/nabz/bin/nabweb-rs migrate &&
  systemctl restart nabd-rs nabz && systemctl stop nabweb && systemctl reload nginx
```

Les suivantes passent par la section Mise à jour de la page Système. Retour : retirer
`/etc/systemd/system/nabweb-upgrade.service` (celle de pynab, dans `/lib`, reprend),
`systemctl disable nabz-upgrade-reprise.service`, et remettre l'ancien `/etc/sudoers.d/nabweb`
(retirer `/etc/sudoers.d/nabweb-volume`).

## PostgreSQL : réglages pour le Pi Zero

Les réglages par défaut de PostgreSQL visent un serveur (128 Mo de tampons, 100 connexions,
réplication prête). [`paquet/postgresql-nabz.conf`](../../nabz-rs/paquet/postgresql-nabz.conf) les ramène à
la taille du lapin : 16 Mo de tampons, 20 connexions, pas de réplication (`wal_level =
minimal`, et depuis la 1.17.0 `max_logical_replication_workers = 0` : un processus de moins),
points de reprise toutes les 15 minutes et entretien automatique toutes les 10
minutes, pour moins d'écritures sur la carte SD. La sûreté des données ne change pas (`fsync`
et `synchronous_commit` gardent leurs valeurs). Chaque valeur est commentée dans le fichier.

`install.sh` le pose sur un lapin neuf. Le paquet n'y touche pas : sur un lapin existant, ou
pour prendre une nouvelle version du fichier (celle de la 1.17.0, par exemple), en root :

```sh
D=$(ls -d /etc/postgresql/*/main/conf.d)
install -m 644 -o postgres -g postgres postgresql-nabz.conf "$D/nabz.conf"
systemctl restart postgresql      # nabz perd sa connexion et redémarre seul en 5 s
runuser -u postgres -- psql -At -c 'show shared_buffers' -c 'show wal_level'   # 16MB, minimal
```

Mesuré sur un lapin (base de 9,5 Mo) : PostgreSQL passe de 25,4 à 18,1 Mo de mémoire réelle
(PSS, la mémoire partagée comptée une fois), la mémoire partagée du système de 22 à 14 Mo.
Retour : supprimer `"$D/nabz.conf"` et `systemctl restart postgresql`.

Depuis la 1.17.0, PostgreSQL démarre sans `pg_ctlcluster` (environ 13 s de moins attendues sur
un Pi Zero W) : le générateur
[`paquet/nabz-postgresql-generator`](../../nabz-rs/paquet/nabz-postgresql-generator), posé par
le paquet dans `/etc/systemd/system-generators`, surcharge l'unité de chaque cluster (voir
[Le temps de démarrage](demarrage.md#1170)). Son journal est alors dans
`journalctl -u postgresql@17-main`, plus dans `/var/log/postgresql`. Retour : supprimer le
générateur, puis `systemctl daemon-reload` et `systemctl restart postgresql`.

## PostgreSQL : de « trust » à « peer » sur un lapin existant

`install.sh` règle l'accès des lapins neufs en « peer » : seuls les utilisateurs du système
nabz, nabweb et root (carte `nabz` de `pg_ident.conf`) entrent dans le rôle `pynab`, dans les
bases `pynab` et `pynab_restore` (celle d'une restauration de nabzctl en cours), par la socket
locale, comme le font nabz, nabd-rs et nabweb-rs (`host=/var/run/postgresql
user=pynab dbname=pynab`). Un lapin installé avec pynab est en `local all all trust`. Pour le
passer en « peer » (non fait automatiquement, à faire à la main une fois Python retiré, en
root) :

```sh
H=$(ls /etc/postgresql/*/main/pg_hba.conf); I=$(ls /etc/postgresql/*/main/pg_ident.conf)
cp "$H" "$H.trust"
sed -i '1i local   pynab,pynab_restore   pynab   peer map=nabz' "$H"
printf 'nabz nabz pynab\nnabz nabweb pynab\nnabz root pynab\n' >> "$I"
sed -i -E 's/^(local +all +all +)trust$/\1peer/' "$H"
systemctl reload postgresql
runuser -u nabz -- psql -U pynab -c 'select 1' pynab        # doit répondre
runuser -u nabweb -- psql -U pynab -c 'select 1' pynab
systemctl restart nabz nabd-rs && systemctl stop nabweb     # puis ouvrir l'interface
```

Retour : `cp "$H.trust" "$H"`, retirer les trois lignes de `pg_ident.conf`, `systemctl reload
postgresql`.

## Déployer

Les étapes à la main du passage d'un lapin de pynab à nabz, avant `nabz-upgrade` ; une fois
celui-ci en place, c'est la section Mise à jour de la page Système qui pose une version entière
(voir [Publier une version](publier.md)).
Après la 0.1.3, les unités du dépôt (`nabz.service`…) attendent les données dans
`/opt/nabz/donnees` : sur un lapin dont les données sont encore dans `/opt/pynab`, les déménager
d'abord en posant une archive, dont `installer-paquet.sh` fait le déménagement (voir « Première
mise en place sur le lapin ») ; les chemins ci-dessous sont ceux d'après. Cette section pose sur
le lapin les binaires, leurs unités, le crochet d'arrêt de nabboot et le modèle des commandes
vocales, dans `/opt/nabz/bin/`, `/opt/nabz/share/kws/`, `/etc/systemd/system/` et
`/lib/systemd/system-shutdown/`. Le lapin n'a ni `scp` ni `sftp` : depuis le serveur (dans
`nabz-rs/`), copier les neuf fichiers dans `/tmp/nabz/` du lapin, puis comparer les empreintes :

```sh
L=root@lapin.local                                      # le lapin (à adapter)
R=target/arm-unknown-linux-musleabihf/release
F="$R/nabz $R/nabd-rs $R/nabz-kws nabz.service nabd-rs/nabd-rs.service nabd-rs/nabboot.service nabd-rs/nabboot.shutdown kws/modele/kws-v1.onnx kws/modele/kws-v1.json"
ssh $L 'mkdir -p /tmp/nabz'
for f in $F; do
  ssh $L "cat > /tmp/nabz/$(basename $f)" < $f
done
sha256sum $F | sed 's|  .*/|  |'                        # noms courts, comme sur le lapin
ssh $L 'cd /tmp/nabz && sha256sum nabz nabd-rs nabz-kws nabz.service nabd-rs.service nabboot.service nabboot.shutdown kws-v1.onnx kws-v1.json'
```

Les commandes suivantes se lancent en root sur le lapin, dans `/tmp/nabz/`.

### nabz

Lancé par `nabz.service` (dans `/etc/systemd/system`) sous l'utilisateur système `nabz`, avec un
durcissement systemd (système en lecture seule, pas de nouveaux privilèges…). `nabz check`
vérifie PostgreSQL, nabd et HTTPS. Première installation :

```sh
cd /tmp/nabz
/usr/sbin/useradd --system --no-create-home --home-dir /nonexistent --shell /usr/sbin/nologin nabz
install -d /opt/nabz/bin
install -m 755 nabz /opt/nabz/bin/nabz
install -m 644 nabz.service /etc/systemd/system/
systemctl daemon-reload
chown -R nabz:nabz /opt/nabz/donnees/nabmessagesd/sounds/nabmessagesd/received \
                   /opt/nabz/donnees/nabbirthdayd/sounds/nabbirthdayd/voices
# Les épisodes des podcasts : écrits par nabz seul.
install -d -o nabz -g nabz /opt/nabz/donnees/nabpodcastd/sounds/nabpodcastd/episodes
# La voix Piper de la langue du lapin (1.23.0) : téléchargée par nabz.
install -d -o nabz -g nabz /opt/nabz/donnees/voix-piper
# Les démons Python remplacés : arrêtés, masqués, unités retirées (plus d'interrupteur).
S="nabtelegramd nabmessagesd nabbirthdayd nabclockd nabweatherd nabairqualityd nabtaichid nabsurprised nabradio nabwebhook nabiftttd nab8balld nabbookd nabmastodond"
systemctl disable --now $S; systemctl mask $S
for s in $S; do rm -f /lib/systemd/system/$s.service; done
systemctl enable --now nabz
```

### nabd-rs

Lancé par `nabd-rs.service` en root (accès à `/dev/mem` pour les LED, au GPIO, aux oreilles, au
lecteur NFC, et arrêt du système). Il remplace `nabd.service` et `nabd.socket` (Conflicts=) :

```sh
cd /tmp/nabz
install -d /opt/nabz/bin
install -m 755 nabd-rs /opt/nabz/bin/nabd-rs
install -m 644 nabd-rs.service /etc/systemd/system/
systemctl daemon-reload
systemctl disable nabd.service nabd.socket
systemctl enable --now nabd-rs          # arrête nabd et nabd.socket
```

### nabboot

Remplace l'unité Python du même nom (celle de `/etc` masque celle de `/lib`) et le script
d'arrêt `nabboot.py` :

```sh
cd /tmp/nabz
install -m 644 nabboot.service /etc/systemd/system/nabboot.service
install -m 755 nabboot.shutdown /lib/systemd/system-shutdown/nabboot
rm -f /lib/systemd/system-shutdown/nabboot.py
systemctl daemon-reload && systemctl enable nabboot
```

Retour : `rm /etc/systemd/system/nabboot.service /lib/systemd/system-shutdown/nabboot`, remettre
`nabboot.py` (branche `python`) et `systemctl daemon-reload`.

### nabz-wifi

Lancé par `nabz-wifi.service` en root, comme comitup, qu'il remplace (Conflicts=). Ses
fichiers ne passent pas par `/tmp/nabz/` mais par `/root/nabz-wifi/` (réservé à root), avec
leurs empreintes (`SHA256SUMS`), que `bascule.sh` vérifie avant d'installer quoi que ce soit.
Depuis le serveur, avec `L` et `R` comme ci-dessus :

```sh
F_WIFI="$R/nabz-wifi nabz-wifi/nabz-wifi.service nabz-wifi/nabz-wifi.conf nabz-wifi/bascule.sh"
ssh $L 'install -d -m 700 /root/nabz-wifi'
for f in $F_WIFI; do
  ssh $L "cat > /root/nabz-wifi/$(basename $f)" < $f
done
sha256sum $F_WIFI | sed 's|  .*/|  |' | ssh $L 'cat > /root/nabz-wifi/SHA256SUMS'
```

Sur un lapin dont `nabz-upgrade` a déjà posé nabz-wifi, rien à copier : la bascule est
`/opt/nabz/share/nabz-wifi/bascule.sh activer`. Sinon, la bascule se fait le lapin connecté,
par `/root/nabz-wifi/bascule.sh installer` (comitup est désactivé, pas désinstallé), et le
retour par
`/opt/nabz/share/nabz-wifi/bascule.sh retour` : voir
[nabz-wifi/README.md](../../nabz-rs/nabz-wifi/README.md), avec le dépannage d'un lapin injoignable.

### Commandes vocales (nabz-kws)

Facultatives : sans ces fichiers, nabd-rs fonctionne sans commandes vocales (voir
[kws/README.md](../../nabz-rs/kws/README.md)). nabd-rs les cherche à son démarrage :

```sh
cd /tmp/nabz
install -d /opt/nabz/bin /opt/nabz/share/kws
install -m 755 nabz-kws /opt/nabz/bin/nabz-kws
install -m 644 kws-v1.onnx /opt/nabz/share/kws/kws.onnx
install -m 644 kws-v1.json /opt/nabz/share/kws/kws.json
/opt/nabz/bin/nabz-kws listen < /dev/null   # une ligne JSON, classe silence
systemctl restart nabd-rs
```

Retour au nabd Python, s'il est encore installé :

```sh
systemctl disable --now nabd-rs && systemctl enable --now nabd.socket nabd.service
```

Mise à jour d'un binaire déjà installé : `install -m 755` comme ci-dessus, puis
`systemctl daemon-reload` (si l'unité a changé) et `systemctl restart nabz` ou `nabd-rs`.

`nabz` quitte quand nabd ferme la connexion et systemd le relance : rien à faire de son côté.
