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
# relancé qu'après, depuis /opt/pynab, et pas dans l'arbre effacé. Puis une installation
# réussie de la 0.2.0 et un redémarrage : nabzctl-reprise.service (retour arrière d'une
# restauration de nabzctl coupée) passe après PostgreSQL et avant nabz, sans cycle d'ordre ; le
# vrai sudo permet à nabweb « nabzctl backup - » (la sauvegarde de la page Système), rien d'autre.
# Enfin, un service tiers comme nabz l'installe depuis une adresse : son unité vérifiée
# (systemd-analyze verify, exposition par systemd-analyze security, réseau local, boucle locale
# et IPv6 refusés, nabd joint par sa socket Unix, PostgreSQL, avahi et D-Bus hors de portée, le
# resolv.conf de nabz pour /etc/resolv.conf, même quand celui du lapin est un lien symbolique),
# démarré et arrêté par le vrai outil (nabweb-appli, systemd-run, et
# le nabweb-rs x86 de ce dépôt, lancé avec la glibc de l'image de build.sh : celle de Debian 11
# est trop ancienne), sous un utilisateur dynamique, jusqu'au bout même si celui qui l'a lancé
# est tué ; et une page qui échoue n'est pas relancée en boucle. Enfin nabz-bt (présence
# Bluetooth) : ses unités vérifiées, sa socket réservée à nabz, le vrai programme sous un
# utilisateur dynamique avec CAP_NET_RAW seul (« nabz-bt up » allume la puce avant, en root), sans
# contrôleur et sans boucle. Enfin, sous Debian 13 Trixie (comme le lapin), sans réseau : le vrai
# PostgreSQL 17 de Debian démarré sans pg_ctlcluster (générateur du paquet) après une mise à
# jour et au démarrage (après une coupure pendant des écritures : récupération menée à son
# terme), pg_ctlcluster et systemctl qui l'arrêtent, le relancent et le rechargent, le générateur
# retiré, laissé seul sans /opt/nabz, un cluster recréé ou ajouté ; les vrais nabzctl (son psql),
# nabd-rs (matériel simulé, PostgreSQL arrivé après lui, réglages lus au plus 10 s après) et nabz
# (aucun service qui tombe sans réseau).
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
      for b in nabz nabd-rs nabz-kws nabweb-rs nabz-wifi nabz-sudoku nabzctl nabz-bt nabz-piper; do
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
        # Réussie : plus de témoin, la 0.2.0 reste.
        reussir) rm -f /var/lib/nabz/upgrade-en-cours ;;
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
# Debian 11 (bullseye), image épinglée par son empreinte (IMAGE_DEBIAN_SYSTEMD).
# shellcheck source=SCRIPTDIR/../epingles.sh
. ../epingles.sh
IMAGE=nabz-essai-systemd:$$
IMAGE_TRIXIE=nabz-essai-systemd-trixie:$$
CONTENEUR=nabz-essai-systemd-$$
nettoyer() {
  docker rm -fv "$CONTENEUR" "$CONTENEUR-image" > /dev/null 2>&1 || true
  docker rmi -f "$IMAGE" "$IMAGE_TRIXIE" > /dev/null 2>&1 || true
}
trap nettoyer EXIT
reussis=0
verifie() { if eval "$1"; then reussis=$((reussis + 1)); echo "ok   $2"; else echo "ÉCHEC $2"; exit 1; fi; }

# L'image : Debian 11 et systemd, faite par docker commit (sans dépendre de buildx).
# Paquets d'archive.debian.org : Debian 11 n'y bouge plus (deb.debian.org la retire peu à peu).
docker run --name "$CONTENEUR-image" "$IMAGE_DEBIAN_SYSTEMD" sh -euc '
  printf "deb http://archive.debian.org/debian bullseye main\ndeb http://archive.debian.org/debian-security bullseye-security main\n" \
    > /etc/apt/sources.list
  apt-get update -q
  # espeak-ng : déjà là, comme sur un lapin installé par install.sh ; installer-paquet.sh ne
  # lance donc pas nabz-systeme ajouter (pas de vrai apt pendant l essai).
  DEBIAN_FRONTEND=noninteractive apt-get install -y -q --no-install-recommends \
    systemd systemd-sysv dbus sudo procps netcat-openbsd espeak-ng > /dev/null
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
  if [ -z "$unite" ]; then
    verifie "dans grep -qx DefaultDependencies=no /etc/systemd/system/nabz-upgrade-reprise.service" \
      "démarrage $demarrage : l'unité de reprise posée est la livrée (DefaultDependencies=no)"
  fi
  docker kill "$CONTENEUR" > /dev/null
  # Le journal depuis ce démarrage seulement : Docker partage le boot_id de l'hôte, journalctl -b
  # verrait aussi les démarrages d'avant.
  debut=$(date +%s)
  docker start "$CONTENEUR" > /dev/null
  resultat=$(etat)
  verifie "[ \"$resultat\" = running ]" "démarrage $demarrage : système « running » ($resultat)"
  if dans journalctl --since="@$debut" --no-pager | grep -q 'ordering cycle'; then
    dans journalctl --since="@$debut" --no-pager | grep -B 3 -A 3 'ordering cycle' >&2
  fi
  verifie "! dans journalctl --since=@$debut --no-pager | grep -q 'ordering cycle'" \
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

  # La 0.2.0 installée, puis un redémarrage : l'unité de reprise de nabzctl tourne avant nabz.
  dans sh /depot/nabz-rs/paquet/test-systemd.sh --dedans sauvegarder-installer "" reussir
  debut=$(dans date +%s)
  docker restart "$CONTENEUR" > /dev/null
  resultat=$(etat)
  verifie "[ \"$resultat\" = running ]" "0.2.0 : système « running » ($resultat)"
  verifie "! dans journalctl --since=@$debut --no-pager | grep -q 'ordering cycle'" \
    "0.2.0 : aucun cycle d'ordre au journal"
  propriete() { dans systemctl show -p "$1" --value "$2"; }
  verifie "[ \"\$(propriete Result nabzctl-reprise.service)\" = success ] && [ \"\$(propriete ExecMainStartTimestampMonotonic nabzctl-reprise.service)\" -gt 0 ]" \
    "0.2.0 : nabzctl-reprise.service lancée au démarrage"
  verifie "[ \"\$(propriete InactiveEnterTimestampMonotonic nabzctl-reprise.service)\" -le \"\$(propriete ExecMainStartTimestampMonotonic nabz.service)\" ]" \
    "0.2.0 : nabzctl-reprise.service finie avant nabz"
  # nabd-rs n'attend plus PostgreSQL ni la reprise (1.17.0) ; nabz, plus le réseau.
  verifie "! propriete After nabd-rs.service | grep -qw -e postgresql.service -e nabzctl-reprise.service && ! propriete Before nabzctl-reprise.service | grep -qw nabd-rs.service" \
    "0.2.0 : nabd-rs n'attend ni PostgreSQL ni nabzctl-reprise"
  verifie "! propriete After nabz.service | grep -qw network-online.target && ! propriete Wants nabz.service | grep -qw network-online.target && propriete After nabz.service | grep -qw nabzctl-reprise.service" \
    "0.2.0 : nabz n'attend plus le réseau, toujours la reprise"
  # docker restart arrête systemd proprement : systemd-shutdown remonte / en lecture seule, et
  # rien ne le remet en écriture au démarrage suivant (systemd-remount-fs.service est masqué dans
  # l'image ; docker kill puis docker start, plus haut, n'ont pas ce souci). Sur le lapin,
  # systemd-remount-fs remonte / en écriture selon /etc/fstab : ce n'est pas un bug de nabz.
  dans mount -o remount,rw /
fi
# SIGUSR1 (relire les réglages) dès le démarrage de nabz, comme nabz-wifi quand le Wi-Fi est
# connecté (issue #26) : nabz.service le fait ignorer jusqu'à ce que nabz installe le sien (le
# faux nabz, sleep, n'en installe jamais). Le signal part une fois le programme lancé (exec
# fait) : nabz ne redémarre pas, et le processus principal est bien lui, pas le shell de
# l'unité (systemctl kill --kill-who=main).
dans sh -euc 'systemctl stop nabz.service; systemctl reset-failed nabz.service 2> /dev/null || true
  systemctl start nabz.service'
pid=$(dans systemctl show -p MainPID --value nabz.service)
for _ in $(seq 20); do [ "$(dans cat "/proc/$pid/comm")" = sleep ] && break; sleep 0.2; done
dans systemctl kill --signal=SIGUSR1 --kill-who=main nabz.service
sleep 2
verifie "[ \"\$(dans cat /proc/$pid/comm)\" = sleep ] && [ \"\$(dans systemctl show -p MainPID --value nabz.service)\" = $pid ] && [ \"\$(dans systemctl show -p NRestarts --value nabz.service)\" = 0 ] && dans systemctl is-active --quiet nabz.service" \
  "nabz : SIGUSR1 dès son démarrage (nabz-wifi), ni tué ni redémarré (NRestarts 0)"
# Un service installé depuis une adresse (docs/applications-tierces.md) : l'unité que nabz écrit
# (celle de l'exemple clignote, la même que nabweb-rs génère : test unites_de_l_exemple), ses
# plages d'adresses IPv4 réécrites en entier (l'instantané les abrège, « 192.168/16 », pour
# l'export public : applis::public_form), un faux programme qui note ce qu'il voit et ce qu'il
# joint (la socket de PostgreSQL, nabd par sa socket Unix, la boucle locale, IPv6, son
# /etc/resolv.conf), et le vrai outil nabweb-appli pour le démarrer et l'arrêter.
unite_entiere() {
  awk '/^IPAddressDeny=/ {
    n = split(substr($0, 15), mots, " ")
    ligne = "IPAddressDeny="
    for (i = 1; i <= n; i++) {
      mot = mots[i]
      if (mot ~ /^[0-9.]+\/[0-9]+$/) {
        split(mot, parties, "/")
        adresse = parties[1]
        while (gsub(/\./, ".", adresse) < 3) adresse = adresse ".0"
        mot = adresse "/" parties[2]
      }
      ligne = ligne (i > 1 ? " " : "") mot
    }
    print ligne
    next
  }
  { print }' "$1"
}
unite_entiere "$depot/nabz-rs/exemples/clignote/unites/nabz-appli-clignote.service" |
  docker exec -i "$CONTENEUR" sh -c 'cat > /etc/systemd/system/nabz-appli-clignote.service'
dans install -d -m 755 /opt/nabz-applis/clignote
docker exec -i "$CONTENEUR" sh -c 'cat > /opt/nabz-applis/clignote/nabz-clignote' <<'PROGRAMME'
#!/bin/sh
# Faux service tiers : note ce qu'il voit et ce qu'il joint, puis tourne.
etat=$STATE_DIRECTORY
if [ -e /run/postgresql/.s.PGSQL.5432 ]; then echo visible; else echo cachee; fi > "$etat/postgresql"
# La socket d'avahi-daemon, par /run et par /var/run (le chemin de libnss-mdns).
for chemin in /run/avahi-daemon/socket /var/run/avahi-daemon/socket; do
  if [ -e "$chemin" ]; then echo visible; else echo cachee; fi
done > "$etat/avahi"
# Le bus système D-Bus, par /run et par /var/run.
for chemin in /run/dbus/system_bus_socket /var/run/dbus/system_bus_socket; do
  if [ -e "$chemin" ]; then echo visible; else echo cachee; fi
done > "$etat/dbus"
# nabd par sa socket Unix (un faux nabd y répond « bonjour »).
nc -U -w 2 /run/nabd-applis.sock < /dev/null > "$etat/unix" 2>&1 || true
# La boucle locale (un port ouvert, comme SSH ou nabd en TCP), aussi par 0.0.0.0 : fermée
# (IPAddressDeny=localhost : les paquets sont jetés, la connexion n'aboutit pas).
for adresse in 127.0.0.1 0.0.0.0; do
  if timeout 3 bash -c "exec 3<>/dev/tcp/$adresse/2222" 2>/dev/null; then
    echo ouverte
  else
    echo fermee
  fi > "$etat/tcp-$adresse"
done
# IPv6 : famille refusée (RestrictAddressFamilies).
bash -c 'exec 3<>/dev/tcp/::1/2222' > "$etat/ipv6" 2>&1 || true
# Ses résolveurs DNS : le contenu seulement (pas d'Internet dans l'essai).
cat /etc/resolv.conf > "$etat/resolv.conf" 2>&1 || true
: > "$etat/fini"
exec sleep infinity
PROGRAMME
dans sh -euc '
  cp /depot/nabz-rs/exemples/clignote/manifeste.json /opt/nabz-applis/clignote/
  chmod 755 /opt/nabz-applis/clignote/nabz-clignote
  # La socket de PostgreSQL, comme sur le lapin (local all all trust) : ouverte à tous.
  printf "[Socket]\nListenStream=/run/postgresql/.s.PGSQL.5432\nSocketMode=0777\n" \
    > /etc/systemd/system/faux-postgresql.socket
  printf "[Service]\nExecStart=/bin/true\n" > /etc/systemd/system/faux-postgresql.service
  # La socket du démon avahi, au chemin de Debian 11 et Raspbian 11 (avahi 0.8), ouverte à tous.
  printf "[Socket]\nListenStream=/run/avahi-daemon/socket\nSocketMode=0666\n" \
    > /etc/systemd/system/faux-avahi.socket
  printf "[Service]\nExecStart=/bin/true\n" > /etc/systemd/system/faux-avahi.service
  # La socket de nabd pour les services tiers (nabclient::APPLIS_SOCKET), ouverte à tous comme
  # celle de nabd-rs : un faux nabd y répond « bonjour ».
  printf "[Socket]\nListenStream=/run/nabd-applis.sock\nSocketMode=0666\nAccept=yes\n" \
    > /etc/systemd/system/faux-nabd.socket
  printf "[Service]\nExecStart=/bin/echo bonjour\nStandardInput=socket\nStandardOutput=socket\n" \
    > /etc/systemd/system/faux-nabd@.service
  # Un port ouvert sur la boucle locale, comme celui de SSH.
  printf "[Socket]\nListenStream=127.0.0.1:2222\nAccept=yes\n" > /etc/systemd/system/faux-ssh.socket
  printf "[Service]\nExecStart=/bin/echo ssh\nStandardInput=socket\nStandardOutput=socket\n" \
    > /etc/systemd/system/faux-ssh@.service
  systemctl daemon-reload
  systemctl start faux-postgresql.socket faux-avahi.socket faux-nabd.socket faux-ssh.socket'
# La règle sudo de la sauvegarde (page Système), posée par l'installation : le vrai sudo la
# permet à nabweb avec ses mots exacts, rien d'autre de nabzctl.
sudo_nabweb() { dans runuser -u nabweb -- sudo -n -l "$@" > /dev/null 2>&1; }
verifie "sudo_nabweb /opt/nabz/bin/nabzctl backup - && ! sudo_nabweb /opt/nabz/bin/nabzctl backup /tmp/x && ! sudo_nabweb /opt/nabz/bin/nabzctl backup - x && ! sudo_nabweb /opt/nabz/bin/nabzctl restore - && ! sudo_nabweb /usr/local/sbin/nabzctl backup -" \
  "sudo : nabweb peut lancer « nabzctl backup - », rien d'autre de nabzctl"
# Le PATH et les variables de nabweb n'atteignent pas nabzctl, même sans secure_path dans
# /etc/sudoers (retiré ici) : un faux setsid dans un dossier de nabweb, en tête de son PATH,
# n'est pas lancé ; une variable sur la ligne de sudo est refusée. Le faux nabzctl lance
# setsid comme le vrai et note son PATH. Les essais se font dans un seul shell, qui remet
# /etc/sudoers et le vrai nabzctl en sortant, même après un échec ; ce qu'ils ont constaté
# reste dans /root/*.resultat.
avant=$(dans sha256sum /etc/sudoers /opt/nabz/bin/nabzctl)
dans sh -euc '
  remettre() {
    [ ! -e /root/sudoers.vrai ] || mv /root/sudoers.vrai /etc/sudoers
    [ ! -e /root/nabzctl.vrai ] || mv /root/nabzctl.vrai /opt/nabz/bin/nabzctl
    rm -rf /tmp/piege
  }
  trap remettre EXIT
  cp -p /etc/sudoers /root/sudoers.vrai
  sed -i "/secure_path/d" /etc/sudoers
  cp -p /opt/nabz/bin/nabzctl /root/nabzctl.vrai
  printf "#!/bin/sh\necho \"\$PATH\" > /root/nabzctl.path\nsetsid true\n" > /opt/nabz/bin/nabzctl
  runuser -u nabweb -- sh -c "rm -rf /tmp/piege && mkdir /tmp/piege && printf \"#!/bin/sh\ntouch /tmp/piege/lance\n\" > /tmp/piege/setsid && chmod 755 /tmp/piege/setsid"
  runuser -u nabweb -- env PATH=/tmp/piege:/usr/bin:/bin sudo -n /opt/nabz/bin/nabzctl backup - > /dev/null
  if [ -e /tmp/piege/lance ]; then echo lance; else echo pas-lance; fi > /root/piege.resultat
  refuses=oui
  ! runuser -u nabweb -- sudo -n NABZCTL_RACINE=/tmp /opt/nabz/bin/nabzctl backup - > /dev/null 2>&1 || refuses=non
  ! runuser -u nabweb -- sudo -n PATH=/tmp/piege /opt/nabz/bin/nabzctl backup - > /dev/null 2>&1 || refuses=non
  echo "$refuses" > /root/variables.resultat'
verifie "[ \"\$(dans cat /root/piege.resultat)\" = pas-lance ] && [ \"\$(dans cat /root/nabzctl.path)\" = /usr/sbin:/usr/bin:/sbin:/bin ]" \
  "sudo : PATH de nabweb ignoré (secure_path de nabweb.sudoers), faux setsid pas lancé"
verifie "[ \"\$(dans cat /root/variables.resultat)\" = oui ]" \
  "sudo : NABZCTL_RACINE ou PATH sur la ligne de sudo refusés"
verifie "[ \"\$(dans sha256sum /etc/sudoers /opt/nabz/bin/nabzctl)\" = \"\$avant\" ] && ! dans test -e /tmp/piege" \
  "sudo : /etc/sudoers et le vrai nabzctl remis après les essais"
dans rm -f /root/nabzctl.path /root/piege.resultat /root/variables.resultat
verifie "dans cmp -s /opt/nabz/share/applis/resolv.conf /depot/nabz-rs/nabweb-rs/applis-resolv.conf" \
  "service tiers : son resolv.conf posé par le paquet (/opt/nabz/share/applis)"
verifie "dans systemd-analyze verify /etc/systemd/system/nabz-appli-clignote.service" \
  "service tiers : systemd-analyze verify sans erreur"
verifie "dans systemctl show -p IPAddressDeny --value nabz-appli-clignote.service | grep -q 'fc00::/7' && [ \"\$(dans systemctl show -p IPAddressDeny --value nabz-appli-clignote.service | wc -w)\" -ge 10 ]" \
  "service tiers : réseau local et boucle locale refusés (IPAddressDeny lu en entier par systemd)"
exposition=$(dans systemd-analyze security --no-pager nabz-appli-clignote.service |
  sed -n 's/.*Overall exposure level for [^:]*: \([0-9.]*\).*/\1/p')
verifie "awk -v e=\"$exposition\" 'BEGIN { exit !(e != \"\" && e + 0 <= 2.5) }'" \
  "service tiers : exposition $exposition (systemd-analyze security), 2.5 au plus"
# Le vrai nabweb-rs (x86, compilé ici) pour l'outil, avec la glibc de l'image de build.sh.
glibc=$(mktemp -d)
trap 'nettoyer; rm -rf "$glibc"' EXIT
CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-4} ../build.sh build --locked --target x86_64-unknown-linux-gnu \
  -p nabweb-rs -p nabz-bt -p nabz -p nabd-rs -p nabzctl > /dev/null 2>&1
docker run --rm --user "$(id -u):$(id -g)" -v "$glibc":/sortie "$IMAGE_RUST" \
  cp -L /lib64/ld-linux-x86-64.so.2 /lib/x86_64-linux-gnu/libc.so.6 /lib/x86_64-linux-gnu/libgcc_s.so.1 /sortie/
docker cp "$glibc/." "$CONTENEUR:/opt/glibc"
dans sh -c 'printf "#!/bin/sh\nexec /opt/glibc/ld-linux-x86-64.so.2 --library-path /opt/glibc /depot/nabz-rs/target/x86_64-unknown-linux-gnu/debug/nabweb-rs \"\$@\"\n" > /opt/nabz/bin/nabweb-rs'
verifie "dans /opt/nabz/bin/nabweb-rs --help | grep -q verify-appli" "le nabweb-rs du dépôt tourne dans le conteneur"
verifie "dans test -S /run/dbus/system_bus_socket" "bus système là : l'outil passe par systemd-run (--wait --pipe)"
outil() { dans sh -c "echo '$1' | sh /depot/nabz-rs/nabweb-rs/nabweb-appli"; }
verifie "outil 'start clignote' && dans systemctl is-active --quiet nabz-appli-clignote.service && [ \"\$(dans systemctl is-enabled nabz-appli-clignote.service)\" = enabled ]" \
  "service tiers : démarré et activé par nabweb-appli"
pid=$(dans systemctl show -p MainPID --value nabz-appli-clignote.service)
uid=$(dans stat -c %u "/proc/$pid")
verifie "[ \"$uid\" -ge 61184 ] && [ \"$uid\" -le 65519 ]" \
  "service tiers : sous un utilisateur dynamique (uid $uid)"
verifie "dans test -d /var/lib/private/nabz-appli-clignote && dans test -L /var/lib/nabz-appli-clignote" \
  "service tiers : son dossier d'état (StateDirectory, DynamicUser)"
for _ in $(seq 40); do dans test -e /var/lib/private/nabz-appli-clignote/fini && break; sleep 0.5; done
verifie "dans test -S /run/postgresql/.s.PGSQL.5432 && [ \"\$(dans cat /var/lib/private/nabz-appli-clignote/postgresql)\" = cachee ]" \
  "service tiers : la socket de PostgreSQL hors de sa portée (InaccessiblePaths)"
verifie "dans test -S /var/run/avahi-daemon/socket && [ \"\$(dans cat /var/lib/private/nabz-appli-clignote/avahi | tr '\n' ' ')\" = 'cachee cachee ' ]" \
  "service tiers : la socket d'avahi-daemon hors de sa portée, par /run et /var/run (InaccessiblePaths)"
verifie "dans test -S /var/run/dbus/system_bus_socket && [ \"\$(dans cat /var/lib/private/nabz-appli-clignote/dbus | tr '\n' ' ')\" = 'cachee cachee ' ]" \
  "service tiers : le bus système D-Bus hors de sa portée, par /run et /var/run (InaccessiblePaths)"
verifie "[ \"\$(dans cat /var/lib/private/nabz-appli-clignote/unix)\" = bonjour ]" \
  "service tiers : nabd joint par sa socket Unix (/run/nabd-applis.sock)"
verifie "dans timeout 3 bash -c 'exec 3<>/dev/tcp/127.0.0.1/2222' && [ \"\$(dans cat /var/lib/private/nabz-appli-clignote/tcp-127.0.0.1)\" = fermee ] && [ \"\$(dans cat /var/lib/private/nabz-appli-clignote/tcp-0.0.0.0)\" = fermee ]" \
  "service tiers : boucle locale fermée (port ouvert hors du service ; 127.0.0.1 et 0.0.0.0)"
verifie "dans grep -q 'not supported' /var/lib/private/nabz-appli-clignote/ipv6" \
  "service tiers : IPv6 refusé (RestrictAddressFamilies)"
# Le resolv.conf du conteneur (celui de Docker) n'est pas celui de nabz : le service voit le sien.
resolv_de_nabz="dans cmp -s /var/lib/private/nabz-appli-clignote/resolv.conf /depot/nabz-rs/nabweb-rs/applis-resolv.conf"
verifie "! dans cmp -s /etc/resolv.conf /depot/nabz-rs/nabweb-rs/applis-resolv.conf && $resolv_de_nabz" \
  "service tiers : /etc/resolv.conf est celui de nabz (résolveurs publics, BindReadOnlyPaths)"
# /etc/resolv.conf du lapin en lien symbolique (resolvconf, DietPi) : systemd monte celui de nabz
# sur la cible du lien, dans l'espace de noms du service seulement.
dans sh -euc '
  systemctl stop nabz-appli-clignote.service
  rm -f /var/lib/private/nabz-appli-clignote/fini /var/lib/private/nabz-appli-clignote/resolv.conf
  umount /etc/resolv.conf 2> /dev/null || true
  rm -f /etc/resolv.conf
  mkdir -p /run/resolvconf
  printf "nameserver 127.0.0.53\n" > /run/resolvconf/resolv.conf
  ln -s /run/resolvconf/resolv.conf /etc/resolv.conf
  systemctl start nabz-appli-clignote.service'
for _ in $(seq 40); do dans test -e /var/lib/private/nabz-appli-clignote/fini && break; sleep 0.5; done
verifie "$resolv_de_nabz && [ \"\$(dans cat /etc/resolv.conf)\" = 'nameserver 127.0.0.53' ]" \
  "service tiers : /etc/resolv.conf du lapin en lien symbolique, le service voit celui de nabz"
# Sans le resolv.conf de nabz (paquet incomplet) : le service ne démarre pas (226/NAMESPACE),
# plutôt que de garder celui du lapin, qu'il ne peut pas joindre.
dans sh -euc '
  systemctl stop nabz-appli-clignote.service
  mv /opt/nabz/share/applis/resolv.conf /opt/nabz/share/applis/resolv.conf.ecarte
  systemctl start nabz-appli-clignote.service || true
  sleep 2'
verifie "[ \"\$(dans systemctl show -p ExecMainStatus --value nabz-appli-clignote.service)\" = 226 ] && ! dans systemctl is-active --quiet nabz-appli-clignote.service" \
  "service tiers : sans le resolv.conf de nabz, il ne démarre pas (226/NAMESPACE)"
dans sh -euc '
  systemctl stop nabz-appli-clignote.service
  systemctl reset-failed nabz-appli-clignote.service
  mv /opt/nabz/share/applis/resolv.conf.ecarte /opt/nabz/share/applis/resolv.conf
  systemctl start nabz-appli-clignote.service'
verifie "outil 'stop clignote' && ! dans systemctl is-active --quiet nabz-appli-clignote.service && [ \"\$(dans systemctl is-enabled nabz-appli-clignote.service)\" = disabled ]" \
  "service tiers : arrêté et désactivé par nabweb-appli"
verifie "! outil 'start ../clignote' && ! outil 'restart clignote' && ! outil 'start absente'" \
  "service tiers : l'outil refuse les autres demandes (code rendu par systemd-run --wait)"
# Celui qui a lancé l'outil (sudo, nabweb-rs) est tué pendant que l'outil attend son verrou (tenu
# 5 s ici, comme pendant une autre action) : l'outil, dans son unité à lui (systemd-run), finit
# quand même, et le journalise.
docker exec -d "$CONTENEUR" flock /opt/nabz-applis/.verrou sleep 5
sleep 1
dans sh -c 'echo "start clignote" | sh /depot/nabz-rs/nabweb-rs/nabweb-appli > /dev/null 2>&1 & p=$!
  sleep 1; kill -KILL $p'
verifie "! dans systemctl is-active --quiet nabz-appli-clignote.service" \
  "outil en attente du verrou, son appelant tué"
for _ in $(seq 20); do dans systemctl is-active --quiet nabz-appli-clignote.service && break; sleep 0.5; done
verifie "dans systemctl is-active --quiet nabz-appli-clignote.service && dans tail -n 1 /var/lib/nabz/nabweb-appli.log | grep -Eq '^[0-9]{4}-[0-9]{2}-[0-9]{2} [0-9:]{8} started clignote\$'" \
  "outil hors du groupe de son appelant : fini et journalisé, l'appelant tué"
verifie "outil 'stop clignote' && ! dans systemctl list-units --all --no-legend 'nabz-appli-outil-*' | grep -q ." \
  "unités passagères de l'outil ramassées (--collect)"
# Le Sudoku livré (faux programme qui note s'il voit le bus système, puis tourne) : il démarre
# sous son unité, avec le bus D-Bus caché et un utilisateur dynamique.
dans sh -euc '
  install -d -m 755 /opt/nabz/applis/sudoku
  printf "#!/bin/sh\nif [ -e /run/dbus/system_bus_socket ]; then echo visible; else echo cachee; fi > \"\$STATE_DIRECTORY/dbus\"\nexec sleep infinity\n" \
    > /opt/nabz/applis/sudoku/nabz-sudoku
  chmod 755 /opt/nabz/applis/sudoku/nabz-sudoku
  cp /depot/nabz-rs/applis/sudoku/nabz-appli-sudoku.service /depot/nabz-rs/applis/sudoku/nabz-appli-sudoku.socket \
    /etc/systemd/system/
  systemctl daemon-reload
  systemctl start nabz-appli-sudoku.service'
for _ in $(seq 20); do dans test -e /var/lib/private/nabz-appli-sudoku/dbus && break; sleep 0.5; done
verifie "dans systemctl is-active --quiet nabz-appli-sudoku.service && dans test -S /run/dbus/system_bus_socket && [ \"\$(dans cat /var/lib/private/nabz-appli-sudoku/dbus)\" = cachee ]" \
  "page livrée (Sudoku) : démarre, le bus système D-Bus hors de sa portée"
dans systemctl stop nabz-appli-sudoku.service
# Une page dont le programme échoue tout de suite (le Sudoku livré, faux programme) : systemd ne
# la relance pas en boucle (Restart=no), sa socket la relancera à la requête suivante.
dans sh -euc '
  install -d -m 755 /opt/nabz/applis/sudoku
  printf "#!/bin/sh\nexit 3\n" > /opt/nabz/applis/sudoku/nabz-sudoku
  chmod 755 /opt/nabz/applis/sudoku/nabz-sudoku
  cp /depot/nabz-rs/applis/sudoku/nabz-appli-sudoku.service /depot/nabz-rs/applis/sudoku/nabz-appli-sudoku.socket \
    /etc/systemd/system/
  systemctl daemon-reload
  systemctl start nabz-appli-sudoku.service || true
  sleep 3'
verifie "[ \"\$(dans systemctl show -p NRestarts --value nabz-appli-sudoku.service)\" = 0 ] && ! dans systemctl is-active --quiet nabz-appli-sudoku.service" \
  "page qui échoue : pas relancée en boucle (NRestarts 0)"
# nabz-bt (présence Bluetooth) : ses unités telles que livrées, le vrai programme (x86, la glibc
# de build.sh). Le conteneur a son propre espace de noms réseau, où le noyau refuse le Bluetooth :
# jamais la puce de la machine ; nabz-bt répond donc « error no-controller ».
# /opt/glibc vient d'un dossier de mktemp (0700) : lisible par l'utilisateur dynamique.
dans sh -euc '
  chmod -R a+rX /opt/glibc
  printf "#!/bin/sh\nexec /opt/glibc/ld-linux-x86-64.so.2 --library-path /opt/glibc /depot/nabz-rs/target/x86_64-unknown-linux-gnu/debug/nabz-bt \"\$@\"\n" > /opt/nabz/bin/nabz-bt
  chmod 755 /opt/nabz/bin/nabz-bt
  cp /depot/nabz-rs/nabz-bt/nabz-bt.socket /depot/nabz-rs/nabz-bt/nabz-bt.service /etc/systemd/system/
  systemctl daemon-reload
  systemctl start nabz-bt.socket'
verifie "dans systemd-analyze verify /etc/systemd/system/nabz-bt.socket /etc/systemd/system/nabz-bt.service" \
  "nabz-bt : systemd-analyze verify sans erreur (socket et service)"
exposition=$(dans systemd-analyze security --no-pager nabz-bt.service |
  sed -n 's/.*Overall exposure level for [^:]*: \([0-9.]*\).*/\1/p')
verifie "awk -v e=\"$exposition\" 'BEGIN { exit !(e != \"\" && e + 0 <= 2.5) }'" \
  "nabz-bt : exposition $exposition (systemd-analyze security), 2.5 au plus"
verifie "[ \"\$(dans stat -c '%U:%G %a' /run/nabz-bt.sock)\" = 'root:nabz 660' ] && ! dans systemctl is-active --quiet nabz-bt.service" \
  "nabz-bt : socket root:nabz 0660, service pas démarré avant une question"
question() { dans runuser -u "$1" -- sh -c "printf 'probe AA:BB:CC:DD:EE:01\\n' | timeout 30 nc -N -U /run/nabz-bt.sock" 2>/dev/null; }
reponse=$(question nabz || true)
if [ "$reponse" != 'error no-controller' ]; then
  echo "réponse de nabz-bt : « $reponse »" >&2
  dans journalctl --no-pager -n 30 -u nabz-bt.service -u nabz-bt.socket >&2 || true
fi
verifie "[ \"\$(question nabz)\" = 'error no-controller' ] && [ \"\$(question nabz)\" = 'error no-controller' ]" \
  "nabz-bt : démarré par la question de nabz, « pas de contrôleur » (jamais « absent »)"
verifie "[ -z \"\$(question dietpi)\" ] && [ -z \"\$(question nabweb)\" ]" \
  "nabz-bt : ni un autre utilisateur ni nabweb ne peuvent le joindre"
pid=$(dans systemctl show -p MainPID --value nabz-bt.service)
uid=$(dans stat -c %u "/proc/$pid")
verifie "[ \"$uid\" -ge 61184 ] && [ \"$uid\" -le 65519 ] && dans grep -qx 'CapEff:[[:space:]]*0000000000002000' /proc/$pid/status" \
  "nabz-bt : utilisateur dynamique (uid $uid), CAP_NET_RAW seulement (HCIDEVUP fait en root avant, nabz-bt up)"
verifie "dans journalctl --no-pager -u nabz-bt.service | grep -q 'powering the Bluetooth controller hci0 on'" \
  "nabz-bt : « nabz-bt up » lancé avant lui (ExecStartPre, en root) ; son échec sans puce n'empêche rien"
# Les priorités de nablog (1.22) : l'erreur en « err », le démarrage en « info », la ligne
# lisible (« ERROR » en tête, sans « <3> »), ce que /journal cherche.
verifie "dans journalctl --no-pager -o cat -p err -u nabz-bt.service | grep -q '^ERROR nabz_bt: powering the Bluetooth controller hci0 on' && ! dans journalctl --no-pager -p warning -u nabz-bt.service | grep -q 'nabz-bt started' && dans journalctl --no-pager -o cat -p info..info -u nabz-bt.service | grep -q '^ INFO nabz_bt: nabz-bt started'" \
  "nabz-bt : chaque ligne à la priorité de son niveau (erreur en « err », démarrage en « info »)"
# « nabz-bt up » en échec (pas de puce) : le démon ne s'arrête pas à chaque question (il ne
# dépasserait la limite de démarrages de systemd en une minute) ; il répond « no-controller ».
for _ in 1 2 3 4 5 6 7 8; do question nabz > /dev/null; done
verifie "[ \"\$(dans systemctl show -p MainPID --value nabz-bt.service)\" = $pid ] && dans systemctl is-active --quiet nabz-bt.socket" \
  "nabz-bt : huit questions sans puce, le même démon répond, la socket reste active"
verifie "[ \"\$(dans systemctl show -p NRestarts --value nabz-bt.service)\" = 0 ] && dans systemctl is-active --quiet nabz-bt.service" \
  "nabz-bt : sans contrôleur, ni panne ni redémarrage en boucle"

# ---- Debian 13 Trixie, comme le lapin : le vrai PostgreSQL 17 de Debian, démarré sans
# pg_ctlcluster par le générateur du paquet (nabz-postgresql-generator), et les vrais nabd-rs
# (matériel simulé), nabz et nabzctl, compilés ici, sans réseau (--network none : seulement la
# boucle locale, comme un lapin dont le Wi-Fi est coupé).
docker rm -fv "$CONTENEUR" > /dev/null
docker run --name "$CONTENEUR-image" "$IMAGE_DOCKER" sh -euc '
  apt-get update -q
  DEBIAN_FRONTEND=noninteractive apt-get install -y -q --no-install-recommends \
    systemd systemd-sysv dbus sudo procps postgresql espeak-ng > /dev/null
  rm -rf /var/lib/apt/lists/*
  useradd --system nabz
  useradd --system nabweb
  systemctl mask getty.target console-getty.service systemd-logind.service \
    systemd-udevd.service systemd-udev-trigger.service systemd-remount-fs.service \
    systemd-firstboot.service systemd-modules-load.service' > /dev/null
docker commit --change 'STOPSIGNAL SIGRTMIN+3' --change 'CMD ["/lib/systemd/systemd"]' \
  "$CONTENEUR-image" "$IMAGE_TRIXIE" > /dev/null
docker rm -v "$CONTENEUR-image" > /dev/null
docker run -d --name "$CONTENEUR" --privileged --cgroupns=private --network none --tmpfs /run \
  --tmpfs /run/lock -v "$depot":/depot:ro "$IMAGE_TRIXIE" > /dev/null
etat > /dev/null
pg=postgresql@17-main.service
propriete() { dans systemctl show -p "$1" --value "$2"; }
# Le programme du processus principal de PostgreSQL.
programme_pg() { dans readlink "/proc/$(propriete MainPID $pg)/exe"; }
direct() {
  [ "$(propriete Type $pg)" = notify ] && [ "$(programme_pg)" = /usr/lib/postgresql/17/bin/postgres ] &&
    dans systemctl is-active --quiet $pg
}
requete() { dans runuser -u postgres -- /usr/lib/postgresql/17/bin/psql -X -t -A -c "$1"; }
verifie "[ \"\$(propriete Type $pg)\" = forking ] && dans systemctl is-active --quiet $pg" \
  "Trixie avant nabz : PostgreSQL démarré par pg_ctlcluster (Type=forking)"
# Le lapin mis à jour par le paquet : l'archive (les vrais programmes de ce dépôt, x86) posée
# par installer-paquet.sh pendant que PostgreSQL tourne, puis la base comme install.sh la fait.
dans sh -euc '
  P=/depot/nabz-rs/paquet
  x86=/depot/nabz-rs/target/x86_64-unknown-linux-gnu/debug
  mkdir -p /root/binaires
  for b in nabz-kws nabz-wifi nabz-bt nabz-sudoku nabz-piper; do
    printf "#!/bin/sh\ncase \$1 in run | serve) exec sleep infinity ;; esac\nexit 0\n" > /root/binaires/$b
  done
  cp $x86/nabz $x86/nabd-rs $x86/nabweb-rs $x86/nabzctl /root/binaires/
  chmod 755 /root/binaires/*
  MODELE_KWS=/nonexistent SANS_DONNEES=1 SOURCE_DATE_EPOCH=0 CLE_PUBLIQUE=$P/signature-versions.pub \
    "$P/fabriquer-paquet.sh" 0.2.0 /root/binaires /root/sortie > /root/fabrication.log 2>&1 ||
    { tail -n 20 /root/fabrication.log >&2; exit 1; }
  mkdir -p /root/paquet && tar -C /root/paquet -xzf /root/sortie/nabz-0.2.0-armv6.tar.gz
  # nabboot (nabd-rs boot) changerait config.txt et redémarrerait : pas dans un conteneur.
  systemctl mask nabboot.service
  /root/paquet/nabz-0.2.0/installer-paquet.sh /root/paquet/nabz-0.2.0 > /root/installation.log 2>&1 ||
    { tail -n 20 /root/installation.log >&2; exit 1; }
  runuser -u postgres -- psql -X -q -c "CREATE USER pynab" -c "CREATE DATABASE pynab OWNER pynab"
  sed -i "1i local pynab,pynab_restore pynab trust" /etc/postgresql/17/main/pg_hba.conf
  # Les réglages du Pi Zero, comme install.sh (pris au redémarrage qui suit).
  install -m 644 -o postgres -g postgres /root/paquet/nabz-0.2.0/postgresql-nabz.conf \
    /etc/postgresql/17/main/conf.d/nabz.conf
  systemctl reload postgresql
  /opt/nabz/bin/nabweb-rs migrate > /dev/null
  # Le matériel simulé de nabd-rs (aucune carte dans le conteneur).
  mkdir -p /etc/systemd/system/nabd-rs.service.d
  printf "[Service]\nEnvironment=NABD_SIMULATED=1\n" > /etc/systemd/system/nabd-rs.service.d/essai.conf
  systemctl daemon-reload
  systemctl enable -q nabd-rs.service nabz.service'
verifie "dans test -x /etc/systemd/system-generators/nabz-postgresql-generator && [ \"\$(propriete Type $pg)\" = notify ] && dans systemctl is-active --quiet $pg" \
  "mise à jour : générateur posé, PostgreSQL en marche passé à Type=notify sans être arrêté"
verifie "dans systemctl restart postgresql && direct" \
  "mise à jour : PostgreSQL redémarré par systemctl, sans pg_ctlcluster (processus principal : postgres)"
debut=$(dans date +%s)
# Une coupure de courant pendant des écritures, puis le démarrage (docker kill, docker start),
# comme sur le lapin : PostgreSQL rejoue son journal avant de se dire prêt (Type=notify), sans
# délai qui l'arrêterait en pleine récupération.
requete 'CREATE TABLE coupure (n int)' > /dev/null
docker exec -d "$CONTENEUR" sh -c 'while :; do runuser -u postgres -- /usr/lib/postgresql/17/bin/psql -X -q -c "INSERT INTO coupure SELECT generate_series(1, 20000)"; done'
for _ in $(seq 30); do [ "$(requete 'SELECT count(*) > 0 FROM coupure')" = t ] && break; sleep 1; done
docker kill "$CONTENEUR" > /dev/null
docker start "$CONTENEUR" > /dev/null
resultat=$(etat)
verifie "[ \"$resultat\" = running ]" "Trixie : système « running » au démarrage ($resultat)"
verifie "direct && [ \"\$(propriete NRestarts $pg)\" = 0 ] && propriete DropInPaths $pg | grep -q /run/systemd/generator/$pg.d/nabz-direct.conf" \
  "démarrage : PostgreSQL lancé directement (surcharge du générateur, sous /run)"
verifie "! dans journalctl --since=@$debut --no-pager | grep -q -e 'ordering cycle' -e 'nabz-postgresql-generator.*failed'" \
  "démarrage : ni cycle d'ordre ni générateur en échec"
verifie "[ \"\$(propriete TimeoutStartUSec $pg)\" = infinity ] && dans journalctl -b --no-pager -u $pg | grep -q 'automatic recovery in progress' && [ \"\$(requete 'SELECT count(*) > 0 FROM coupure')\" = t ]" \
  "démarrage : coupure pendant des écritures, récupération menée à son terme (TimeoutStartSec=infinity)"
verifie "[ \"\$(requete 'SELECT 1')\" = 1 ] && dans pg_lsclusters --no-header | grep -q '17 *main .* online'" \
  "démarrage : PostgreSQL répond, pg_lsclusters le voit en ligne"
verifie "[ \"\$(requete 'SHOW max_logical_replication_workers')\" = 0 ] && [ \"\$(requete 'SHOW shared_buffers')\" = 16MB ] && ! dans pgrep -f 'logical replication launcher' > /dev/null" \
  "démarrage : réglages de postgresql-nabz.conf, pas de processus de réplication logique"
postmaster=$(propriete MainPID $pg)
fils=$(dans pgrep -P "$postmaster" | head -n 1)
verifie "[ \"\$(dans cat /proc/$postmaster/oom_score_adj)\" = -900 ] && [ \"\$(dans cat /proc/$fils/oom_score_adj)\" = 0 ] && [ \"\$(dans stat -c %U /proc/$postmaster)\" = postgres ] && dans grep -q \"^Groups:.*\$(dans getent group ssl-cert | cut -d: -f3)\" /proc/$postmaster/status" \
  "démarrage : postmaster sous postgres (groupe ssl-cert compris), OOMScoreAdjust -900, ses processus à 0"
verifie "[ \"\$(propriete Result nabzctl-reprise.service)\" = success ] && dans journalctl -b --no-pager -u nabzctl-reprise.service | grep -q 'no interrupted restoration'" \
  "démarrage : nabzctl recover (le vrai, son psql) : rien à reprendre"
# nabzctl prend le psql de sa version, pas celui de Debian (pg_wrapper) : même sans lui.
verifie "dans sh -c 'mv /usr/bin/psql /usr/bin/psql.ecarte && /opt/nabz/bin/nabzctl recover; code=\$?; mv /usr/bin/psql.ecarte /usr/bin/psql; exit \$code' | grep -q 'no interrupted restoration'" \
  "nabzctl recover : /usr/lib/postgresql/17/bin/psql, sans le psql de Debian"
# pg_ctlcluster, tapé à la main ou par les paquets de Debian, passe par systemctl.
verifie "dans pg_ctlcluster 17 main stop && ! dans systemctl is-failed --quiet $pg && ! dans systemctl is-active --quiet $pg && dans journalctl -b --no-pager -u $pg | grep -q 'received fast shutdown request' && ! dans test -e /run/postgresql/17-main.pid" \
  "pg_ctlcluster stop : arrêt fast, unité arrêtée sans échec, fichier PID retiré"
verifie "dans pg_ctlcluster 17 main start && direct && dans pg_ctlcluster 17 main restart && direct" \
  "pg_ctlcluster start et restart : par systemctl, toujours sans pg_ctlcluster"
verifie "dans systemctl reload postgresql && sleep 1 && dans journalctl -b --no-pager -u $pg | grep -q 'received SIGHUP' && direct" \
  "systemctl reload postgresql : SIGHUP au postmaster, qui continue"
# nabd-rs démarré avant PostgreSQL (il ne l'attend plus) : réglages par défaut, puis lus quand
# PostgreSQL arrive.
dans systemctl stop nabz.service nabd-rs.service $pg
debut=$(dans date +%s)
dans systemctl start nabd-rs.service
sleep 2
lus() { dans journalctl -u nabd-rs.service --since="@$debut" --no-pager | grep 'setting read' | grep -q locale; }
verifie "dans systemctl is-active --quiet nabd-rs.service && ! lus" \
  "nabd-rs sans PostgreSQL : il tourne, réglages par défaut"
pid_nabd=$(propriete MainPID nabd-rs.service)
# PostgreSQL au-delà des premières relectures (1, 2, 4, 8 s) : la pause est alors la plus longue.
sleep 14
dans systemctl start $pg
pret=$(dans date +%s)
for _ in $(seq 40); do lus && break; sleep 1; done
attente=$(($(dans date +%s) - pret))
verifie "lus && [ \"\$(propriete MainPID nabd-rs.service)\" = $pid_nabd ] && [ $attente -le 12 ]" \
  "nabd-rs : PostgreSQL arrivé après lui, réglages lus $attente s après (10 s au plus, START_RETRY_MAX), sans redémarrage"
# nabz sans réseau (le conteneur n'a que la boucle locale) : il démarre, et ses services ne
# tombent pas.
debut=$(dans date +%s)
dans systemctl start nabz.service
for _ in $(seq 60); do dans journalctl -u nabz.service --since="@$debut" --no-pager | grep -q 'nabz started' && break; sleep 1; done
sleep 40
journal_nabz=$(dans journalctl -u nabz.service --since="@$debut" --no-pager)
if echo "$journal_nabz" | grep -q -e 'service failed' -e 'service stopped' -e panicked; then echo "$journal_nabz" >&2; fi
verifie "echo \"\$journal_nabz\" | grep -q 'nabz started' && ! echo \"\$journal_nabz\" | grep -q -e 'service failed' -e 'service stopped' -e panicked && [ \"\$(propriete NRestarts nabz.service)\" = 0 ] && dans systemctl is-active --quiet nabz.service" \
  "nabz sans réseau : démarré, aucun service tombé en 40 s, pas de redémarrage"
# Le retour à une version d'avant qui ne connaît pas le générateur (nabz-upgrade de la 1.16.3 :
# il le laisse) : il marche seul, sans aucun fichier de nabz.
verifie "dans sh -c 'systemctl stop nabz.service nabd-rs.service; mv /opt/nabz /opt/nabz.ecarte; systemctl daemon-reload; systemctl restart postgresql' && direct" \
  "sans /opt/nabz (retour à une version d'avant) : le générateur marche seul"
dans sh -c 'mv /opt/nabz.ecarte /opt/nabz'
# Le générateur retiré (retour arrière par un nabz-upgrade qui le connaît) : pg_ctlcluster
# reprend la main au redémarrage suivant de PostgreSQL ; remis, elle repart.
verifie "dans sh -c 'mv /etc/systemd/system-generators/nabz-postgresql-generator /root/; systemctl daemon-reload; systemctl restart postgresql' && [ \"\$(propriete Type $pg)\" = forking ] && dans systemctl is-active --quiet $pg" \
  "générateur retiré : PostgreSQL redémarré par pg_ctlcluster (Type=forking), comme avant"
verifie "dans sh -c 'mv /root/nabz-postgresql-generator /etc/systemd/system-generators/; systemctl daemon-reload; systemctl restart postgresql' && direct" \
  "générateur remis : de nouveau sans pg_ctlcluster"
# Le cluster recréé (pg_dropcluster, pg_createcluster) et un second cluster : suivis par le
# générateur au daemon-reload, sans rien refaire ; un cluster en manual reste à pg_ctlcluster.
verifie "dans sh -c 'pg_dropcluster --stop 17 main && pg_createcluster 17 main > /dev/null && pg_createcluster 17 autre > /dev/null && echo manual > /etc/postgresql/17/autre/start.conf && systemctl daemon-reload && systemctl start $pg postgresql@17-autre.service' && direct && [ \"\$(propriete Type postgresql@17-autre.service)\" = forking ] && dans systemctl is-active --quiet postgresql@17-autre.service" \
  "cluster recréé : sans pg_ctlcluster ; second cluster en manual : par pg_ctlcluster"
verifie "dans sh -c 'echo auto > /etc/postgresql/17/autre/start.conf && systemctl daemon-reload && systemctl restart postgresql@17-autre.service' && [ \"\$(propriete Type postgresql@17-autre.service)\" = notify ] && dans systemctl is-active --quiet postgresql@17-autre.service" \
  "second cluster passé en auto : sans pg_ctlcluster lui aussi"
echo "$reussis vérifications réussies"
