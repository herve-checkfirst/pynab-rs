**English** · [Français](../../dev/publier.md)

# Publishing a release

For maintainers: publishing a release, what its package holds, how the rabbit updates itself,
and the signature. Paths are those of the `nabz-rs/` folder, unless stated otherwise. The
manual steps on a rabbit (first setup of `nabz-upgrade`, PostgreSQL, binaries installed one by
one) are in [Deploying by hand](deployer-a-la-main.md).

[Back to contents](README.md)

## In short

1. **The version**: the number in the `Cargo.toml` of every crate of the workspace (and the
   root one, `[workspace.package]`), in `applis/sudoku/Cargo.toml` and its `manifeste.json`,
   then `Cargo.lock` (`./build.sh build --workspace` updates it); a commit of its own. The version
   examples of the documentation follow: messages of the update
   ([mise-a-jour.md](../mise-a-jour.md)), command building the image
   ([compilation.md](../compilation.md)), in French and in English.
2. **The release notes**: write them in [docs/versions.md](../../versions.md) and
   [docs/en/versions.md](../versions.md), aligned.
3. **The battery** passes, once, on the final version: `nabz-rs/batterie.sh` if the release
   publishes an image, otherwise `nabz-rs/batterie.sh --sans-image` (see
   [The battery](batterie.md)).
4. **The tag** `vX.Y.Z` pushed to the public repository: `github-release.yml` creates the
   release as a draft, without a body (see [Release signing](#release-signing)). Put the notes in
   it: `gh release edit vX.Y.Z --notes-file …`, never an empty body.
5. **The signature**: `paquet/signer-version.sh vX.Y.Z`, on the publisher's PC; the release is
   then published, and the rabbits see it.
6. **The SD card image**, if it is built: `paquet/signer-version.sh --image vX.Y.Z` (`--image
   vX.Y.Z armv7` for the Zero 2 W one) once the image is attached (see [Building and testing the image](image.md)). Then change the single link
   to the image and the name of its file: [docs/en/installation.md](../installation.md), "Download
   the image", [README.en.md](../../../README.en.md) (and their French versions), and the
   "Download the image" step of the website (`site/index.html`, `site/fr/index.html`).
7. **The website**: its version line, once the release is published (see [The website](#the-website)).

## The package and the update

The rabbit updates itself from the published and signed releases of the public repository,
without Python, git or token. The files are in `paquet/` (the SD card image is in `image/`:
see [image/README.en.md](../../../nabz-rs/image/README.en.md)):

### `fabriquer-paquet.sh VERSION`

The archive `nabz-VERSION-armv6.tar.gz` (folder `nabz-VERSION/`: `bin/` the binaries (`nabz-wifi`
and `nabzctl` included) and `nabz-upgrade`, `share/nabweb/static`, `share/kws`,
`share/nabz-upgrade/signature-versions.pub`, `share/nabz-wifi/` (`bascule.sh` and `nabz-wifi.conf`,
the default configuration), `share/applis/resolv.conf` (the public DNS resolvers of the third-party
services), `systemd/` the units (`nabz-wifi.service` included, and `nabblockly.service.d/nabz.conf`,
the override of NabBlockly's unit for its new folder), `systemd-shutdown/nabboot`, `nginx/nabz`,
`applis/` the third-party applications (each folder `nabz-rs/applis/<name>` that has a manifest:
manifest and program `nabz-<name>`, their units in `systemd/`), `sbin/` the tools (`nabweb-appli`
included, and `nabzctl`, which runs `/opt/nabz/bin/nabzctl`), `sudoers/`, `donnees/` the sounds
added since the data archive (`sons-paquet.txt`), the installation scripts, `VERSION`, `SHA256SUMS`
of the contents), `nabz-donnees-VERSION.tar.gz` (sounds and choreographies of the repository's
`donnees/`, unpacked into `/opt/nabz/donnees` on a new rabbit) and `SHA256SUMS` of both.
Reproducible. Fails without the public key (`signature-versions.pub`). The voice command model
(`kws/modele/kws-v1.onnx` and `.json`, or the `MODELE_KWS` folder) is in the repository since 1.11,
but stays optional: without it, no `share/kws` in the archive ("paquet sans commandes vocales"),
and the update keeps the model already installed on the rabbit. With it, its licence
`LICENCE-MODELE.md` is mandatory, next to the two files: without it, the build fails.

### `installer-paquet.sh`

Installs the contents of an unpacked archive: the sudo rules are checked by visudo first, each file
is written next to its destination then renamed into place, `VERSION` last; the volume tool
`/usr/local/sbin/nabz-volume` (`paquet/nabz-volume`) only if it is missing, the volume rule only if
it is owned by root alone; `/etc/nabz-wifi.conf` (600) only if it does not exist yet, never
overwritten. Enables `nabz-upgrade-reprise.service` and `nabzctl-reprise.service`, nothing else:
neither nabz-wifi nor the third-party applications, which are installed stopped. First, it **moves
the data** still in `/opt/pynab` (rabbits up to 0.1.3) to the data directory `/opt/nabz/donnees`:
the `sounds`, `choreographies` and `etat` folders of each `nab*/`, and the whole of `nabblockly`,
each with `mv` (atomic, permissions kept). Everything is checked before anything is stopped or
moved: same file system, no destination already there (nothing is overwritten), folders to move
(NabBlockly included) modifiable only by root and the owner of `/opt/pynab`. Root never walks the
folders that nabz and nabweb write (received messages, wishes, episodes, `nabchor/`, `nabtags/`).
nabz and nabweb (service and socket) are stopped during the move, and NabBlockly too if it is
running; nabweb's socket is started again (`--no-block`) when the script exits, whether it succeeded
or not, nabz by the caller, and NabBlockly by a transient unit
(`systemd-run … flock /run/nabz-upgrade.lock systemctl start --no-block nabblockly.service`) that
waits for the end of the upgrade, 0.1.3 rollback included: it then starts from the right folder.
Only the absolute links of NabBlockly's release are rewritten (`find -P -xdev … -exec`), and only if
some are left; the sounds and choreographies of the services become root's (as root only); a link
that leads nowhere, a link left in place of a data folder (never moved) and `/opt/pynab` still
written in NabBlockly are reported in the log, without control characters. When run again, it picks
up where it stopped. The Python code stays. It also creates the folders written by nabz and nabweb
(the only list of the package, which the `ReadWritePaths` of `nabz.service` and the
`WRITTEN_FOLDERS` of nabzctl match, compared by a test). `--liste` lists the paths it replaces or
creates, and the data to move at their current location (`/opt/pynab/…`), after checking that
`/var/backups` has room to copy them (the backup of a `nabz-upgrade` of 0.1.3 or earlier copies
them, and its rollback restores them); `--donnees-pynab` lists the live data still in `/opt/pynab`
(for `retrait-python.sh`).

### `nabz-upgrade`

The update (POSIX sh, as root, run by `nabweb-upgrade.service`): latest release via the API (HTTPS
only), comparison with `/opt/nabz/VERSION`, download, **signature** of `SHA256SUMS` checked by the
installed `nabweb-rs` and public key (`verify-signature`), archive checksum, archive refused if it
contains a link, an absolute path or `..`, checksums of the contents, backup of the current version
in `/var/backups/nabz-<old>` (readable by root only; the last two are kept; the data directory
`/opt/nabz/donnees` is left out, and the rollback never empties it), installation,
`nabweb-rs migrate`, restart of nabd-rs then nabz, nabweb stopped (its socket starts it again on
demand), `nginx -t` and reload, then, last, nabz-wifi if it is enabled (never a switch from comitup:
see below); then 20 s of monitoring (4 checks): nabd-rs, nabz, nabz-wifi if enabled, and
`nabweb.socket` must be active at every check, without any automatic restart (`NRestarts`), and a
request to `http://127.0.0.1/` through nginx must get an answer. Otherwise, it rolls back to the
backup automatically: the data moved by the installation is first moved back to `/opt/pynab` with
`mv` (`ramener`), NabBlockly's links rewritten back, and `tar` never writes in `/opt/pynab`. In
practice, the upgrade that follows 0.1.3 is run by the `nabz-upgrade` of 0.1.3, which does not know
about the move: its backup copies the listed data, and its rollback (which empties `/opt/nabz`)
restores that copy; this script only moves data back when, at boot, it resumes an installation cut
off after it was itself put in place. A marker (`/var/lib/nabz/upgrade-en-cours`) covers an
interrupted installation (power cut, signal): the backup is restored at the next run or at boot
(`nabz-upgrade reprendre`, via `nabz-upgrade-reprise.service`). Only one runs at a time (lock
`/run/nabz-upgrade.lock`, root's alone, which `nabzctl restore` and `nabzctl backup` take too). Log:
`/var/lib/nabz/nabz-upgrade.log` (outside `/var/log`, which DietPi's RAMlog empties every hour;
opened in append mode), ending with "Échec à l'étape n : …" after a failure. `nabz-upgrade verifier`
(without root) gives the installed version and the latest published one (Upgrade section of the
System page).

### `nabz-upgrade-reprise.service`

At boot (without the default dependencies, which made an ordering cycle with `nabweb.socket`; see
`test-systemd.sh`), before nginx, the services (nabz-wifi included), their sockets and NabBlockly:
recreates `/var/log/nginx` (DietPi's RAMlog) and restores the backup of an interrupted update,
then undoes or finishes an update of the system that was cut (`nabz-systeme reprendre`). Replaces
`nabweb-boot.service`.

### `signer-version.sh vX.Y.Z`

On the publisher's PC: signs and publishes the CI draft; with `--image`, then signs the SD card
image's checksum (see "Release signing").

### `signature-versions.pub`

The releases' public key (Ed25519, PEM), shipped in the archive.

### `test-paquet.sh`

The dry run (Docker): version comparison, reproducible archive, update on a throwaway tree with a
fake forge (fake `curl`), fake `systemctl`, `nginx`, `visudo`, `psql` and
`nabweb-rs verify-signature` (simulated with OpenSSL 3), and a throwaway signing key: signature
missing, from another key or of a modified `SHA256SUMS`, installed `nabweb-rs` too old; refused
archives (checksum, truncated, wrong version or folder, link, `..`, http address); rollbacks
(services down or looping, silent interface, `migrate`, visudo, `nginx -t`); package without the
voice command model (the installed model is kept, rollback included); nabz-wifi (files installed,
configuration never overwritten, restarted and checked only if enabled, no switch, rollback with or
without a previous configuration); installation killed then resumed; SIGTERM; two updates at once;
backup rotation; moving the data from a 0.1.3 rabbit whose `nabz-upgrade` is the 0.1.3 one as
released (`essais/nabz-upgrade-0.1.3`): owners, permissions and links kept, NabBlockly's links
rewritten, rollback by the old and by the new `nabz-upgrade`, power cut then resume by either,
half-done move or rollback finished, destination already full (nothing overwritten), data neither
copied nor touched by later updates; `retrait-python.sh` and `export-public.sh` dry runs.

### `test-systemd.sh [UNIT]`

The run under a real systemd (privileged Debian 11 container, systemd 247 as on the rabbit, image
pinned by digest, removed at the end; needs the network): a rabbit at 0.1.3 (units, data in
`/opt/pynab`, NabBlockly enabled, fake nginx and binaries), backup and marker as 0.1.3 makes them,
real installation (`installer-paquet.sh` from a `fabriquer-paquet.sh` archive), then six times a
power cut (`docker kill`) and a boot (`docker start`): resume done, no "ordering cycle" in the
journal, no job left, system "running", NabBlockly started from `/opt/pynab`; then an installation
followed by the 0.1.3 rollback: NabBlockly started afterwards, in `/opt/pynab`. `UNIT` tries another
resume unit: `essais/nabz-upgrade-reprise-0.1.3.service` (the 0.1.3 one) makes it fail.
Then, in a Debian 13 Trixie container with the real PostgreSQL 17 (no network), a rabbit upgraded by
the package: PostgreSQL started by the generator (`Type=notify`, recovery after a power cut during
writes, `pg_ctlcluster`, reload, recreated cluster, second cluster, generator removed then put
back), nabd-rs started before the database then its settings read 10 s after it at most, nabz
without a network with no service failing, nabzctl without `/usr/bin/psql`.

### `install.sh`

Installation of a new rabbit, without Python, from the unpacked archive and the data archive
(signature checked by the archive's `nabweb-rs` and key, checksums): system packages (NetworkManager
included, installed without being started if missing), kernel drivers, users, key, PostgreSQL
("peer" access), programs, `migrate`, data (in `/opt/nabz/donnees`), services, and nabz-wifi enabled
instead of comitup (started immediately if the rabbit is already a Wi-Fi client of NetworkManager,
otherwise at reboot; the rabbit's identifier is generated by nabz-wifi itself). Can be rerun. With
`--image` (in the chroot of the image build): nothing is started, the signature is not checked again
(the build did it), the kernels are those of `/lib/modules`, PostgreSQL is stopped on exit. Tried on
a real rabbit through the image (`--image`); without `--image`, on a rabbit already running, not
yet.

### `nabz-pilotes`, `pilotes.txt`

Under Debian 13 Trixie, the kernel hook (`/etc/kernel/postinst.d` and `header_postinst.d`, installed
from `/opt/nabz/share/nabz-pilotes` by `installer-paquet.sh`) that rebuilds the TagTagTag board's
drivers for each kernel apt installs, and the list of those drivers, each pinned by commit (also
read by `install.sh` and the image build). `--strict`: non-zero exit code on any failure
(`install.sh`). `--aligner` (nabz upgrade, `install.sh`) only rebuilds for the running kernel and
the newest one of each flavour (`sort -V`), the one the Pi will boot. `--strict VERSION` also
builds for a kernel of which only the headers are installed (not the image yet: `nabz-systeme`),
and then sets the `/lib/modules/VERSION/build` link. The image's hook does not rebuild if the mark
of that kernel has the commits of `pilotes.txt` and is newer than its headers.

### `nabz-systeme`, `noyaux.txt`, `nabweb-systeme.service`

The update of the rabbit's system (the kernel), under Debian 13 Trixie; everything is in the
header of `paquet/nabz-systeme`, and the user's path in [Upgrades](../mise-a-jour.md#updating-the-rabbits-system).

- **Hold**: `nabz-systeme bloquer` (run by `installer-paquet.sh`, so at each installation and
  upgrade of nabz, and by the image before its first boot) puts the installed `linux-image-rpi-*`
  and `linux-headers-rpi-*` metapackages on `apt-mark hold`. Never backwards: a kernel already
  ahead stays where it is.
- **`noyaux.txt`** (installed in `/opt/nabz/share/nabz-pilotes`): the validated series (`6.18`).
  A fix of a series of the list is offered; another series waits for a version of nabz.
- **Availability**: the apt hook `/etc/apt/apt.conf.d/80nabz-systeme`
  (`paquet/apt-nabz-systeme.conf`) runs `nabz-systeme noter`, at the lowest priority for the processor and the card (`nice`, `ionice`), after each `apt-get update`;
  `nabz-systeme verifier` (no root, no apt) compares it with the installed kernel and the running
  one, at each display of the System page.
- **Installation**: `nabweb-systeme.service` (sudo rule of fixed words, no argument) runs
  `nabz-systeme installer`: download everything, the headers alone, `nabz-pilotes --strict`, then
  only the image (hold released then set again). Same lock as `nabz-upgrade`
  (`/run/nabz-upgrade.lock`, code 75). A marker (`/var/lib/nabz/systeme-en-cours`) allows resuming
  at boot; the failure is written to `/var/lib/nabz/nabz-systeme-echec`, read by the page
  (`nabweb-rs/src/pages/system_update.rs`).
- **Added packages**: `nabz-systeme ajouter` installs those of the Debian packages of its list
  (`PAQUETS`: `espeak-ng` since 1.23.0) that are missing, nothing else (no argument), after a
  `dpkg --configure -a`; `install.sh` installs them too. If `nabz-systeme manque` finds some,
  `installer-paquet.sh` runs it in a transient unit (`nabz-paquets`, like the restart of
  NabBlockly) that waits for the upgrade lock: after the upgrade, even one made by the
  `nabz-upgrade` of an older version, at the lowest priority for the processor and the card. A
  failure (no Internet, apt busy: `journalctl -u nabz-paquets`) does not undo the upgrade and is
  tried again on its own: while a package is missing, `nabz-systeme noter` (the apt hook, after
  each `apt-get update`, every day and at boot) starts the same unit again. Going back leaves
  the packages.

### `nabz-netplan`

Installed by `installer-paquet.sh` in place of `/usr/sbin/netplan`, diverted by `dpkg-divert` to
`/usr/sbin/netplan.debian` (netplan.io upgrades go there): `netplan generate` without any `.yaml`
file returns 0 at once (Raspberry Pi's NetworkManager runs it at every boot); everything else goes
to the real one. Taken over if the diversion is already there, finished after a power cut, removed
if netplan.io is uninstalled; someone else's diversion or file is never touched. See
[Startup](../demarrage.md).

### `nabz-cle-secrete`

The interface's secret key (`/etc/pynab/secret_key`), generated if missing: by `install.sh`, or at
the first boot of a rabbit flashed with the image.

### `retrait-python.sh`

For a rabbit moved from pynab to nabz: to be run from the unpacked archive folder (it uses
`installer-paquet.sh --donnees-pynab`, the same rule as the move); refuses if an upgrade is running
(same lock), if the database has not been adopted by `nabweb-rs migrate`, if nginx does not serve
the static files from `/opt/nabz`, if `/opt/nabz/donnees` is missing, if live data is left in
`/opt/pynab` (move not done: upgrade nabz first; or a link in place of a data folder, to sort out by
hand) or a link in `/opt/nabz/donnees` points to `/opt/pynab` (checked again just before removing),
reports the files in `/etc` that still mention `/opt/pynab`, states what it will remove (Python
units, and all of `/opt/pynab`: Python code, `venv`, `venv.avant-main`), asks for confirmation
(`--oui` to not ask), keeps the data (`/opt/nabz/donnees`, NabBlockly and its unit included),
`comitup-callback.sh` (alone in `/opt/pynab`) as long as comitup is there or `/etc/nabz-wifi.conf`
calls it, the database; touches nothing nabz-wifi uses (`/var/lib/comitup`, NetworkManager). To be
run by hand, once everything is validated.

### `github-release.yml`

The public repository's workflow (`.github/workflows/release.yml`): on a `v*` tag, tests, ARMv6
binaries, archive, GitHub release **as a draft** with the `GITHUB_TOKEN`.

The API queried by default is
`https://api.github.com/repos/herve-checkfirst/pynab-rs/releases/latest`; another one (HTTPS)
can be set in `/etc/nabz/upgrade.conf` (`releases_url=…`) or by `NABZ_RELEASES_URL`.

Why a shell script rather than Rust: the update chains system commands (`curl`, `sha256sum`,
`tar`, `install`, `systemctl`, `nginx -t`), replaces the Rust binaries themselves, and can be
dry-run like `bascule.sh`. The script reads the API's JSON with `sed` (fields `tag_name` and
`browser_download_url`, common to GitHub and Forgejo) and refuses any tag that is not `X.Y.Z`
or `vX.Y.Z`.

Schema migrations are not rolled back: a version must keep a schema readable by the previous
one (see `nabweb-rs/README.en.md`, "Database schema").

## The website

The project's website, <https://herve-checkfirst.github.io/pynab-rs/> (French under `fr/`), is in
`site/` at the root of the repository: hand-written HTML, one page per language
(`site/index.html`, `site/fr/index.html`, with the same anchors), `site/404.html`, and in
`site/assets/` the style sheet, a small script (the button that stops the rabbit's animation, the
anchor kept when switching language) and the icon. Nothing is loaded from another site. The
animated rabbit is written in each of the two pages (in an `<img>` tag, it would take neither the
theme's colours nor the button): a change to the drawing is made in both.

The fonts are those of the interface: `site/assets/polices/` only holds symbolic links to
`nabweb-rs/static/nabweb/nabz/polices/`, and `site.css` repeats the `@font-face` rules of
`nabz.css`. A font whose name (its hash) changes: change the links and the `@font-face` rules on
both sides.

**Viewing it locally**: `python3 -m http.server -d site 8000`, then `http://localhost:8000/` (the
server follows symbolic links). `404.html` expects to be served under `/pynab-rs/` (its `<base>`
tag): for it, serve a folder holding a `pynab-rs` link to `site/`.

**Putting it online**: `nabz-rs/paquet/github-site.yml` (`.github/workflows/site.yml` of the public
repository), on each push to `main` that touches `site/`, the fonts or the rabbit counter, every day
at 00:40 UTC, and on demand. It copies the site following the links (a broken link stops it), writes
the number of rabbits into it (below), runs a guard (no `releases/latest`, no private IP address
written in full, nothing loaded from another site), then puts it online with the GitHub Pages
actions, pinned by commit. In the public repository, Pages is set to "GitHub Actions". A change of
the website alone goes out without a release: the private repository pushes it to the public one as
it is, provided nothing else changes (no code, no documentation of a feature not yet released); the
rabbit counter (`nabz-rs/paquet/compte-lapins.py`, its test and its dependencies) may go with it.

**The number of rabbits** ("At least 42 rabbits use nabz every day", under the version line):
each page holds its template in an HTML comment, `<!-- lapins : … -->`, on the line after
`class="latest"`, with `{lapins}`, `{jour}` (YYYY-MM-DD) and `{date}` (in words). The workflow
has two jobs. The first one, `compte`, read-only (no right on Pages), runs
`nabz-rs/paquet/compte-lapins.py --nombre`: it reads the events of the count (see [What the
rabbit sends](../envois.md)) on the default relays of the Warren, counts the rabbits of each
relay per day, keeps for each day the median of the relays that answered (a lying relay changes
nothing as long as the others are more numerous; between two relays, the smaller one), then
averages the last 7 complete days (UTC), leaving out a day without any rabbit (relays that lost
it, first days of the count). It only gives this average and the date, and only from 10 to
100,000. The second one, `site`, runs even if the first one fails: it checks these two outputs
(an integer from 10 to 100,000, a YYYY-MM-DD date), then runs `compte-lapins.py --site FOLDER
--lapins N --jour YYYY-MM-DD`, which replaces the comment with the sentence without reading the
relays; otherwise the page stays as it is and the sentence hidden. The number is never written
into the repository, only into what goes online, and the count cannot prevent the publication.
The relays are untrusted data: an event whose `id` is not its own (NIP-01), outside the
requested window or malformed is left out, a page cut at 500 events, a relay cut after 30 s.
The dependencies are pinned by hash in `nabz-rs/paquet/compte-lapins-dependances.txt` (pure
Python wheels). Without options, the tool shows a table per day (boards, versions, relays; each
cell is the median of the relays):

```sh
python3 -m venv /tmp/compte
/tmp/compte/bin/pip install --require-hashes --only-binary :all: --no-deps \
  -r nabz-rs/paquet/compte-lapins-dependances.txt
/tmp/compte/bin/python -I nabz-rs/paquet/compte-lapins.py --jours 14
```

Its tests (`nabz-rs/paquet/test_compte_lapins.py`, with pytest) simulate the relays: none
contacts a real one.

**The version line** ("Latest version 1.19.0, 31 December 2026 · What's new"): one line per
page, found by `class="latest"`, holding the number, the publication date
(`<time datetime="YYYY-MM-DD">`) and the `releases/tag/vX.Y.Z` link. It changes once the release
is published, signed and verified, in both pages, in one commit; never a link to
`releases/latest`.

## Validating a kernel series

A new kernel series (7.1 after 6.18, for instance) only reaches the rabbits through a version of
nabz. **A series is added to `paquet/noyaux.txt` only after the CI has built it and a rabbit has
tried it.**

1. **The CI**: `paquet/test-pilotes-noyaux.sh` (and `github-pilotes-noyaux.yml`, every week)
   builds the four drivers of `pilotes.txt` for the `rpi-<series>.y` branch of each series of
   `noyaux.txt`, and for the two most recent branches of Raspberry Pi: a new series is therefore
   already tried before it is added. To try one by hand: `paquet/test-pilotes-noyaux.sh
   rpi-7.1.y`.
2. **A rabbit**: on a test rabbit, release the hold by hand (`apt-mark unhold linux-image-rpi-v6
   linux-headers-rpi-v6`), install the kernel of the new series, check that `nabz-pilotes` built
   (`/var/lib/nabz/pilotes/<kernel>`), reboot, then try the sound, the ears and a tag. Set the
   hold again: `/opt/nabz/bin/nabz-systeme bloquer`.
3. **The version**: add the series to `noyaux.txt` (one line), note it in
   [versions.md](../../versions.md) and [en/versions.md](../versions.md), and publish. The rabbits
   of that version then offer the new series.

A series is removed from the list only if its drivers no longer build; the rabbits already moved
do not come back from it.

## nabz-bt and the update

Each release holds nabz-bt: its binary, its units (`nabz-bt.socket`, `nabz-bt.service`) and
`/opt/nabz/share/nabz-bt` (`activer-bluetooth.sh` and the udev rule `99-nabz-serial1.rules`).
The update neither enables nor starts anything, installs no package and touches neither DietPi's
blacklist nor udev: `activer-bluetooth.sh`, run by hand once, sets Bluetooth up and enables the
socket (see [docs/en/accueil.md](../accueil.md)); the SD card image runs it at build
time (`activer-bluetooth.sh --image`). A running nabz-bt is stopped before
nabz restarts: its socket starts the new one at the next question, and is started again if it is
enabled (after a rollback that left it stopped, for instance). A rollback stops socket and
service before putting the files back, then starts the socket again (`--no-block`) if the
version put back knows it and it is enabled; a version that does not know it leaves it stopped.

## nabz-wifi and the update

Every release contains nabz-wifi; the update replaces its binary, its unit and
`/opt/nabz/share/nabz-wifi/bascule.sh`, installs `/etc/nabz-wifi.conf` (600) if it is missing
and never overwrites it. It **never switches** from comitup to nabz-wifi by itself:

- **nabz-wifi enabled** (switch already done): it is restarted after all the other services
  and after nginx, then checked like them (active at each check, `NRestarts`). The restart does
  not cut the Wi-Fi the update often goes through: when stopped, nabz-wifi leaves the network
  as it is; when restarted, it finds the active connection and only monitors it.
- **comitup in place**: the files are installed, nothing is enabled or started (the log says
  so). The switch remains manual, with the rabbit connected:
  `/opt/nabz/share/nabz-wifi/bascule.sh activer` (see
  [nabz-wifi/README.en.md](../../../nabz-rs/nabz-wifi/README.en.md)).

The monitoring never looks at the network: the processes (active, `NRestarts`) and the local
interface (`http://127.0.0.1/`). A brief Wi-Fi reconnection therefore does not cause a
rollback: nabz-wifi stays active meanwhile, waits 30 s for NetworkManager to reconnect, and
only stops nginx (which would make the request fail) in access point mode, after scanning and
trying the known networks, usually after the monitoring has ended. A long outage at the same
moment may cause a rollback, harmlessly. A nabz-wifi crashing in a loop causes a rollback:
better the old one than a rabbit that could no longer open its access point. The rollback
restores the old binary and the old unit, and the configuration as it was (removed if the
undone version had created it).

## Release signing

Every published release carries `SHA256SUMS.sig`, the Ed25519 signature of its `SHA256SUMS`.

- **Signing**: on the publisher's PC, never in CI (the private key never leaves it), with
  `openssl` 3 (`pkeyutl -sign -rawin`), no minisign.
- **Verification on the rabbit**: by `nabweb-rs verify-signature CLÉ FICHIER SIGNATURE`
  (exit code 0 if valid, 1 otherwise), not by openssl: Raspbian 11's OpenSSL 1.1.1 lacks
  `pkeyutl -rawin` and cannot verify Ed25519 on the command line. `nabz-upgrade` uses the
  **already installed** `nabweb-rs` and public key (`/opt/nabz/bin/nabweb-rs`,
  `/opt/nabz/share/nabz-upgrade/signature-versions.pub`), never those of the downloaded
  archive, before any extraction; it refuses an unsigned or badly signed release, and also
  when the installed `nabweb-rs` does not yet know `verify-signature`: the first signed
  release is installed by hand (`installer-paquet.sh`, see
  [Deploying by hand](deployer-a-la-main.md#first-setup-on-the-rabbit)).
- **Fresh installation** (`install.sh`): `SHA256SUMS.sig` is mandatory, verified by the
  `nabweb-rs` and public key **of the archive** itself. Trust therefore rests on that key:
  before running `install.sh`, compare its fingerprint (also displayed by `install.sh`) with
  the one in the public repository:

  ```sh
  sha256sum share/nabz-upgrade/signature-versions.pub     # in the unpacked archive
  sha256sum nabz-rs/paquet/signature-versions.pub          # in the repository (or its web page)
  ```

Once, create the key (a passphrase is requested), store it safely, and put the public key in
the repository:

```sh
mkdir -p ~/.config/nabz
openssl genpkey -algorithm ed25519 -aes-256-cbc -out ~/.config/nabz/signature-versions.pem
chmod 600 ~/.config/nabz/signature-versions.pem
# Back it up off the PC (USB stick, password manager): without it, no more releases
# that the rabbits accept.
openssl pkey -in ~/.config/nabz/signature-versions.pem -pubout -out nabz-rs/paquet/signature-versions.pub
```

Then, for each release:

1. `vX.Y.Z` tag pushed to the public repository: the CI (`github-release.yml`) creates the
   release **as a draft** with the archives and `SHA256SUMS`;
2. on the PC: `nabz-rs/paquet/signer-version.sh vX.Y.Z` (requires `gh` logged in, OpenSSL 3
   at least, `sha256sum`; `NABZ_CLE_SIGNATURE` points to another key). It downloads the draft,
   checks the checksums, signs, verifies the signature with `signature-versions.pub`, attaches
   `SHA256SUMS.sig` and publishes the draft. The rabbits then see it;
3. if the SD card image is built (`github-image.yml`, once enabled): when it is attached to the
   release, `nabz-rs/paquet/signer-version.sh --image vX.Y.Z` (or `… armv7`) downloads the image, checks its
   checksum, signs its `.sha256` and attaches `.sha256.sig` (docs/en/installation.md,
   "Checking the image").

Changing the key: the new public key must first reach the rabbits in a release signed by the
old one.
