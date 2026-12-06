#!/bin/sh
# Essai sous un vrai systemd (Debian 11, systemd 247, comme sur le lapin) de ce que
# test-paquet.sh ne peut que simuler : l'ordre du démarrage et la relance de NabBlockly.
# Un conteneur Docker démarre systemd ; on y pose un lapin en 0.1.3 (données dans /opt/pynab,
# unités de la 0.1.3, NabBlockly activé, nginx et binaires factices qui tournent comme les
# vrais), puis, plusieurs fois :
#  - la sauvegarde de la 0.1.3, son témoin, et la vraie installation (installer-paquet.sh d'une
#    archive faite par fabriquer-paquet.sh), le verrou des mises à jour tenu ;
#  - une coupure de courant (docker kill) pendant que le verrou est tenu, puis le démarrage
#    (docker start).
# À chaque démarrage : la reprise est faite (données revenues, témoin retiré), aucun « ordering
# cycle » au journal, plus aucune tâche en attente, le système « running », et NabBlockly parti
# de /opt/pynab/nabblockly. Puis, une fois : une installation réussie suivie du retour arrière
# de la 0.1.3 (son restaurer, rejoué tel quel), le verrou tenu jusqu'au bout : NabBlockly n'est
# relancé qu'après, depuis /opt/pynab, et pas dans l'arbre effacé.
#
#   nabz-rs/paquet/test-systemd.sh [UNITÉ]
#
# UNITÉ : une unité de reprise à essayer à la place de celle de l'archive (chemin relatif à
# nabz-rs/paquet), par exemple essais/nabz-upgrade-reprise-0.1.3.service : l'essai doit alors
# échouer (cycle d'ordre). Il faut le réseau (paquets Debian) et Docker avec --privileged.
# Conteneur et image sont effacés à la fin.
set -eu
DEMARRAGES=6

# ---- Dans le conteneur (appelé par docker exec).
if [ "${1:-}" = --dedans ]; then
  P=/depot/nabz-rs/paquet
  paquet=/root/paquet/nabz-0.2.0
  case $2 in
    preparer)
      # Faux binaires : ils tournent (ou finissent) comme les vrais, sans matériel.
      mkdir -p /root/binaires /opt/nabz/bin
      for b in nabz nabd-rs nabz-kws nabweb-rs nabz-wifi nabz-sudoku; do
        printf '#!/bin/sh\ncase $1 in run | serve) exec sleep infinity ;; esac\nexit 0\n' > /root/binaires/$b
      done
      chmod 755 /root/binaires/*
      MODELE_KWS=/nonexistent SANS_DONNEES=1 SOURCE_DATE_EPOCH=0 CLE_PUBLIQUE=$P/signature-versions.pub \
        "$P/fabriquer-paquet.sh" 0.2.0 /root/binaires /root/sortie > /dev/null 2>&1
      mkdir -p /root/paquet && tar -C /root/paquet -xzf /root/sortie/nabz-0.2.0-armv6.tar.gz
      # Le lapin en 0.1.3 : ses programmes, ses unités, ses données dans /opt/pynab.
      cp /root/binaires/* /opt/nabz/bin/
      cp "$P/essais/nabz-upgrade-0.1.3" /opt/nabz/bin/nabz-upgrade
      echo 0.1.3 > /opt/nabz/VERSION
      sed 's|/opt/nabz/donnees|/opt/pynab|' /depot/nabz-rs/nabz.service > /etc/systemd/system/nabz.service
      cp /depot/nabz-rs/nabd-rs/nabd-rs.service /depot/nabz-rs/nabd-rs/nabboot.service \
        /depot/nabz-rs/nabweb-rs/nabweb.service /depot/nabz-rs/nabweb-rs/nabweb.socket /etc/systemd/system/
      cp "$P/essais/nabz-upgrade-reprise-0.1.3.service" /etc/systemd/system/nabz-upgrade-reprise.service
      A=/opt/pynab
      mkdir -p "$A/venv" "$A/nabclockd/sounds" "$A/nabchor/choreographies/nabchor" "$A/nabchor/etat" \
        "$A/nabtags/etat" "$A/nabpodcastd/sounds/nabpodcastd/episodes" \
        "$A/nabmessagesd/sounds/nabmessagesd/received" "$A/nabbirthdayd/sounds/nabbirthdayd/voices" \
        "$A/nabblockly/config" "$A/nabblockly/_build/default/rel/nabblockly/bin" \
        "$A/nabblockly/_build/default/rel/nabblockly/releases/0.1.0"
      echo son > "$A/nabclockd/sounds/a.mp3"
      echo vm > "$A/nabblockly/config/vm.args"
      ln -s /opt/pynab/nabblockly/config/vm.args "$A/nabblockly/_build/default/rel/nabblockly/releases/0.1.0/vm.args"
      # NabBlockly note le dossier d'où il part, comme la release (dev_mode) en dépend.
      printf '#!/bin/sh\npwd > /run/nabblockly-dossier\nexec sleep infinity\n' \
        > "$A/nabblockly/_build/default/rel/nabblockly/bin/nabblockly"
      chmod 755 "$A/nabblockly/_build/default/rel/nabblockly/bin/nabblockly"
      chown -R dietpi:dietpi "$A"
      chown nabweb:nabweb "$A/nabchor/choreographies/nabchor" "$A/nabchor/etat" "$A/nabtags/etat"
      chown nabz:nabz "$A/nabpodcastd/sounds/nabpodcastd/episodes" \
        "$A/nabmessagesd/sounds/nabmessagesd/received" "$A/nabbirthdayd/sounds/nabbirthdayd/voices"
      chown root:root "$A/nabchor" "$A/nabtags" "$A/nabpodcastd"
      # L'unité de NabBlockly posée par pynab, et un nginx factice.
      printf '[Unit]\nDescription=Nabblockly service\nAfter=nabd.service\n\n[Service]\nType=simple\nRestart=always\nUser=root\nWorkingDirectory=/opt/pynab/nabblockly\nExecStart=/opt/pynab/nabblockly/_build/default/rel/nabblockly/bin/nabblockly foreground\n\n[Install]\nWantedBy=multi-user.target\n' \
        > /lib/systemd/system/nabblockly.service
      printf '[Unit]\nDescription=nginx (factice)\nAfter=network.target\n\n[Service]\nExecStart=/bin/sleep infinity\n\n[Install]\nWantedBy=multi-user.target\n' \
        > /lib/systemd/system/nginx.service
      systemctl daemon-reload
      systemctl enable -q nabboot.service nabd-rs.service nabz.service nabweb.socket \
        nabz-upgrade-reprise.service nabblockly.service nginx.service
      systemctl start nabd-rs.service nabz.service nabweb.socket nabblockly.service nginx.service
      ;;
    sauvegarder-installer)
      # Ce que fait le nabz-upgrade de la 0.1.3 aux étapes 4 et 5 (sauvegarder, témoin, puis
      # installer-paquet.sh), verrou tenu ; $3 : une unité de reprise à mettre à la place.
      exec 9> /run/nabz-upgrade.lock
      flock 9
      sauvegarde=/var/backups/nabz-0.1.3
      rm -rf "$sauvegarde"
      (
        umask 077
        mkdir -p "$sauvegarde"
        "$paquet/installer-paquet.sh" --liste "$paquet" > "$sauvegarde/remplaces"
        { echo opt/nabz; sed 's|^/||' "$sauvegarde/remplaces"; } | while read -r chemin; do
          if [ -e "/$chemin" ] || [ -L "/$chemin" ]; then echo "$chemin"; fi
        done | sort -u > "$sauvegarde/presents"
        tar -C / -cf "$sauvegarde/fichiers.tar" -T "$sauvegarde/presents"
      )
      mkdir -p /var/lib/nabz
      echo "$sauvegarde" > /var/lib/nabz/upgrade-en-cours
      sync
      "$paquet/installer-paquet.sh" "$paquet" > /root/installation.log 2>&1
      if [ -n "${3:-}" ]; then
        cp "$P/$3" /etc/systemd/system/nabz-upgrade-reprise.service
        systemctl daemon-reload
      fi
      sync
      case ${4:-} in
        # Coupure à venir : le verrou reste tenu jusqu'à elle.
        couper) : > /run/installe; exec sleep infinity ;;
        # Le retour arrière de la 0.1.3 (restaurer, tel quel), toujours sous le verrou.
        revenir)
          rm -rf /opt/nabz
          while read -r chemin; do
            for reste in "$chemin" "$chemin.nouveau" "$chemin.ancien"; do
              case $reste in
                /opt/nabz/?* | /etc/systemd/system/?* | /lib/systemd/system-shutdown/?* | /etc/nginx/?* | \
                  /etc/sudoers.d/?* | /etc/tmpfiles.d/?* | /usr/local/sbin/?* | /etc/nabz-wifi.conf*)
                  rm -rf "$reste"
                  ;;
              esac
            done
          done < "$sauvegarde/remplaces"
          tar -C / -xpf "$sauvegarde/fichiers.tar"
          systemctl daemon-reload
          rm -f /var/lib/nabz/upgrade-en-cours
          ;;
      esac
      ;;
  esac
  exit 0
fi

# ---- Sur la machine.
cd "$(dirname "$0")"
depot=$(cd ../.. && pwd)
unite=${1:-}
if [ -n "$unite" ] && [ ! -f "$unite" ]; then
  echo "unité absente : $unite" >&2
  exit 2
fi
# Debian 11 (bullseye), image épinglée par son empreinte.
DEBIAN=debian@sha256:e5b6442dd2e9684cf5e87d8338b5968f3b348636fc0be6d7850a381e3731a2bd
IMAGE=nabz-essai-systemd:$$
CONTENEUR=nabz-essai-systemd-$$
nettoyer() {
  docker rm -fv "$CONTENEUR" "$CONTENEUR-image" > /dev/null 2>&1 || true
  docker rmi -f "$IMAGE" > /dev/null 2>&1 || true
}
trap nettoyer EXIT
reussis=0
verifie() { if eval "$1"; then reussis=$((reussis + 1)); echo "ok   $2"; else echo "ÉCHEC $2"; exit 1; fi; }

# L'image : Debian 11 et systemd, faite par docker commit (sans dépendre de buildx).
# Paquets d'archive.debian.org : Debian 11 n'y bouge plus (deb.debian.org la retire peu à peu).
docker run --name "$CONTENEUR-image" "$DEBIAN" sh -euc '
  printf "deb http://archive.debian.org/debian bullseye main\ndeb http://archive.debian.org/debian-security bullseye-security main\n" \
    > /etc/apt/sources.list
  apt-get update -q
  DEBIAN_FRONTEND=noninteractive apt-get install -y -q --no-install-recommends \
    systemd systemd-sysv sudo procps > /dev/null
  rm -rf /var/lib/apt/lists/*
  useradd --uid 1000 --create-home dietpi
  useradd --system nabz
  useradd --system nabweb
  systemctl mask getty.target console-getty.service systemd-logind.service \
    systemd-udevd.service systemd-udev-trigger.service systemd-remount-fs.service \
    systemd-firstboot.service' > /dev/null
docker commit --change 'STOPSIGNAL SIGRTMIN+3' --change 'CMD ["/lib/systemd/systemd"]' \
  "$CONTENEUR-image" "$IMAGE" > /dev/null
docker rm -v "$CONTENEUR-image" > /dev/null
docker run -d --name "$CONTENEUR" --privileged --cgroupns=private --tmpfs /run --tmpfs /run/lock \
  -v "$depot":/depot:ro "$IMAGE" > /dev/null
dans() { docker exec "$CONTENEUR" "$@"; }
# L'état du système une fois le démarrage fini (deux minutes au plus ; systemd ne répond pas
# tout de suite après docker start).
etat() {
  for _ in $(seq 30); do
    resultat=$(dans timeout 120 systemctl is-system-running --wait 2>/dev/null || true)
    case $resultat in '' | initializing | starting) sleep 1 ;; *) break ;; esac
  done
  echo "$resultat"
}
etat > /dev/null
dans sh /depot/nabz-rs/paquet/test-systemd.sh --dedans preparer
verifie "dans systemctl is-active --quiet nabblockly.service" "lapin en 0.1.3 : NabBlockly tourne"

demarrage=0
while [ "$demarrage" -lt "$DEMARRAGES" ]; do
  demarrage=$((demarrage + 1))
  docker exec -d "$CONTENEUR" sh /depot/nabz-rs/paquet/test-systemd.sh --dedans sauvegarder-installer \
    "$unite" couper
  for _ in $(seq 60); do dans test -e /run/installe && break; sleep 1; done
  verifie "dans test -e /run/installe && dans test -d /opt/nabz/donnees/nabblockly" \
    "démarrage $demarrage : installation faite, données déménagées, verrou tenu"
  docker kill "$CONTENEUR" > /dev/null
  docker start "$CONTENEUR" > /dev/null
  resultat=$(etat)
  verifie "[ \"$resultat\" = running ]" "démarrage $demarrage : système « running » ($resultat)"
  verifie "! dans journalctl -b --no-pager | grep -q 'ordering cycle'" \
    "démarrage $demarrage : aucun cycle d'ordre au journal"
  verifie "dans systemctl list-jobs --no-pager | grep -q 'No jobs running'" \
    "démarrage $demarrage : plus aucune tâche en attente"
  verifie "! dans test -e /var/lib/nabz/upgrade-en-cours && [ \"\$(dans cat /opt/nabz/VERSION)\" = 0.1.3 ] && dans test -f /opt/pynab/nabclockd/sounds/a.mp3 && ! dans test -e /opt/nabz/donnees" \
    "démarrage $demarrage : reprise faite, 0.1.3 et données remises"
  verifie "dans systemctl is-active --quiet nabblockly.service && [ \"\$(dans cat /run/nabblockly-dossier)\" = /opt/pynab/nabblockly ]" \
    "démarrage $demarrage : NabBlockly parti de /opt/pynab/nabblockly, après la reprise"
done

# Installation réussie puis retour arrière de la 0.1.3, verrou tenu : NabBlockly, arrêté pour
# le déménagement, n'est relancé qu'après, dans /opt/pynab.
if [ -z "$unite" ]; then
  dans rm -f /run/nabblockly-dossier
  dans sh /depot/nabz-rs/paquet/test-systemd.sh --dedans sauvegarder-installer "" revenir
  for _ in $(seq 30); do dans test -e /run/nabblockly-dossier && break; sleep 1; done
  pid=$(dans systemctl show -p MainPID --value nabblockly.service)
  verifie "dans journalctl -b --no-pager -u nabz-relance-nabblockly.service | grep -q ." \
    "retour arrière de la 0.1.3 : relance différée de NabBlockly passée par systemd-run"
  verifie "[ \"\$(dans cat /run/nabblockly-dossier)\" = /opt/pynab/nabblockly ] && [ \"\$(dans readlink /proc/$pid/cwd)\" = /opt/pynab/nabblockly ]" \
    "retour arrière de la 0.1.3 : NabBlockly relancé ensuite dans /opt/pynab, pas dans l'arbre effacé"
fi
echo "$reussis vérifications réussies"
