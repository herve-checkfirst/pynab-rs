#!/bin/sh
# Test du site nginx du lapin (nginx-site.conf) pour les applications tierces, dans Docker, avec
# nginx 1.18 (celui de Raspbian 11, avec auth_request) : un faux nabweb-rs (/session : 204 et
# X-Nabz-Locale avec le cookie « bon » pour les applications livrées « essai » et « autre », 403
# pour une autre, 401 sans le cookie, et seulement en GET) et une fausse application
# (qui renvoie ce qu'elle reçoit, et essaie de poser un cookie, une redirection interne et sa
# propre politique de sécurité) sont servis par le même nginx, sur leurs sockets unix. Vérifie :
# la page de connexion sans session, l'adresse transmise telle quelle, la langue posée par nginx
# (un en-tête du navigateur est remplacé), le cookie de session non transmis, Set-Cookie et
# X-Accel-Redirect de l'application ignorés, les deux politiques de sécurité, le POST, la
# redirection sans barre finale, 502 pour une application absente, 403 pour une application
# non livrée avec nabz (nom normalisé par nginx, en-tête du navigateur remplacé), les noms
# refusés (vers nabweb-rs), /applis-session interne ; l'installation depuis une adresse va à nabweb-rs, attendue
# plus longtemps que le délai par défaut (60 s) ; la sauvegarde (/system-info/backup) va à
# nabweb-rs sans tampon, attendue 20 min, et une archive coupée (un faux nabweb-rs en Perl, derrière
# le faux nabweb-rs de nginx, ferme sa réponse par morceaux avant la fin) arrive coupée au client ;
# la restauration (/system-info/restore) prend 200 Mio, sans tampon, les autres chemins 2 Mio ;
# l'adresse des automatisations (/api/command) va à la socket de nabz, sans le cookie, 4 Kio au plus.
#
#   nabz-rs/nabweb-rs/test-nginx.sh
set -eu
if [ "${1:-}" != --dedans ]; then
  ici=$(cd "$(dirname "$0")" && pwd)
  # shellcheck source=SCRIPTDIR/../epingles.sh
  . "$ici/../epingles.sh"
  exec docker run --rm -v "$ici/nginx-site.conf:/site.conf:ro" -v "$ici/test-nginx.sh:/test-nginx.sh:ro" \
    "$IMAGE_NGINX" sh /test-nginx.sh --dedans
fi

# ---- Dans le conteneur.
mkdir -p /etc/nginx/sites
sed -e 's/listen 80 default_server deferred;/listen 8080;/' -e 's/listen \[::\]:80 default_server;//' \
  /site.conf > /etc/nginx/sites/site.conf
cat > /etc/nginx/nginx.conf <<'CONF'
user www-data;
error_log /dev/null crit;
events {}
http {
  access_log off;
  include /etc/nginx/sites/*.conf;
  server {
    listen unix:/run/nabweb.sock;
    # Le faux nabweb-rs prend tout corps : la limite essayée est celle du site.
    client_max_body_size 0;
    location = /session {
      if ($request_method != GET) { return 405; }
      if ($cookie_nabweb_session != "bon") { return 401; }
      # Livrées avec nabz : essai et autre (absente) ; les autres, 403.
      if ($http_x_nabz_appli !~ "^(essai|autre)$") { return 403; }
      add_header X-Nabz-Locale en_US;
      return 204;
    }
    location = /secret { return 200 "secret de nabweb"; }
    # La sauvegarde : l'archive de faux-sauvegarde.pl, par morceaux.
    location = /system-info/backup {
      proxy_pass http://unix:/run/faux-sauvegarde.sock;
      proxy_http_version 1.1;
      proxy_buffering off;
    }
    location / { return 200 "nabweb $request_uri"; }
  }
  server {
    listen unix:/run/nabz-appli-essai.sock;
    location / {
      add_header Set-Cookie "nabweb_session=pirate; Path=/";
      add_header Content-Security-Policy "default-src 'self'";
      return 200 "appli $request_method $request_uri locale=$http_x_nabz_locale cookie=[$http_cookie]";
    }
    location = /applis/essai/api/redirection {
      add_header X-Accel-Redirect /secret;
      return 200 "pas de redirection interne";
    }
  }
  # Le faux nabz : l'adresse des automatisations.
  server {
    listen unix:/run/nabz/automatisations.sock;
    location / {
      return 200 "nabz $request_method $request_uri cookie=[$http_cookie] auth=[$http_authorization]";
    }
  }
}
CONF
mkdir -p /run/nabz
# Répond en HTTP/1.1 par morceaux « archive- », puis « complete » et la fin ; pour une adresse
# qui contient « coupe », ferme la connexion après le premier morceau (nabzctl en échec).
cat > /faux-sauvegarde.pl <<'PERL'
use IO::Socket::UNIX;
my $chemin = "/run/faux-sauvegarde.sock";
unlink $chemin;
my $serveur = IO::Socket::UNIX->new(Type => SOCK_STREAM(), Local => $chemin, Listen => 5) or die "$!";
chmod 0666, $chemin;
while (my $client = $serveur->accept) {
  my $ligne = <$client>;
  while (my $entete = <$client>) { last if $entete =~ /^\r?\n$/; }
  print $client "HTTP/1.1 200 OK\r\nContent-Type: application/gzip\r\nTransfer-Encoding: chunked\r\n\r\n";
  print $client "8\r\narchive-\r\n";
  print $client "8\r\ncomplete\r\n0\r\n\r\n" unless $ligne =~ /coupe/;
  close $client;
}
PERL
perl /faux-sauvegarde.pl &
nginx -t -q
nginx
for _ in 1 2 3 4 5 6 7 8 9 10; do [ -S /run/nabz-appli-essai.sock ] && break; sleep 0.2; done
chmod 666 /run/*.sock /run/nabz/*.sock
reussis=0
# demande ATTENDU DESCRIPTION CURL… : la réponse (en-têtes, corps, puis code et redirection)
# contient ATTENDU.
demande() {
  attendu=$1 description=$2
  shift 2
  reponse=$(curl -s -i -o - -w ' [%{http_code} %{redirect_url}]' "$@")
  case $reponse in
    *"$attendu"*) reussis=$((reussis + 1)); echo "ok   $description" ;;
    *) echo "ÉCHEC $description : $reponse"; exit 1 ;;
  esac
}
a=http://127.0.0.1:8080
demande "[303 $a/login]" "sans session : page de connexion" $a/applis/essai/
demande "appli GET /applis/essai/api/game?x=1 locale=en_US cookie=[] [200" "avec session : adresse telle quelle, langue du lapin" \
  -b nabweb_session=bon "$a/applis/essai/api/game?x=1"
demande "appli POST /applis/essai/api/cell" "POST transmis (sous-requête de session en GET)" -b nabweb_session=bon -X POST -d '{}' $a/applis/essai/api/cell
demande "locale=en_US" "X-Nabz-Locale du navigateur remplacé" -b nabweb_session=bon -H 'X-Nabz-Locale: pirate' $a/applis/essai/
demande "cookie=[]" "cookie de session non transmis à l'application" -b nabweb_session=bon $a/applis/essai/
# absent ATTENDU DESCRIPTION CURL… : la réponse (en-têtes compris) ne contient pas ATTENDU.
absent() {
  attendu=$1 description=$2
  shift 2
  reponse=$(curl -s -i -o - "$@")
  case $reponse in
    *"$attendu"*) echo "ÉCHEC $description : $reponse"; exit 1 ;;
    *) reussis=$((reussis + 1)); echo "ok   $description" ;;
  esac
}
absent "Set-Cookie" "Set-Cookie de l'application retiré" -b nabweb_session=bon $a/applis/essai/
demande "pas de redirection interne" "X-Accel-Redirect de l'application ignoré" -b nabweb_session=bon \
  $a/applis/essai/api/redirection
absent "secret de nabweb" "X-Accel-Redirect : rien de nabweb-rs" -b nabweb_session=bon $a/applis/essai/api/redirection
demande "Content-Security-Policy: frame-ancestors 'none'; object-src 'none'; base-uri 'none'" \
  "politique de nginx ajoutée" -b nabweb_session=bon $a/applis/essai/
demande "Content-Security-Policy: default-src 'self'" "politique de l'application gardée" -b nabweb_session=bon \
  $a/applis/essai/
demande "Content-Security-Policy: frame-ancestors 'none'" "politique de nginx aussi sur une erreur" \
  -b nabweb_session=bon $a/applis/autre/
demande "[301 $a/applis/essai/]" "sans barre finale : redirection" -b nabweb_session=bon $a/applis/essai
demande "[502" "application absente : 502" -b nabweb_session=bon $a/applis/autre/
demande "[403" "application non livrée avec nabz : refusée" -b nabweb_session=bon $a/applis/externe/
demande "[403" "nom normalisé par nginx avant /session" -b nabweb_session=bon --path-as-is \
  $a/applis/essai/../externe/
demande "[403" "X-Nabz-Appli du navigateur remplacé" -b nabweb_session=bon -H 'X-Nabz-Appli: essai' \
  $a/applis/externe/
demande "nabweb /applis/Essai/ [200" "nom invalide : pas une application" -b nabweb_session=bon $a/applis/Essai/
demande "[404" "/applis-session interne" $a/applis-session
demande "nabweb /services/externes [200" "installation depuis une adresse : vers nabweb-rs" \
  -b nabweb_session=bon -X POST -d 'action=check' $a/services/externes
# L'adresse des automatisations : à nabz, sans session, le jeton transmis, jamais le cookie ; un
# corps de plus de 4 Kio refusé par nginx ; le reste de /api/ à nabweb-rs.
demande "nabz POST /api/command cookie=[] auth=[Bearer jeton] [200" "automatisations : vers nabz, sans cookie" \
  -b nabweb_session=bon -H 'Authorization: Bearer jeton' -X POST -d '{"command":"taichi"}' $a/api/command
head -c 5000 /dev/zero | tr '\0' a > /tmp/grand
code=$(curl -s -o /dev/null -w '%{http_code}' -X POST --data-binary @/tmp/grand "$a/api/command")
if [ "$code" = 413 ]; then
  reussis=$((reussis + 1)); echo "ok   automatisations : 5000 octets refusés (4 Kio au plus)"
else
  echo "ÉCHEC automatisations : code $code pour 5000 octets (413 attendu)"; exit 1
fi
demande "nabweb /api/autre [200" "automatisations : une autre adresse de /api/ à nabweb-rs" $a/api/autre
if nginx -T 2>/dev/null | sed -n '/location = \/services\/externes/,/}/p' | grep -q 'proxy_read_timeout 240s;'; then
  reussis=$((reussis + 1)); echo "ok   installation depuis une adresse : attendue 240 s"
else
  echo "ÉCHEC installation depuis une adresse : proxy_read_timeout"; exit 1
fi
# La sauvegarde : entière quand nabweb-rs la finit, coupée (curl : code 18, transfert
# incomplet) quand nabweb-rs la coupe ; sans HTTP/1.1 vers nabweb-rs, nginx la finirait
# proprement.
for _ in 1 2 3 4 5 6 7 8 9 10; do [ -S /run/faux-sauvegarde.sock ] && break; sleep 0.2; done
if [ "$(curl -s -X POST -d password=x $a/system-info/backup)" = archive-complete ]; then
  reussis=$((reussis + 1)); echo "ok   sauvegarde : l'archive entière"
else
  echo "ÉCHEC sauvegarde : archive entière"; exit 1
fi
code=0
curl -s -o /dev/null -X POST -d password=x "$a/system-info/backup?coupe" || code=$?
if [ "$code" = 18 ]; then
  reussis=$((reussis + 1)); echo "ok   sauvegarde coupée par nabweb-rs : coupée pour le client"
else
  echo "ÉCHEC sauvegarde coupée : code de curl $code (18 attendu)"; exit 1
fi
sauvegarde=$(nginx -T 2>/dev/null | sed -n '/location = \/system-info\/backup {/,/}/p' | head -n 20)
for reglage in 'proxy_read_timeout 20m;' 'proxy_buffering off;' 'proxy_http_version 1.1;' 'proxy_pass http://nabweb;'; do
  case $sauvegarde in
    *"$reglage"*) reussis=$((reussis + 1)); echo "ok   sauvegarde : $reglage" ;;
    *) echo "ÉCHEC sauvegarde : $reglage absent"; exit 1 ;;
  esac
done
# La restauration : une archive de plus de 2 Mio passe sur sa location seulement, sans tampon.
head -c 3145728 /dev/zero > /tmp/archive
code=$(curl -s -o /dev/null -w '%{http_code}' -b nabweb_session=bon -X POST --data-binary @/tmp/archive "$a/system-info/restore")
if [ "$code" = 200 ]; then
  reussis=$((reussis + 1)); echo "ok   restauration : une archive de 3 Mio passe"
else
  echo "ÉCHEC restauration : code $code pour 3 Mio (200 attendu)"; exit 1
fi
code=$(curl -s -o /dev/null -w '%{http_code}' -b nabweb_session=bon -X POST --data-binary @/tmp/archive "$a/system-info/password")
if [ "$code" = 413 ]; then
  reussis=$((reussis + 1)); echo "ok   ailleurs, 3 Mio refusés (2 Mio au plus)"
else
  echo "ÉCHEC ailleurs : code $code pour 3 Mio (413 attendu)"; exit 1
fi
restauration=$(nginx -T 2>/dev/null | sed -n '/location = \/system-info\/restore {/,/}/p' | head -n 20)
for reglage in 'client_max_body_size 200m;' 'proxy_request_buffering off;' 'proxy_pass http://nabweb;'; do
  case $restauration in
    *"$reglage"*) reussis=$((reussis + 1)); echo "ok   restauration : $reglage" ;;
    *) echo "ÉCHEC restauration : $reglage absent"; exit 1 ;;
  esac
done
echo "$reussis vérifications réussies"
