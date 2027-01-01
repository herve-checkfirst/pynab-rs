**English** · [Français](../mise-a-jour.md)

# Upgrades

The **Upgrade** section of the **System** page of the web interface installs the latest
published version of nabz. It replaces pynab's page, which updated git repositories on the
rabbit: there is no more git or Python on the rabbit, only published, signed and verified
versions.

[Back to contents](README.md)

## The upgrade in the interface

**System** page, **Upgrade** section (the old address `/upgrade/` leads there). It shows:

- the "Installed version";
- the latest published version ("Version … is available"), or "Up to date";
- the date of the last check;
- the "Log of the last upgrade", if there has been one.

The latest published version is checked at most once a day (every ten minutes after an error).
**Check now** asks again right away. Without Internet access, the page says so: "The published
versions cannot be read. Not connected to the internet?"

In the menu, a badge on "System" flags a new version (its number), on every page. The date of
the check says "just now" during the first minute.

**While a new rabbit installs itself** (the SD card image, while DietPi installs itself),
nothing is checked or offered: the buttons are greyed, the page says "Upgrades are possible once
the rabbit has finished its installation."

## Upgrading

1. Click **Upgrade now** (the button only shows when a newer version is published), then
   confirm.
2. The "Upgrade in progress" window shows the current step, out of seven, in the language of
   the interface:
   1. "Looking for the latest version";
   2. "Downloading the new version";
   3. "Checking the new version" (its signature, its checksums, and that it recognizes the
      database);
   4. "Saving the current version";
   5. "Installing the new version";
   6. "Restarting the rabbit's programs";
   7. "Almost done: the rabbit is rebuilding its drivers (sound, ears, tag reader). This can
      take up to 30 minutes: do not unplug it." The new version is already in place. Under
      Debian 13 (the image), if the board's drivers change, the rabbit rebuilds them for the
      next start; otherwise, the step is over in an instant.

   If the new version needs one more system package (espeak-ng for 1.23.0, from the upgrade
   from 1.22 on), the rabbit installs it right after the end of the upgrade, without making it
   wait: a few minutes, only once. If it cannot (no Internet), the upgrade stays done, and it
   tries again by itself later, with the Internet.

   If the installation fails, the window says "Going back to the previous version" while it
   puts the old one back (see [Automatic rollback](#automatic-rollback)).
3. During the restart, the page shows "Web server is restarting", then reloads by itself:
   "Upgrade finished, reloading page".

Allow a few minutes. The rabbit stays plugged in during that time; if the power is cut, see
[Resuming after a power cut](#resuming-after-a-power-cut).

The upgrade replaces the programs, the interface, the voice command model, nabz-wifi and nabz-bt
(the Bluetooth of [Welcome home](accueil.md): it never enables it, see the setup of
Bluetooth). It
does not touch the settings (kept in the database), the choreographies, or the sounds already
on the rabbit, except for the few sounds added since installation (for example the weather
error sounds, see [The added sounds](sons.md)). One exception: the upgrade that follows 0.1.3
moves the data from `/opt/pynab` to `/opt/nabz/donnees` (see [below](#moving-the-data)).

The [third-party applications](applications-tierces.md) delivered with nabz (the Sudoku) are
installed or updated without being started: a stopped application stays stopped, and a started
one has its program restarted on the new version.

## Updating the rabbit's system

On Debian 13 Trixie (the SD card image, since 1.10.0), the Raspberry Pi kernel no longer updates
by itself: the rabbit's drivers (sound, ears, tag reader) are built for a given kernel, and a
kernel of a series they do not know would leave the rabbit silent. The rest of the system (apt,
DietPi) updates as before.

The **Upgrade** section of the **System** page says so, below the upgrade of nabz:

- nothing, when the system is up to date (and on a rabbit on Raspbian 11, which is not
  concerned);
- "Rabbit system update available", with the **Update the rabbit's system** button, for a fix
  of a series this version of nabz knows;
- "Rabbit system update: waiting for a next version of nabz.", without a button, for a new
  series: a version of nabz will open it, once its drivers are checked;
- "Rabbit system update installed: reboot the rabbit to finish.", with **Reboot now**.

What is available comes from the lists of apt, which DietPi refreshes every day: the page
downloads nothing.

**Updating the system.** Click **Update the rabbit's system**, confirm, and allow 10 to 15
minutes on a Pi Zero W. The "Update of the rabbit's system in progress" window shows the step,
out of six:

1. "Looking for the update";
2. "Downloading the update" (everything is downloaded first);
3. "Preparing the drivers";
4. "Checking the drivers (sound, ears, tag reader) with the new system. This takes 10 to 15
   minutes: do not unplug the rabbit." The drivers are built for the new kernel **before** it
   is installed;
5. "Installing the update";
6. "Update installed: it takes effect at the next reboot of the rabbit".

The page reloads and offers **Reboot now**: the new kernel is used from the next start.

**If the drivers do not build**, nothing is installed: the window says "Not possible for now:
putting the rabbit back as it was", and the page "Not possible for now: the rabbit's drivers
(sound, ears, tag reader) are not ready for this update of its system. The rabbit stays as it
is, nothing has changed. A next version of nabz will allow it." The button is no longer offered
for that kernel; it comes back for the next fix.

The other failures are said plainly too, with **Try again**: the download failed (check the
router), apt was already busy with another installation (try again in a few minutes), or the
update was cut.

**One at a time.** The update of the system and the upgrade of nabz never run together, nor
during a restore or the download of a backup: the page refuses and says why.

**Power cut.** A cut during steps 3 or 4 is undone at the next start (the rabbit goes back to how
it was, the page says so); during step 5, the installation is finished at the start, without
network (everything was downloaded). If that is not possible yet, the page says "The update of
the rabbit's system is not finished: reboot the rabbit, it will finish by itself."

**From the command line**, over SSH:

```sh
/opt/nabz/bin/nabz-systeme verifier    # state (no root): etat=a-jour, disponible, attente, redemarrer or absent
/opt/nabz/bin/nabz-systeme installer   # the update (as root)
```

The log is in `/var/lib/nabz/nabz-systeme.log`. The hold is an `apt-mark hold` of the kernel
metapackages (`linux-image-rpi-v6` and `linux-headers-rpi-v6` on a Pi Zero W, `-rpi-v7` on a
Zero 2 W): `apt-mark showhold` lists them. Do not release it by hand.

## Signed versions

Each published version is signed by its author, on his own computer. The rabbit checks this
signature with the public key **already installed** on it, never with the one from the
downloaded archive: an archive modified on the way, or published by someone else, is refused
before being unpacked.

The rabbit then checks:

- the checksum of the archive, then that of each file it contains;
- that the archive contains nothing that could write somewhere other than intended (link,
  absolute path, `..`);
- that the announced version really is the archive's version.

The download addresses are always HTTPS.

## Automatic rollback

Before installing, the rabbit keeps a copy of the current version (the last two copies are
kept, in `/var/backups/`). After installation, it restarts its services and watches them for
20 seconds: each service must stay active without restarting in a loop, and the web interface
must answer (its login page, open even when a password protects the interface).

If something goes wrong, the rabbit **goes back by itself** to the previous version. The page
says so plainly (the details stay in the log, "Échec à l'étape n : …", failed at step n):

- after a refusal at the checks (steps 3 and 4): "The upgrade to version 1.23.0 could not be
  done: the rabbit stayed at version 1.4.0, nothing is lost.";
- after the installation was undone: "… the rabbit went back to version 1.4.0, nothing is
  lost.";
- if going back could not finish: "… and going back to version 1.4.0 is not finished: it will be
  done by itself at the next start of the rabbit."

That version is no longer announced as new (no badge); the button becomes **Try again**. A
successful upgrade, a newer version published, or that version installed another way (by hand)
clears the message.

Without Internet (steps 1 and 2: the router off, a download cut), nothing is recorded: the page
says "The rabbit could not reach the Internet: check that the router is on and connected, then
try again.", and the version stays announced.

Before installing at all, the rabbit asks the new version whether it recognizes its database
(`nabweb-rs migrate --check`, changing nothing): see [Database refused](#database-refused). If
that check could not be done (the database out of reach for now), nothing is installed or
recorded: the page says "The upgrade could not be done. Try again later; the log of the last
upgrade, on this page, tells why."

### Database refused

"Version 1.23.0 does not recognise the database of this rabbit: nothing was installed, the rabbit
stayed at version 1.4.0." This rabbit's database has migrations the new version does not know
(the same number for another one): the case of a rabbit that went through a trial version.
Nothing is lost, the rabbit goes on with its version. Trying again will change nothing: report
it on the repository ("Issues" page), with the log of the upgrade (System page, Upgrade
section).

The database schema, for its part, stays up to date: each version keeps a schema that the
previous one can read.

The data directory (`/opt/nabz/donnees`: sounds, choreographies, remembered tags, podcast
episodes) is neither copied into the backup nor touched by the rollback: only the sounds added
by the undone version are removed from it. One exception, once only:
[moving the data](#moving-the-data), which 0.1.3 copies and undoes if the upgrade fails.

## Moving the data

Up to 0.1.3, the rabbit's data lived in `/opt/pynab`, mixed with pynab's Python code. The
upgrade that follows 0.1.3 moves it to `/opt/nabz/donnees`, once and for all, at the start of
the installation (step 5): the sounds and choreographies of each service, the saved
choreographies, the remembered tags, the podcast episodes, and NabBlockly (whose unit is
overridden for the new path). Nothing changes in use: the same sounds, the same choreographies,
the same settings.

- Each folder is **moved**, not copied (same SD card: a plain rename), with its permissions.
  The sounds and choreographies of the services become root's, as on a new rabbit; the folders
  of nabz and nabweb (received messages, wishes, episodes, saved choreographies, remembered
  tags) and NabBlockly keep their owner. The Python code stays in `/opt/pynab` until
  [Python is removed](installation.md#removing-python).
- Before changing anything, the installation checks that every destination is free, that
  `/opt/pynab` and `/opt/nabz` are on the same file system, and that nobody but root and the
  owner of `/opt/pynab` (dietpi) can modify the folders to move (except those of nabz and
  nabweb), NabBlockly included. A refusal stops the upgrade without changing anything, and the
  log says why; beforehand, `find /opt/pynab/nab*/sounds /opt/pynab/nab*/choreographies
  /opt/pynab/nabblockly -type d -perm /022` must print nothing.
- During the move, nabz and the web interface are stopped (the System page does not answer for
  a few seconds), and so is NabBlockly if it was running. The interface comes back at the end
  of the installation, nabz at step 6, NabBlockly once the upgrade is over, whether it
  succeeded or rolled back: it then starts from the right folder.
- The log reports, without failing, a link in `/opt/nabz/donnees` that no longer leads
  anywhere, a link left in place of a data folder (never moved: to sort out by hand), and
  `/opt/pynab` still written in NabBlockly or in its unit.

### The 0.1.3 backup, and the space it needs

The previous version (0.1.3 or earlier) makes the backup and, if needed, the rollback: its
backup **copies** the data to be moved, and its rollback (which empties `/opt/nabz`) puts it back
in `/opt/pynab` from that copy. So `/var/backups` needs free space: the size of that data and
of `/opt/nabz`, plus a 64 MiB margin, often 300 MB or more. To measure before starting the
upgrade:

```sh
du -shc /opt/pynab/nab*/sounds /opt/pynab/nab*/choreographies /opt/pynab/nab*/etat \
  /opt/pynab/nabblockly /opt/nabz 2>/dev/null | tail -n 1
df -h /var/backups
```

If space is short, the upgrade stops at step 4 without changing anything ("place insuffisante
dans /var/backups…", not enough space, in the log): free some space, then start it again. The
copy stays in `/var/backups/nabz-0.1.3` (named after the previous version): it goes with the
rotation of the backups (two kept, so after two more upgrades), or by hand once the new version
is validated (`rm -rf /var/backups/nabz-0.1.3`).

### If the upgrade fails

- **A destination already taken** ("déménagement refusé : /opt/nabz/donnees/… existe déjà",
  move refused, already exists): nothing has moved. Compare the two folders
  (`diff -r /opt/pynab/X /opt/nabz/donnees/X`), keep the right one in the old place, put the
  other one outside `/opt/nabz/donnees` (in `/root`, for example), then start the upgrade
  again.
- **"pas sur le même système de fichiers"** (not on the same file system): `/opt/nabz` is on
  another disk or partition than `/opt/pynab` (a mount made by hand). The move never copies
  there (an interrupted copy would be dangerous): put `/opt/nabz` back on the same partition,
  then start again.
- **Any other failure** (services that do not come back…): the rabbit goes back to 0.1.3 by
  itself, data included. During that rollback, the log says "chemin hors des dossiers de nabz,
  non retiré" (path outside the nabz folders, not removed) for each data folder: this is
  expected (they are put back from the copy). NabBlockly, if it was running, then starts again
  from its old folder.

**What can be lost**: whatever is written to the data between the end of the installation and
the end of the service check (step 6, about thirty seconds: a downloaded podcast episode, a
saved choreography, a remembered tag), if the upgrade fails at that moment: the 0.1.3 rollback
puts back the copy made at step 4. Before that, the window shrinks to the few seconds between
the end of that copy and the moment nabz and the interface are stopped, at the start of the
installation.

## Resuming after a power cut

If the power is cut, or the program interrupted, in the middle of an installation, the rabbit
knows it (a marker stays in place). At the next startup, before starting its services, it puts
back the backup of the previous version (without touching the drivers: the start does not
wait), and the page says the upgrade could not be done. You then just have to start it again.

The same goes for the data move: the resume puts the data back in its old place along with the
rest (from the 0.1.3 copy, or by moving it again if the new version was already in place).

A flaw of 0.1.3: its resume unit (`nabz-upgrade-reprise.service`) forms an ordering cycle with
the interface's socket, and systemd then drops a job at random, sometimes the resume itself
(about one time in three). The version that follows 0.1.3 installs a fixed unit; a power cut
before it is in place, at the very start of the installation, can still let the rabbit start
without resuming. If, after a power cut, the page shows a step in progress that no longer
moves, or if `/var/lib/nabz/upgrade-en-cours` still exists, run the resume by hand, over SSH,
as root, then restart:

```sh
/opt/nabz/bin/nabz-upgrade reprendre
reboot
```

### Troubleshooting: a power cut during the 0.1.3 rollback

The only case the rabbit cannot resume by itself: a power cut **during the 0.1.3 rollback**,
between the removal of `/opt/nabz` and the end of the restore. At startup,
`/opt/nabz/bin/nabz-upgrade` no longer exists and the services do not start. The backup itself
is intact. Over SSH, as root:

```sh
cat /var/lib/nabz/upgrade-en-cours     # the backup folder, /var/backups/nabz-0.1.3
tar -C / -xpf /var/backups/nabz-0.1.3/fichiers.tar opt/nabz/bin/nabz-upgrade
/opt/nabz/bin/nabz-upgrade reprendre   # puts back the whole backup, data included
reboot
```

## From the command line

Over SSH on the rabbit:

```sh
/opt/nabz/bin/nabz-upgrade verifier     # installed version and latest published one (no root)
/opt/nabz/bin/nabz-upgrade installer    # the upgrade (as root)
```

The full log is in `/var/lib/nabz/nabz-upgrade.log` (`/var/log/nabz-upgrade.log` up to 0.1.1).
Only one upgrade runs at a time, and the interface refuses one while a backup is being
downloaded.

By default, the rabbit looks for versions in the public repository
(github.com/herve-checkfirst/pynab-rs). Another source, over HTTPS, is set in
`/etc/nabz/upgrade.conf`, with a `releases_url=…` line; it must publish versions signed with the
same key.

## The first signed version

A rabbit moved from pynab to nabz before signed versions arrived must install the first one by
hand; the following ones go through the System page. The procedure is in
[Deploying by hand](dev/deployer-a-la-main.md#first-setup-on-the-rabbit).

The technical details (archive contents, publishing and signing a version) are in
[Publishing a release](dev/publier.md).
