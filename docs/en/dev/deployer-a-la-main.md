**English** · [Français](../../dev/deployer-a-la-main.md)

# Deploying by hand

For whoever installs nabz piece by piece on a rabbit, without a whole release: the first setup
of `nabz-upgrade`, the PostgreSQL settings, and moving a rabbit from pynab to nabz, binary by
binary. Once `nabz-upgrade` is in place, the Upgrade section of the System page installs a
whole release (see [Publishing a release](publier.md)). Paths are those of the repository's
`nabz-rs/` folder; the commands run as root on the rabbit, unless stated otherwise.

[Back to contents](README.md)

## First setup on the rabbit

Previously, the Upgrade page ran pynab's `upgrade.sh`. Copy `paquet/nabz-upgrade`,
`paquet/signature-versions.pub`, `paquet/nabz-upgrade-reprise.service`,
`nabweb-rs/nabweb-upgrade.service`, `nabweb-rs/nabweb.sudoers` and
`nabweb-rs/nabweb-volume.sudoers`, then, as root:

```sh
install -m 755 nabz-upgrade /opt/nabz/bin/nabz-upgrade
install -d /opt/nabz/share/nabz-upgrade
install -m 644 signature-versions.pub /opt/nabz/share/nabz-upgrade/signature-versions.pub
install -m 644 nabweb-upgrade.service nabz-upgrade-reprise.service /etc/systemd/system/
visudo -c -f nabweb.sudoers && install -m 440 nabweb.sudoers /etc/sudoers.d/nabweb
# The volume rule has its own file: only if the tool belongs to root alone (root, no w
# for group or others, its folder too).
ls -ld /usr/local/sbin /usr/local/sbin/nabz-volume
visudo -c -f nabweb-volume.sudoers && install -m 440 nabweb-volume.sudoers /etc/sudoers.d/nabweb-volume
systemctl daemon-reload && systemctl enable nabz-upgrade-reprise.service
/opt/nabz/bin/nabz-upgrade verifier     # installed version and latest published one
```

Without `/opt/nabz/VERSION`, the installed version counts as 0.0.0. The rabbit's `nabweb-rs`
must know `verify-signature`: otherwise `nabz-upgrade` refuses every release ("nabweb-rs
installé trop ancien"), and the first signed release is installed by hand, after verifying its
`SHA256SUMS.sig` with the archive's `nabweb-rs` (as root, in the unpacked folder, the
published files in the parent folder):

```sh
./bin/nabweb-rs verify-signature /opt/nabz/share/nabz-upgrade/signature-versions.pub ../SHA256SUMS ../SHA256SUMS.sig &&
  (cd .. && sha256sum -c --ignore-missing SHA256SUMS) && sha256sum -c --quiet SHA256SUMS &&
  ./installer-paquet.sh . && /opt/nabz/bin/nabweb-rs migrate &&
  systemctl restart nabd-rs nabz && systemctl stop nabweb && systemctl reload nginx
```

The following ones go through the Upgrade section of the System page. Rollback: remove
`/etc/systemd/system/nabweb-upgrade.service` (pynab's, in `/lib`, takes over again),
`systemctl disable nabz-upgrade-reprise.service`, and restore the old `/etc/sudoers.d/nabweb`
(remove `/etc/sudoers.d/nabweb-volume`).

## PostgreSQL: settings for the Pi Zero

PostgreSQL's default settings target a server (128 MB of buffers, 100 connections,
replication ready). [`paquet/postgresql-nabz.conf`](../../../nabz-rs/paquet/postgresql-nabz.conf) scales them
down to the rabbit's size: 16 MB of buffers, 20 connections, no replication (`wal_level =
minimal`, and since 1.17.0 `max_logical_replication_workers = 0`: one process less),
checkpoints every 15 minutes and autovacuum every 10 minutes, for fewer writes to the SD card.
Data safety does not change (`fsync` and `synchronous_commit` keep their values). Each value is
commented in the file.

`install.sh` installs it on a new rabbit. The package does not touch it: on an existing rabbit,
or to take a new version of the file (the one of 1.17.0, for instance), as root:

```sh
D=$(ls -d /etc/postgresql/*/main/conf.d)
install -m 644 -o postgres -g postgres postgresql-nabz.conf "$D/nabz.conf"
systemctl restart postgresql      # nabz loses its connection and restarts by itself within 5 s
runuser -u postgres -- psql -At -c 'show shared_buffers' -c 'show wal_level'   # 16MB, minimal
```

Measured on a rabbit (9.5 MB database): PostgreSQL goes from 25.4 to 18.1 MB of actual memory
(PSS, shared memory counted once), the system's shared memory from 22 to 14 MB.
Rollback: delete `"$D/nabz.conf"` and `systemctl restart postgresql`.

Since 1.17.0, PostgreSQL starts without `pg_ctlcluster` (about 13 s less expected on a
Pi Zero W): the generator
[`paquet/nabz-postgresql-generator`](../../../nabz-rs/paquet/nabz-postgresql-generator), put by the
package in `/etc/systemd/system-generators`, overrides the unit of each cluster (see
[Boot time](demarrage.md#1170)). Its log is then in `journalctl -u postgresql@17-main`, no longer in
`/var/log/postgresql`. Rollback: delete the generator, then `systemctl daemon-reload` and
`systemctl restart postgresql`.

## PostgreSQL: from "trust" to "peer" on an existing rabbit

`install.sh` sets new rabbits' access to "peer": only the system users nabz, nabweb and root
(map `nabz` in `pg_ident.conf`) get into the `pynab` role, in the databases `pynab` and
`pynab_restore` (that of a restoration of nabzctl in progress), through the local socket, as nabz,
nabd-rs and nabweb-rs do (`host=/var/run/postgresql user=pynab dbname=pynab`). A rabbit
installed with pynab is in `local all all trust`. To switch it to "peer" (not done
automatically, to be done by hand once Python is removed, as root):

```sh
H=$(ls /etc/postgresql/*/main/pg_hba.conf); I=$(ls /etc/postgresql/*/main/pg_ident.conf)
cp "$H" "$H.trust"
sed -i '1i local   pynab,pynab_restore   pynab   peer map=nabz' "$H"
printf 'nabz nabz pynab\nnabz nabweb pynab\nnabz root pynab\n' >> "$I"
sed -i -E 's/^(local +all +all +)trust$/\1peer/' "$H"
systemctl reload postgresql
runuser -u nabz -- psql -U pynab -c 'select 1' pynab        # must answer
runuser -u nabweb -- psql -U pynab -c 'select 1' pynab
systemctl restart nabz nabd-rs && systemctl stop nabweb     # then open the interface
```

Rollback: `cp "$H.trust" "$H"`, remove the three lines from `pg_ident.conf`, `systemctl reload
postgresql`.

## Deploying

The manual steps for moving a rabbit from pynab to nabz, before `nabz-upgrade`; once that is in
place, it is the Upgrade section of the System page that installs a whole release (see [Publishing a release](publier.md)).
After 0.1.3, the repository's units (`nabz.service`…) expect the data in `/opt/nabz/donnees`:
on a rabbit whose data is still in `/opt/pynab`, first move it by installing an archive, whose
`installer-paquet.sh` does the move (see "First setup on the rabbit"); the paths below are those
after the move. This section puts the binaries, their units, the nabboot shutdown hook and the
voice command model onto the rabbit, into `/opt/nabz/bin/`, `/opt/nabz/share/kws/`,
`/etc/systemd/system/` and `/lib/systemd/system-shutdown/`. The rabbit has neither `scp` nor
`sftp`: from the server (in `nabz-rs/`), copy the nine files into the rabbit's `/tmp/nabz/`,
then compare the checksums:

```sh
L=root@lapin.local                                      # the rabbit (adapt)
R=target/arm-unknown-linux-musleabihf/release
F="$R/nabz $R/nabd-rs $R/nabz-kws nabz.service nabd-rs/nabd-rs.service nabd-rs/nabboot.service nabd-rs/nabboot.shutdown kws/modele/kws-v1.onnx kws/modele/kws-v1.json"
ssh $L 'mkdir -p /tmp/nabz'
for f in $F; do
  ssh $L "cat > /tmp/nabz/$(basename $f)" < $f
done
sha256sum $F | sed 's|  .*/|  |'                        # short names, as on the rabbit
ssh $L 'cd /tmp/nabz && sha256sum nabz nabd-rs nabz-kws nabz.service nabd-rs.service nabboot.service nabboot.shutdown kws-v1.onnx kws-v1.json'
```

The following commands are run as root on the rabbit, in `/tmp/nabz/`.

### nabz

Run by `nabz.service` (in `/etc/systemd/system`) as the system user `nabz`, with systemd
hardening (read-only system, no new privileges…). `nabz check` checks PostgreSQL, nabd and
HTTPS. First installation:

```sh
cd /tmp/nabz
/usr/sbin/useradd --system --no-create-home --home-dir /nonexistent --shell /usr/sbin/nologin nabz
install -d /opt/nabz/bin
install -m 755 nabz /opt/nabz/bin/nabz
install -m 644 nabz.service /etc/systemd/system/
systemctl daemon-reload
chown -R nabz:nabz /opt/nabz/donnees/nabmessagesd/sounds/nabmessagesd/received \
                   /opt/nabz/donnees/nabbirthdayd/sounds/nabbirthdayd/voices
# The podcast episodes: written by nabz alone.
install -d -o nabz -g nabz /opt/nabz/donnees/nabpodcastd/sounds/nabpodcastd/episodes
# The Piper voice of the rabbit's language (1.23.0): downloaded by nabz.
install -d -o nabz -g nabz /opt/nabz/donnees/voix-piper
# The replaced Python daemons: stopped, masked, units removed (no more switch).
S="nabtelegramd nabmessagesd nabbirthdayd nabclockd nabweatherd nabairqualityd nabtaichid nabsurprised nabradio nabwebhook nabiftttd nab8balld nabbookd nabmastodond"
systemctl disable --now $S; systemctl mask $S
for s in $S; do rm -f /lib/systemd/system/$s.service; done
systemctl enable --now nabz
```

### nabd-rs

Run by `nabd-rs.service` as root (access to `/dev/mem` for the LEDs, to GPIO, to the ears, to
the NFC reader, and system shutdown). It replaces `nabd.service` and `nabd.socket`
(Conflicts=):

```sh
cd /tmp/nabz
install -d /opt/nabz/bin
install -m 755 nabd-rs /opt/nabz/bin/nabd-rs
install -m 644 nabd-rs.service /etc/systemd/system/
systemctl daemon-reload
systemctl disable nabd.service nabd.socket
systemctl enable --now nabd-rs          # stops nabd and nabd.socket
```

### nabboot

Replaces the Python unit of the same name (the one in `/etc` masks the one in `/lib`) and the
shutdown script `nabboot.py`:

```sh
cd /tmp/nabz
install -m 644 nabboot.service /etc/systemd/system/nabboot.service
install -m 755 nabboot.shutdown /lib/systemd/system-shutdown/nabboot
rm -f /lib/systemd/system-shutdown/nabboot.py
systemctl daemon-reload && systemctl enable nabboot
```

Rollback: `rm /etc/systemd/system/nabboot.service /lib/systemd/system-shutdown/nabboot`,
restore `nabboot.py` (`python` branch) and `systemctl daemon-reload`.

### nabz-wifi

Run by `nabz-wifi.service` as root, like comitup, which it replaces (Conflicts=). Its files do
not go through `/tmp/nabz/` but through `/root/nabz-wifi/` (reserved to root), with their
checksums (`SHA256SUMS`), which `bascule.sh` verifies before installing anything. From the
server, with `L` and `R` as above:

```sh
F_WIFI="$R/nabz-wifi nabz-wifi/nabz-wifi.service nabz-wifi/nabz-wifi.conf nabz-wifi/bascule.sh"
ssh $L 'install -d -m 700 /root/nabz-wifi'
for f in $F_WIFI; do
  ssh $L "cat > /root/nabz-wifi/$(basename $f)" < $f
done
sha256sum $F_WIFI | sed 's|  .*/|  |' | ssh $L 'cat > /root/nabz-wifi/SHA256SUMS'
```

On a rabbit where `nabz-upgrade` has already installed nabz-wifi, nothing to copy: the switch
is `/opt/nabz/share/nabz-wifi/bascule.sh activer`. Otherwise, the switch is done with the
rabbit connected, by `/root/nabz-wifi/bascule.sh installer` (comitup is disabled, not
uninstalled), and the rollback by
`/opt/nabz/share/nabz-wifi/bascule.sh retour`: see
[nabz-wifi/README.en.md](../../../nabz-rs/nabz-wifi/README.en.md), with troubleshooting for an unreachable
rabbit.

### Voice commands (nabz-kws)

Optional: without these files, nabd-rs works without voice commands (see
[kws/README.en.md](../../../nabz-rs/kws/README.en.md)). nabd-rs looks for them at startup:

```sh
cd /tmp/nabz
install -d /opt/nabz/bin /opt/nabz/share/kws
install -m 755 nabz-kws /opt/nabz/bin/nabz-kws
install -m 644 kws-v1.onnx /opt/nabz/share/kws/kws.onnx
install -m 644 kws-v1.json /opt/nabz/share/kws/kws.json
/opt/nabz/bin/nabz-kws listen < /dev/null   # one JSON line, silence class
systemctl restart nabd-rs
```

Back to the Python nabd, if it is still installed:

```sh
systemctl disable --now nabd-rs && systemctl enable --now nabd.socket nabd.service
```

Updating an already installed binary: `install -m 755` as above, then
`systemctl daemon-reload` (if the unit changed) and `systemctl restart nabz` or `nabd-rs`.

`nabz` exits when nabd closes the connection and systemd restarts it: nothing to do on its
side.
