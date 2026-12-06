**English** · [Français](../mise-a-jour.md)

# Upgrades

The **Upgrade** page of the web interface installs the latest published version of nabz. It
replaces pynab's, which updated git repositories on the rabbit: there is no more git or Python
on the rabbit, only published, signed and verified versions.

[Back to contents](README.md)

## The Upgrade page

It shows:

- the "Installed version";
- the "Latest published version", with a "New" or "Up to date" badge;
- the date of the last check;
- the "Log of the last upgrade", if there has been one.

The latest published version is checked at most once a day (every ten minutes after an error).
**Check now** asks again right away. Without Internet access, the page says so: "The published
versions cannot be read. Not connected to the internet?"

In the menu, a badge on "Upgrade" flags a new version, on every page.

## Upgrading

1. Click **Upgrade now**.
2. The "Upgrade in progress" window shows the current step, out of seven:
   1. looking for the latest version;
   2. download;
   3. checking the signature and the checksums;
   4. backup of the installed version;
   5. installation;
   6. restarting the services;
   7. version installed.
3. During the restart, the page shows "Web server is restarting", then reloads by itself:
   "Upgrade finished, reloading page".

Allow a few minutes. The rabbit stays plugged in during that time; if the power is cut, see
[Resuming after a power cut](#resuming-after-a-power-cut).

The upgrade replaces the programs, the interface, the voice command model and nabz-wifi. It
does not touch the settings (kept in the database), the choreographies, or the sounds already
on the rabbit, except for the few sounds added since installation (for example the weather
error sounds, see [The added sounds](sons.md)).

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
then shows in red the last line of the log, of the form "Échec à l'étape n : …" (failed at
step n).

The database schema, for its part, stays up to date: each version keeps a schema that the
previous one can read.

## Resuming after a power cut

If the power is cut, or the program interrupted, in the middle of an installation, the rabbit
knows it (a marker stays in place). At the next startup, before starting its services, it puts
back the backup of the previous version. You then just have to start the upgrade again.

## From the command line

Over SSH on the rabbit:

```sh
/opt/nabz/bin/nabz-upgrade verifier     # installed version and latest published one (no root)
/opt/nabz/bin/nabz-upgrade installer    # the upgrade (as root)
```

The full log is in `/var/lib/nabz/nabz-upgrade.log` (`/var/log/nabz-upgrade.log` up to 0.1.1).
Only one upgrade runs at a time.

By default, the rabbit looks for versions in the public repository
(github.com/herve-checkfirst/pynab-rs). Another source, over HTTPS, is set in
`/etc/nabz/upgrade.conf`, with a `releases_url=…` line; it must publish versions signed with the
same key.

## The first signed version

A rabbit moved from pynab to nabz before signed versions arrived must install the first one by
hand; the following ones go through the page. The procedure is in
[nabz-rs/README.en.md](../../nabz-rs/README.en.md), "First setup on the rabbit".

The technical details (archive contents, publishing and signing a version) are in
[nabz-rs/README.en.md](../../nabz-rs/README.en.md), "Publishing a release, updating the
rabbit".
