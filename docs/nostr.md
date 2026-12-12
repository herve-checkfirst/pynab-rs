[English](en/nostr.md) · **Français**

# Nostr dans nabz

Pour qui écrit un service de nabz qui parle Nostr. La [Garenne](garenne.md) en est le premier ;
d'autres (commandes, notifications) se brancheront sur le même socle sans rien recopier. Rien ici
ne change ce que voit l'utilisateur.

[Retour au sommaire](README.md)

## Le socle Nostr : `nabz-rs/src/nostr_hub/`

Un module du programme `nabz` (pas un crate à part : il se sert des chemins et du runtime de
nabz).

| Fichier | Rôle |
|---|---|
| `mod.rs` | `Hub` : le socle Nostr du lapin, un par processus (créé par `main.rs`) ; `Client` : ce que tient un service. |
| `relay.rs` | Une tâche par relais : WebSocket (tokio-tungstenite sur notre rustls), reconnexion de 2 s à 5 min (± 20 %), ping toutes les 60 s, abandon après 150 s de silence, messages de 80 Kio au plus, tampon de lecture de 16 Kio. |
| `auth.rs` | L'authentification auprès d'un relais qui la demande (NIP-42) : réponse signée par la clé du lapin (donnée au socle par `Hub::set_keys`), quatre défis au plus par connexion ; abonnements et événements remplaçables refusés faute d'elle renvoyés une fois acceptée. |
| `gate.rs` | Le contrôle de tout événement reçu : rejeu, âge, débit par auteur, signature ; budget de vérifications coûteuses **commun** à tous les services, payé d'un coup avant qu'un événement soit mémorisé ; plafond à part pour les gift wraps, qui ne prennent jamais la moitié du budget gardée aux auteurs attendus ; mémoire bornée. |
| `letters.rs` | Les messages privés des personnes autorisées : NIP-17 (enveloppe, sceau, rumeur) et NIP-04 (Damus) ; date, auteur et « déjà lu » vérifiés avant toute signature, fenêtre de dix minutes, pas d'avant le démarrage, anti-rejeu, six par minute et par personne. |
| `identity.rs` | La clé du lapin : `nabwarrend/etat/nostr.key` (chemin de la 1.4.0, gardé), 0600, jamais remplacée, jamais journalisée, sauvegardée par nabzctl. |
| `profile.rs` | Ce que le lapin dit de lui : profil (kind 0), relais (10002), relais de ses messages (10050) ; jamais un relais de la maison (`ws://`, adresse privée, `.lan`, `.local`…). |

## Le socle et ses clients

- Le socle se connecte aux relais demandés par ses clients (huit au plus, les clients pris dans
  l'ordre de leur nom ; un relais écarté est signalé dans le journal), et à aucun sans client :
  un service arrêté retire ses relais.
- Chaque relais ne reçoit que les abonnements et publications des clients qui l'ont demandé,
  **toujours dans cet ordre** : abonnements, publications, événements remplaçables (une
  publication qui attend une réponse part après l'abonnement à cette réponse).
- Un abonnement porte l'id `<client>:<id>`. Un événement n'est donné qu'au client de cet
  abonnement, si cet abonnement a été envoyé à ce relais, si l'événement correspond à son filtre
  et si le client le prend (son `Admit` : les kinds, tailles et auteurs qu'il lit, vérifiés à
  l'arrivée, avant la file d'attente de 32 messages). Le client reçoit `Incoming::Ready(id)` (sans
  préfixe) à la fin des événements stockés d'un abonnement.
- Un client lent ne retient pas le relais : file pleine, l'événement est perdu et compté
  (`Client::take_lost`) ; `Client::ask_again` redemande alors les événements stockés.
- Un client du même nom (service relancé) remplace l'ancien : l'ancien ne peut plus rien changer,
  et son abandon n'efface pas le nouveau.
- Le contrôle (`Gate`) et la boîte des messages (`Inbox`) sont à chaque service, purs et testés
  sans réseau ; seul le budget de vérifications est partagé (`hub.budget()`, donné à
  `Gate::new`).

## Un autre service, en exemple

Non branché : ce qu'il faudrait pour qu'un service lise, par exemple, des commandes envoyées par
les personnes autorisées. Le test `two_services_share_one_connection` (`nostr_hub/tests.rs`) fait
la même chose avec deux clients sur un faux relais.

```rust
use crate::nostr_hub::{gate::Gate, letters::Inbox, Hub, Incoming, Subscriptions};

pub async fn run(hub: Hub, keys: Keys, people: BTreeSet<PublicKey>, relays: Vec<RelayUrl>) {
    let mut gate = Gate::new(hub.budget());
    let mut inbox = Inbox::new(now());
    inbox.set_people(people);
    let allowed = inbox.people();
    let mut client = hub.client(
        "commands",
        Arc::new(move |event| event.kind == Kind::from(4) && allowed.contains(&event.pubkey)),
    );
    client.set_relays(relays);
    client.subscribe(Subscriptions::from_iter(
        inbox
            .subscriptions(keys.public_key())
            .into_iter()
            .map(|(id, filter)| (id.to_owned(), filter)),
    ));
    while let Some(incoming) = client.recv().await {
        if let Incoming::Event(event) = incoming
            && let Ok(letter) = inbox.receive(&keys, &mut gate, &event, now())
        {
            // letter.author, letter.text : jamais dans les journaux.
        }
    }
}
```

Point ouvert : deux services qui liraient les messages des mêmes personnes recevraient chacun la
même enveloppe (et l'ouvriraient chacun) ; le partage d'une seule ouverture, et le choix du
service par commande, se décideront avec le second service. Les relais et le profil sont
aujourd'hui ceux de la ligne Garenne.

## Ce qui ne change pas

Les messages entre lapins (kinds 10934, 20934, 20935, enveloppe NIP-44, code de mariage) sont ceux
de la 1.4.0 : des vecteurs écrits par la 1.4.0 (`src/warren/vecteurs-1.4.0.json`) sont relus et
comparés à ce qu'écrit le code courant (`src/warren/vectors.rs`). Le détail est dans
[Le protocole de la Garenne](protocole-garenne.md).
