[English](en/protocole-mastodon.md) · **Français**

# Le protocole du mariage par Mastodon

Deux lapins se marient par messages privés sur Mastodon, puis chacun reproduit les mouvements
d'oreilles de l'autre (page Services, rubrique Messages, ligne Mastodon). C'est le protocole de pynab
(`nabmastodond`), gardé tel quel pour qu'un lapin sous nabz puisse se marier avec un lapin
encore sous pynab : nabz l'implémente dans `nabz-rs/src/services/mastodon.rs`. Les messages
finissent par l'adresse du projet pynab : elle fait partie du protocole et ne doit pas changer.
Le texte qui suit traduit le fichier `nabmastodond/ProposalProtocol.md` du dépôt pynab ;
« (?) » marque ce que pynab a laissé indécis.

[Retour au sommaire](README.md)

## Avec la Garenne (1.17)

Le protocole ne change pas d'un caractère ; depuis la 1.17, il s'articule avec la
[Garenne](garenne.md), car un lapin n'a qu'un conjoint :

- **Marié sur Mastodon** (« Marié », ou une demande en cours : « Demande faite », « En attente de
  réponse »), le lapin ne demande ni n'accepte de mariage dans la Garenne : la ligne Garenne dit
  « Déjà marié sur Mastodon (avec …) : un lapin n'a qu'un conjoint. Pour un mariage dans la
  Garenne, divorcez d'abord dans la ligne Mastodon. » (ou, pour une demande en cours, « Un
  mariage est en cours sur Mastodon… »), et un code de mariage accepté sur lui est refusé (« Ce
  lapin est déjà marié »). Il n'accueille pas de lapereau (un couple Mastodon n'a pas de terrier
  dans la Garenne), mais il peut rester le lapereau de ses parents de la Garenne, et avoir des
  béguins.
- **Marié dans la Garenne** (un conjoint), ou avec un code de la Garenne en cours (un code de
  mariage donné, ou un code recopié), la ligne Mastodon ne propose plus de demande : « Déjà marié
  dans la Garenne (avec …) : un lapin n'a qu'un conjoint. Pour un mariage sur Mastodon, divorcez
  d'abord dans la ligne Garenne. » La page refuse aussi une demande envoyée d'un autre onglet, ou
  l'acceptation d'une demande reçue. Une demande reçue par Mastodon ne reçoit **aucune réponse** :
  le silence vaut refus. Elle reste « Demande faite » chez l'autre lapin, qui peut l'annuler ; un
  refus automatique ferait poster au compte Mastodon un message par demande, de n'importe qui.
  L'état de ce lapin côté Mastodon ne change pas. Une demande que ce lapin avait faite avant son
  mariage dans la Garenne, et qui est acceptée ensuite, reçoit un `Divorce` : la demande est
  reprise et le lapin redevient « Libre » côté Mastodon (jamais deux conjoints).
- **Les noces** d'un couple Mastodon sont fêtées comme celles de la Garenne, par la ligne
  [Anniversaires](anniversaires.md), à la date du mariage gardée depuis la 1.17
  (`nabwarrend_config.mastodon_wed_at`, écrite quand le mariage se fait). Un mariage Mastodon
  d'avant la 1.17 n'a pas de date sûre (pynab ne la gardait pas) : pas de noces.

## États

Libre
```
spouse_handle = None
spouse_state = None
```

Demande faite
```
spouse_handle = "<pair_demandé>"
spouse_state = "proposed"
```

En attente de réponse
```
spouse_handle = "<pair_qui_demande>"
spouse_state = "waiting_approval"
```

Marié
```
spouse_handle = "<pair>"
spouse_state = "married"
```

## Messages

Les parenthèses et leur contenu font partie du message.

* Demande

```(NabPairing Proposal - https://github.com/nabaztag2018/pynab)```

* Acceptation

```(NabPairing Acceptation - https://github.com/nabaztag2018/pynab)```

* Refus

```(NabPairing Rejection - https://github.com/nabaztag2018/pynab)```

* Divorce

```(NabPairing Divorce - https://github.com/nabaztag2018/pynab)```

* Oreilles

```(NabPairing Ears <gauche> <droite> - https://github.com/nabaztag2018/pynab)```

## Transitions

### Libre

#### -> Demande faite

| Événements                                  | Effets                                  |
|---------------------------------------------|-----------------------------------------|
| L'utilisateur saisit le compte d'un pair    | Un message de demande est envoyé au pair |

#### -> En attente de réponse

| Événements                                  | Effets                                  |
|---------------------------------------------|-----------------------------------------|
| Le lapin reçoit un message de demande       | Chorégraphie de demande                 |

#### -> Libre

| Événements                                  | Effets                                   |
|---------------------------------------------|------------------------------------------|
| Le lapin reçoit un message d'acceptation    | Un message de divorce est envoyé au pair |
| Le lapin reçoit un message de refus         | (aucun)                                  |
| Le lapin reçoit un message de divorce       | (aucun)                                  |
| Le lapin reçoit un message d'oreilles       | Un message de divorce est envoyé au pair |

### Demande faite

#### -> Libre

| Événements                                            | Effets                                   |
|-------------------------------------------------------|------------------------------------------|
| L'utilisateur annule la demande                       | Un message de divorce est envoyé au pair |
| Le lapin reçoit un message de refus correspondant     | Chorégraphie de refus                    |
| Le lapin reçoit un message de divorce correspondant   | Chorégraphie de refus                    |

#### -> Marié

| Événements                                              | Effets                                                      |
|---------------------------------------------------------|-------------------------------------------------------------|
| Le lapin reçoit un message d'acceptation correspondant  | Chorégraphie de mariage                                     |
| Le lapin reçoit un message de demande correspondant     | Chorégraphie de mariage, un message d'acceptation est envoyé au pair |

#### -> Demande faite

| Événements                                                 | Effets                                   |
|------------------------------------------------------------|------------------------------------------|
| Le lapin reçoit un message d'acceptation non correspondant | Un message de divorce est envoyé au pair |
| Le lapin reçoit un message de divorce non correspondant    | (aucun)                                  |
| Le lapin reçoit un message de refus non correspondant      | (aucun)                                  |
| Le lapin reçoit un message de demande non correspondant    | Un message de refus est envoyé au pair   |
| Le lapin reçoit un message d'oreilles correspondant        | (aucun)                                  |
| Le lapin reçoit un message d'oreilles non correspondant    | Un message de divorce est envoyé au pair |

### En attente de réponse

#### -> Marié

| Événements                                  | Effets                                                           |
|---------------------------------------------|------------------------------------------------------------------|
| L'utilisateur accepte la demande            | Chorégraphie de mariage et un message d'acceptation est envoyé au pair |

#### -> Libre

| Événements                                             | Effets                                                        |
|--------------------------------------------------------|---------------------------------------------------------------|
| L'utilisateur refuse la demande                        | Chorégraphie de refus (?) et un message de refus est envoyé au pair |
| Le lapin reçoit un message de divorce correspondant    | Chorégraphie de divorce (?)                                   |
| Le lapin reçoit un message de refus correspondant      | (aucun)                                                       |
| Le lapin reçoit un message d'acceptation correspondant | Un message de divorce est envoyé au pair                      |

#### -> En attente de réponse

| Événements                                                 | Effets                                                                  |
|------------------------------------------------------------|-------------------------------------------------------------------------|
| Le lapin reçoit un message de demande correspondant        | Chorégraphie de demande                                                 |
| Le lapin reçoit un message de demande non correspondant    | Chorégraphie de demande et un message de refus est envoyé au pair précédent |
| Le lapin reçoit un message de divorce non correspondant    | (aucun)                                                                 |
| Le lapin reçoit un message de refus non correspondant      | (aucun)                                                                 |
| Le lapin reçoit un message d'acceptation non correspondant | Un message de divorce est envoyé au pair                                |
| Le lapin reçoit un message d'oreilles correspondant        | (aucun)                                                                 |
| Le lapin reçoit un message d'oreilles non correspondant    | Un message de divorce est envoyé au pair                                |

### Marié

#### -> Libre

| Événements                                          | Effets                                                          |
|-----------------------------------------------------|-----------------------------------------------------------------|
| L'utilisateur rompt le mariage                      | Chorégraphie de divorce (?) et un message de divorce est envoyé au pair |
| Le lapin reçoit un message de divorce correspondant | Chorégraphie de divorce (?)                                     |
| Le lapin reçoit un message de refus correspondant   | Chorégraphie de divorce (?)                                     |

### Marié -> Marié

| Événements                                                 | Effets                                       |
|------------------------------------------------------------|----------------------------------------------|
| Le lapin reçoit un message de demande correspondant        | Un message d'acceptation est envoyé au pair  |
| Le lapin reçoit un message d'acceptation correspondant     | (aucun)                                      |
| Le lapin reçoit un message d'oreilles correspondant        | Chorégraphie des oreilles et mouvement des oreilles |
| Le lapin reçoit un message de demande non correspondant    | Un message de refus est envoyé au pair       |
| Le lapin reçoit un message d'acceptation non correspondant | Un message de divorce est envoyé au pair     |
| Le lapin reçoit un message de refus non correspondant      | (aucun)                                      |
| Le lapin reçoit un message de divorce non correspondant    | (aucun)                                      |
| Le lapin reçoit un message d'oreilles non correspondant    | Un message de divorce est envoyé au pair     |
