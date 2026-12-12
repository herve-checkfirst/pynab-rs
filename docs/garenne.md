[English](en/garenne.md) · **Français**

# La Garenne

La Garenne marie des lapins en une **famille** : une oreille bougée à la main sur l'un bouge sur
tous les autres, et un appui sur la tête de l'un fait un clin d'œil rose chez les autres. Une
famille compte jusqu'à huit lapins. Aucun compte à créer : les lapins se parlent par des
**relais Nostr** publics, en messages chiffrés et signés.

Des personnes choisies peuvent aussi écrire au lapin depuis une application Nostr (message
privé) : il bouge les oreilles sur commande, ou fait un clin d'œil et lit le texte à voix haute.

La Garenne s'ajoute au [mariage par Mastodon](protocole-mastodon.md), qui reste tel quel : les
deux sont indépendants.

[Retour au sommaire](README.md)

## Activer la Garenne

Page **Services**, rubrique **Messages**, ligne **Garenne** : l'interrupteur de la ligne
l'active (elle est arrêtée par défaut). Au premier démarrage, le lapin se crée sa **clé Nostr**,
gardée sur sa carte SD (voir [Vie privée et sécurité](#vie-privée-et-sécurité)). Le lapin n'a pas
d'horloge à lui : tant qu'il n'a pas l'heure du réseau, la ligne affiche « En attente de l'heure »
et la Garenne attend.

Le champ **Nom de ce lapin dans la famille** donne le nom que verront les autres lapins (facultatif,
40 caractères au plus).

## Se marier

Le mariage se fait avec un **code de quatre mots** (`carotte-lune-violon-tambour`), valable dix
minutes et une seule fois. Les deux lapins doivent être allumés et connectés à Internet.

1. Sur le premier lapin, ligne **Garenne**, cliquez sur **Demander en mariage** : la ligne
   affiche un code de quatre mots.
2. Sur le second lapin, recopiez ce code dans **Accepter un code**, puis **Accepter**.
3. Les deux lapins se trouvent en quelques secondes : cérémonie (lumières roses, oreilles qui
   battent ensemble, la musique du mariage). La ligne des deux lapins montre la famille.
4. Vérifiez que c'est le bon lapin : la ligne montre une **empreinte** de trois mots pour chaque
   lapin (colonne **Empreinte**, et « Empreinte de ce lapin »). Les mêmes mots doivent paraître
   pour un même lapin sur les deux lignes.

Pour agrandir la famille, n'importe quel lapin de la famille peut demander en mariage un
nouveau lapin : les autres l'apprennent et le fêtent aussi. Une famille compte huit lapins au
plus : à huit, **Demander en mariage** disparaît, et un lapin qui accepte le code d'une famille
complète l'apprend (« La famille est complète »). Un lapin qui a déjà une famille ne peut pas
accepter de code : il doit d'abord la quitter.

**Annuler** efface le code en cours. Un code expiré ne sert plus : il faut en redemander un.

## Dans la famille

- **Les oreilles** : bougées à la main sur un lapin, elles prennent la même position sur les
  autres, avec un petit son. Un lapin qui dort ou qui est occupé les bouge à son réveil. Un
  lapin rallumé reprend la dernière position connue de la famille.
- **Le clin d'œil** : un appui sur la tête d'un lapin fait clignoter les autres en rose.
- **Quitter la famille** : bouton de la ligne, après confirmation. Les autres lapins sont
  prévenus (un son d'adieu) et restent mariés entre eux. Si le lapin n'est pas connecté, le
  départ se fait dès qu'il l'est.

Personne ne peut exclure un autre lapin : seul un lapin peut quitter sa famille. La famille se
fait confiance (chacun de ses lapins peut y faire entrer un nouveau lapin).

Les sons sont ceux du [mariage par Mastodon](protocole-mastodon.md) (dossier `nabmastodond` des
sons du lapin) : la musique du mariage pour la cérémonie, un petit son quand les oreilles bougent,
le son d'adieu au départ d'un lapin.

## Les personnes autorisées à écrire au lapin

Dans la section **Personnes autorisées à écrire au lapin**, ajoutez un nom et la clé publique
Nostr de la personne (`npub1…`), telle que l'affiche son application Nostr. En haut de la ligne,
la **Clé du lapin** (`npub1…`, bouton **Copier**) : c'est à elle que la personne écrit, en
message privé, depuis Amethyst, 0xchat, Primal, Coracle… (NIP-17) ou **Damus** (qui envoie
encore l'ancien format NIP-04, pris en charge lui aussi). Dès qu'une personne est autorisée, le
lapin publie un profil (son nom, « Nabaztag (nabz) », sans image) et la liste de ses relais :
l'application le trouve et affiche son nom.

Damus envoie ses messages NIP-04 **à ses propres relais** : le lapin doit en avoir au moins un en
commun avec la personne (`wss://nos.lol` est dans les relais par défaut des deux). Les applications
NIP-17 récentes écrivent aux relais de messages que le lapin publie (NIP-17, kind 10050).

Ce que le lapin fait d'un message :

| Message | Effet |
|---|---|
| `/oreilles 4 12` (ou `/ears 4 12`) | Les oreilles gauche et droite vont aux positions données (0 à 16). |
| Tout autre texte | Un clin d'œil rose ; puis le texte est lu à voix haute si **Les lire à voix haute** est coché (coupé à 280 caractères). |

La lecture passe par le serveur de messages de la ligne [Messages](messages.md) : le lapin doit
y être inscrit, et le texte va à ce serveur pour être dit. Les messages d'une personne qui n'est
pas dans la liste sont ignorés, de même qu'un message de plus de dix minutes, ou écrit avant le
démarrage du service : un lapin rallumé ne répète pas ce qu'il a déjà dit. Une personne peut
envoyer six messages par minute ; les textes sont lus l'un après l'autre (quatre en attente au
plus, les suivants ne sont pas lus). Mêmes règles pour les messages NIP-04 (Damus) ; ceux des
autres sont écartés dès leur arrivée, sans calcul.

## Les relais

Les lapins d'une famille doivent avoir **au moins un relais en commun**. Trois relais publics
sont proposés par défaut, choisis après essai : `wss://nos.lol`, `wss://relay.primal.net` et
`wss://nostr.mom`. La ligne en montre le nombre de connectés ; on peut en retirer ou en ajouter
(huit au plus, adresse `wss://` ; `ws://`, non chiffré, seulement pour un relais de la maison :
un nom sans point, en `.local` ou `.lan`, ou une adresse privée). Un relais qui exige une
authentification (NIP-42, souvent pour lire les messages privés) convient aussi : le lapin lui
prouve sa clé, tout seul. Un relais perdu est rappelé de lui-même, de plus en plus espacé (jusqu'à 5
minutes).

## Vie privée et sécurité

- **Ce que voient les relais** : les clés publiques, quelle clé écrit à quelle autre (en clair),
  quand et combien (une oreille bougée, un clin d'œil se voient comme une activité), la taille
  des messages, que ce sont des lapins nabz (leurs types de messages sont propres à nabz), le
  dernier état de chaque lapin (chiffré, gardé par le relais) et l'adresse IP du lapin.
  **Jamais** la position des oreilles, les noms ni les textes, chiffrés pour chaque destinataire
  (NIP-44).
- **Les messages NIP-04 (Damus)** montrent aux relais, en clair, qui écrit au lapin et quand
  (NIP-17 le cache derrière une clé jetable) ; leur texte reste chiffré. Le lapin demande aux
  relais les messages NIP-04 qui lui sont adressés, sans nommer les personnes de la liste : un
  relais ne voit que celles qui lui écrivent vraiment, là où elles écrivent.
- **Le profil public** du lapin (kind 0) et ses listes de relais (kinds 10002 et 10050), publiés
  seulement tant qu'une personne est autorisée (repris, vides, ensuite), disent qu'il s'agit d'un
  Nabaztag, son nom et ses relais publics : jamais les membres de la famille, jamais un relais de
  la maison (`ws://`, adresse privée, nom en `.lan` ou `.local`).
- **Ce que voit la famille** : le nom et les oreilles de chaque lapin.
- **La clé du lapin** est dans `/opt/nabz/donnees/nabwarrend/etat/nostr.key`, lisible par nabz
  seul. Elle est dans les [sauvegardes](nabzctl.md) (à garder privées), jamais en base ni dans
  les journaux. Si elle est perdue, le lapin s'en crée une nouvelle : il faut se remarier, et
  donner la nouvelle clé aux personnes qui lui écrivent.
- **Le code** de quatre mots ne quitte pas le lapin : il sert à fabriquer, lentement (Argon2id),
  une clé de rendez-vous valable le temps du mariage. Le retrouver depuis ce que voient les
  relais demanderait bien plus que ses dix minutes.
- Tout message reçu est vérifié (auteur membre de la famille, doublons, âge, débit, signature) ;
  un relais peut retenir ou rejouer un message, pas en fabriquer. Un inconnu ne coûte presque
  rien au lapin : son message est jeté avant la vérification de sa signature.
- **Le mariage** n'a pas d'autre confirmation que le code : comparez les empreintes.

Le détail des échanges est dans [Le protocole de la Garenne](protocole-garenne.md).

## Crédits

- Le protocole [Nostr](https://github.com/nostr-protocol/nips) et ses NIP 01, 17, 19, 44 et 59.
- La crate [nostr](https://github.com/rust-nostr/nostr) (licence MIT).
- La liste française de 2048 mots de
  [BIP-39](https://github.com/bitcoin/bips/blob/master/bip-0039/french.txt) (licence MIT), sans
  ses accents et avec un mot remplacé (`clapier`), pour les codes.
