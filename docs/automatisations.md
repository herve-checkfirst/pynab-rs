[English](en/automatisations.md) · **Français**

# Automatisations (n8n, Node-RED, Home Assistant, Make…)

Le lapin travaille avec un outil d'automatisation, dans les deux sens :

- **du lapin vers l'automatisation** : il lui envoie ce qui se passe (un appui sur la tête, un tag
  NFC, un geste, un retour à la maison, une alerte de la pièce, l'endormissement et le réveil) ;
- **de l'automatisation vers le lapin** : elle le pilote, avec les mêmes commandes que
  [MQTT](mqtt.md) (dormir, oreilles, chorégraphie, podcast, tai chi, humeur, météo, dire un
  texte, redémarrer si vous l'autorisez).

Pas besoin de broker MQTT : il suffit d'une adresse web de chaque côté. Les exemples sont pour
[n8n](https://n8n.io), mais tout outil qui sait recevoir et envoyer une requête HTTP convient
(Node-RED, les webhooks de Home Assistant, Make, Zapier, un petit script…).

[Retour au sommaire](README.md)

## Pas à pas avec n8n

1. Dans n8n, importez [n8n/appui-sur-la-tete.json](n8n/appui-sur-la-tete.json) (**Workflows**,
   **Import from File**), ou créez un nœud **Webhook** et réglez sa méthode (**HTTP Method**)
   sur **POST**.
2. Ouvrez le nœud **Webhook** (dans l'exemple : **Événement du lapin**) et copiez son adresse
   **Production URL**.
3. Dans l'interface du lapin, page **Connexions**, ligne **Automatisations** : allumez
   l'interrupteur de la ligne, collez l'adresse dans **Adresse où le lapin envoie ses événements
   (webhook)**, puis cliquez sur **Enregistrer**.
4. Le lapin montre une seule fois le **secret** : cliquez sur **Copier** et collez-le dans n8n, à
   la place de `COLLEZ_ICI_LE_SECRET_DU_LAPIN` (nœud **Crypto**, dans l'exemple : **Signature
   attendue**).
5. Dans n8n, **activez** le workflow (interrupteur **Active**) : sans cela, l'adresse de
   production ne répond pas.
6. Essayez : appuyez sur la tête du lapin ; une exécution apparaît dans **Executions** de n8n.

Pour que n8n pilote le lapin : allumez **Laisser l'automatisation piloter le lapin**,
**Enregistrer**, copiez le **jeton** montré une seule fois, et collez-le à la place de
`COLLEZ_ICI_LE_JETON_DU_LAPIN` dans [n8n/annoncer-un-e-mail.json](n8n/annoncer-un-e-mail.json).

## Régler la ligne

Dans l'interface web, page **Connexions**, ligne **Automatisations** :

| Réglage | Rôle |
|---|---|
| Relier le lapin à une automatisation | L'interrupteur de la ligne, visible sans l'ouvrir : sans lui, le lapin n'envoie rien et refuse toute commande. Enregistrer une nouvelle adresse, ou allumer **Laisser l'automatisation piloter le lapin**, l'allume aussi. |
| Adresse où le lapin envoie ses événements (webhook) | L'adresse que donne l'automatisation (dans n8n : le nœud **Webhook**, méthode POST, son « Production URL »). Vide : le lapin n'envoie rien. |
| Secret (prouve que les envois viennent du lapin) | Fait par le lapin quand vous enregistrez une adresse, **montré une seule fois** : copiez-le dans l'automatisation. **Nouveau secret** le remplace aussitôt. |
| Dernier envoi | Quand le lapin a envoyé un événement pour la dernière fois, et ce qu'il est devenu : reçu par l'automatisation, refusé (elle a répondu par une erreur), adresse injoignable, ou pas de réponse à temps ; un envoi raté s'affiche en avertissement. Visible dès qu'il y a une adresse. |
| Envoyer un essai | Enregistre la ligne, puis envoie tout de suite un événement `test` et dit ce qu'il est devenu : reçu, ou pourquoi pas (l'adresse injoignable, l'erreur renvoyée, avec son code, pas de réponse en 5 secondes). Refusé tant que la ligne est éteinte ou sans adresse. |
| Laisser l'automatisation piloter le lapin | Éteint au départ : l'adresse du lapin refuse alors toute commande. |
| Adresse à appeler | L'adresse du lapin pour les commandes, par exemple `http://nabaztag.local/api/command`. |
| Jeton | Fait par le lapin quand vous allumez **Laisser l'automatisation piloter le lapin**, **montré une seule fois** : copiez-le dans l'automatisation. **Nouveau jeton** le remplace aussitôt : l'ancien ne marche plus. |
| Autoriser le redémarrage par l'automatisation | La commande `reboot` ; refusée au départ. |

Le lapin ne garde pas le jeton lui-même, seulement son empreinte (SHA-256) : un jeton perdu ne se
retrouve pas, on en fait un nouveau. Le secret, lui, est gardé (le lapin en a besoin pour signer),
mais jamais réaffiché. Une adresse en `http://` vers un serveur qui n'est pas sur le réseau local
fait apparaître un avertissement : les événements y passent en clair.

## Du lapin vers l'automatisation

À chaque événement, le lapin envoie un `POST` en JSON à l'adresse du webhook :

```json
{"event":"button","id":"3f9c0a7d12e45b68","rabbit":"nabaztag","time":1798380000,"value":"click"}
```

Le corps est écrit tel quel : les clés dans l'ordre alphabétique, sans espaces.

| `event` | `value` | Quand |
|---|---|---|
| `button` | `click`, `double_click`, `click_and_hold` | Un appui sur la tête. |
| `tag` | l'identifiant du tag | Un tag NFC posé sur le nez ; `app` dit son application (`nabradio`…). L'identifiant est propre à ce lapin, le même que sur MQTT : jamais celui du tag lui-même, ni sa donnée. |
| `gesture` | `tilt_left`, `tilt_right`, `tilt_forward`, `tilt_back`, `tap`, `double_tap` | Un geste (voir [Interface web](interface-web.md#les-gestes)). Le lapin fait aussi l'action choisie pour ce geste. |
| `welcome_home` | — | Quelqu'un rentre après l'absence réglée dans la ligne [Accueil](accueil.md), même pendant les heures calmes (l'automatisation choisit quoi en faire). Ni le téléphone ni la personne ne sont dits. |
| `room_alert` | `too_dry`, `too_humid` | La pièce dit une alerte (si les alertes sont allumées, voir [Interface web](interface-web.md#la-pièce)). |
| `asleep`, `awake` | — | Le lapin s'endort, ou se réveille. |
| `test` | — | Le bouton **Envoyer un essai** de la ligne. |

`id` est tiré au hasard pour chaque événement (16 chiffres hexadécimaux), `rabbit` est le nom du
lapin sur le réseau, `time` l'heure de l'envoi (secondes depuis 1970, UTC).

Le lapin envoie chaque événement **une fois**, dans les 5 secondes, sans nouvelle tentative ; au
plus 8 attendent leur tour, les suivants sont perdus. Une automatisation lente ou éteinte ne
retarde donc rien sur le lapin. L'adresse ne peut pas être le lapin lui-même (`localhost`,
`127.0.0.1`, son adresse sur le réseau de la maison, une adresse de lien local comme
`169.254.…`), et le lapin ne suit pas les redirections. Le journal du lapin ne dit que le nom du
serveur et sa réponse, jamais l'événement.

### Vérifier la signature

Chaque envoi porte deux en-têtes :

- `X-Nabz-Timestamp` : l'heure de l'envoi, en secondes (la même que `time`) ;
- `X-Nabz-Signature` : `sha256=` suivi du HMAC-SHA256, en hexadécimal, de
  `<X-Nabz-Timestamp>.<corps>` (l'heure, un point, le corps tel qu'il est arrivé), avec le secret
  de la ligne pour clé.

L'automatisation calcule le même HMAC et refuse l'envoi s'il diffère (il ne vient pas du lapin,
ou a été modifié), ou si l'heure est à plus de 5 minutes de la sienne : elle refuse ainsi un envoi
rejoué plus de 5 minutes après. Pour écarter aussi un doublon plus rapide, elle retient les `id`
des 5 dernières minutes. Le lapin n'a pas d'horloge à pile : juste après son démarrage, avant de
trouver l'heure sur Internet, son heure peut être fausse, et l'automatisation refuse alors ses
envois. Par exemple, en Python :

```python
import hashlib, hmac, time

def du_lapin(secret: str, horodatage: str, signature: str, corps: bytes) -> bool:
    attendu = "sha256=" + hmac.new(secret.encode(), horodatage.encode() + b"." + corps,
                                   hashlib.sha256).hexdigest()
    return hmac.compare_digest(attendu, signature) and abs(time.time() - int(horodatage)) <= 300
```

La signature porte sur le corps tel qu'il est arrivé. Dans n8n, le nœud **Crypto** (action
*Hmac*, type *SHA256*, encodage *hex*) calcule le HMAC de
`{{ $json.headers['x-nabz-timestamp'] + '.' + JSON.stringify($json.body) }}` : n8n a déjà lu le
JSON, et `JSON.stringify` le réécrit. Le corps du lapin (clés triées, sans espaces, textes et
nombres entiers seulement) en ressort aujourd'hui à l'identique, ce que vérifie un test de nabz.
Pour ne pas en dépendre, l'option **Raw Body** du nœud **Webhook** donne le corps tel quel.
L'exemple ci-dessous compare les signatures dans un nœud **If** : ce n'est pas en temps constant,
un risque faible sur le réseau de la maison.

## De l'automatisation vers le lapin

Une fois **Laisser l'automatisation piloter le lapin** allumé, l'automatisation envoie un `POST`
à l'adresse à appeler, avec le jeton :

```sh
curl -X POST http://nabaztag.local/api/command \
  -H 'Authorization: Bearer COLLEZ_ICI_LE_JETON' \
  -H 'Content-Type: application/json' \
  -d '{"command": "say", "value": "Le dîner est prêt !"}'
```

Le corps : `command`, le nom de la commande, et `value`, sa valeur (un texte ou un nombre) ;
`taichi`, `mood`, `weather` et `reboot` n'en ont pas besoin (MQTT y envoie `PRESS`). Ce sont
exactement les commandes de MQTT, lues par le même code :

| `command` | `value` | Ce qu'elle fait |
|---|---|---|
| `sleep` | `ON` ou `OFF` | Endort ou réveille le lapin, jusqu'au prochain changement prévu. |
| `ear_left`, `ear_right` | 0 à 16 | Place une oreille, quand le lapin est au repos. |
| `choreography` | le nom d'une chorégraphie enregistrée | La joue (voir [Chorégraphies](choregraphies.md)). |
| `podcast` | le nom d'un podcast | Joue son dernier épisode (voir [Podcasts](podcasts.md)). |
| `taichi`, `mood`, `weather` | — | Tai chi, une humeur, la météo. |
| `reboot` | — | Redémarre le lapin, seulement si la ligne l'autorise. |
| `say` | le texte, 255 caractères au plus | Le dit avec la voix du [serveur de messages](messages.md) (le lapin doit y être inscrit), après ceux qui attendent (quatre au plus). |

La réponse est toujours du JSON : `{"ok": true, "command": "say"}`, ou `{"ok": false, "error":
…}` :

| Code HTTP | `error` | Pourquoi |
|---|---|---|
| 200 | — | Fait (ou mis en file, pour `say`). |
| 400 | `invalid_json`, `unknown_command`, `invalid_value` | Le corps n'est pas compris : pas du JSON, une commande inconnue, une valeur hors des bornes. |
| 401 | `unauthorized` | Pas de jeton, ou pas le bon (vérifié avant l'interrupteur : sans le jeton, on ne sait pas si les commandes sont allumées). |
| 403 | `disabled` | La ligne est éteinte, ou n'autorise pas les commandes. |
| 408 | `timeout` | Le corps n'est pas arrivé en 5 secondes. |
| 409 | `not_idle`, `asleep`, `unknown_choreography`, `unknown_podcast`, `podcast_not_downloaded`, `no_weather_place`, `reboot_not_allowed`, `busy` | Le lapin ne peut pas maintenant : occupé ou endormi (oreilles), endormi (chorégraphie, tai chi, humeur, météo, podcast), rien de ce nom, pas encore d'épisode, pas de ville pour la météo, redémarrage non autorisé, trop de textes en attente. |
| 413 | `too_large` | Un corps de plus de 2 Kio. |
| 429 | `too_many_requests` | Plus de 30 requêtes dans la minute avec le bon jeton, ou plus de 30 sans lui (comptées à part : de mauvais jetons ne bloquent pas le bon), ou plus de 300 en tout ; l'en-tête `Retry-After` dit dans combien de secondes réessayer. |
| 503 | `rabbit_unavailable`, `settings_unreadable` | Le lapin ne répond pas, ou ses réglages ne se lisent pas : réessayer plus tard. |

L'adresse est servie par nginx, comme l'interface, sur le port 80 : en clair, sur le réseau local.
Elle n'a pas besoin du mot de passe de l'interface ; le jeton suffit, et seulement pour ces
commandes.

## Deux exemples pour n8n

Dans n8n : **Workflows**, **Import from File**, puis remplacez les valeurs `COLLEZ_ICI_…` par les
vôtres.

- [n8n/annoncer-un-e-mail.json](n8n/annoncer-un-e-mail.json) : **annoncer un e-mail important**.
  Le nœud **Email Trigger (IMAP)** lit votre boîte (ses identifiants sont à créer dans n8n) ; un
  e-mail dont le sujet contient « important » fait dire au lapin « Un e-mail important de … :
  … ».
- [n8n/appui-sur-la-tete.json](n8n/appui-sur-la-tete.json) : **un double-clic sur la tête allume ou
  éteint une lampe** de Home Assistant. Le nœud **Webhook** reçoit les événements (son adresse va
  dans la ligne du lapin) ; **Crypto** et **If** vérifient la signature et l'heure ; un
  double-clic appelle `light.toggle` de Home Assistant (son adresse, son jeton d'accès longue durée
  et le nom de la lampe sont à mettre dans le dernier nœud).

## Sécurité

- Tout est éteint au départ ; l'adresse des commandes ne répond qu'avec la ligne allumée **et**
  **Laisser l'automatisation piloter le lapin** allumé.
- Le jeton est comparé par son empreinte, en temps constant. Les requêtes sans le bon jeton ont
  leur propre limite de 30 par minute : elles ne bloquent pas l'automatisation qui a le bon. Le
  jeton (256 bits) ne se devine pas.
- Seul nginx joint l'adresse (sa socket refuse les autres utilisateurs du lapin, et les
  applications tierces ne la voient pas) ; 16 connexions au plus à la fois, chacune fermée après
  15 secondes.
- Aucune commande n'est transmise telle quelle au matériel : la liste est fermée, chaque valeur
  vérifiée.
- Les envois du lapin sont signés, datés et identifiés : l'automatisation sait qu'ils viennent de
  lui, refuse un envoi rejoué plus de 5 minutes après, et écarte un doublon par son `id`.
- Le journal du lapin ne contient ni le texte dit, ni l'événement envoyé, ni le jeton.

Le détail technique est dans `nabz-rs/src/automations/` (le webhook, l'adresse) et
`nabz-rs/src/control.rs` (les commandes, partagées avec MQTT).
