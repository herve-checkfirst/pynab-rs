**English** · [Français](../protocole-mastodon.md)

# The Mastodon marriage protocol

Two rabbits get married through direct messages on Mastodon, then each one copies the other's
ear movements (Services page, Messages category, Mastodon row). This is pynab's protocol
(`nabmastodond`), unchanged so that a rabbit running nabz can marry a rabbit still running
pynab; nabz implements it in `nabz-rs/src/services/mastodon.rs`. The messages end with the
address of the pynab project: it is part of the protocol and must not change. The text below is
the file `nabmastodond/ProposalProtocol.md` from the pynab repository, kept verbatim, typos
included; "(?)" marks what pynab left undecided.

[Back to contents](README.md)

## With the Warren (1.17)

The protocol does not change by a character; since 1.17, it fits with the [Warren](garenne.md),
as a rabbit has one spouse only:

- **Married on Mastodon** ("Married", or a proposal on: "Proposed", "Waiting approval"), the
  rabbit neither proposes nor accepts a marriage in the Warren: the Warren row says "Already
  married on Mastodon (with …): a rabbit has one spouse only. To marry in the Warren, divorce
  first in the Mastodon row." (or, for a proposal under way, "A marriage is under way on
  Mastodon…"), and a marriage code accepted on it is refused ("This rabbit is already married").
  It welcomes no kit (a Mastodon couple has no burrow in the Warren), but it can stay the kit of
  its parents of the Warren, and have crushes.
- **Married in the Warren** (a spouse), or with a code of the Warren under way (a marriage code
  given, or a code typed), the Mastodon row offers no proposal any more: "Already married in the
  Warren (with …): a rabbit has one spouse only. To marry on Mastodon, divorce first in the Warren
  row." The page also refuses a proposal sent from another tab, or the acceptance of a proposal
  received. A proposal received through Mastodon gets **no answer**: silence is a refusal. It
  stays "Proposed" on the other rabbit, which can cancel it; an automatic Rejection would make the
  Mastodon account post one message per proposal, from anyone. The state of this rabbit on the
  Mastodon side does not change. A proposal this rabbit had sent before its marriage in the
  Warren, and accepted afterwards, gets a `Divorce`: the proposal is taken back and the rabbit is
  "Free" again on the Mastodon side (never two spouses).
- **The anniversaries** of a Mastodon couple are celebrated as those of the Warren, by the
  [Birthdays](anniversaires.md) row, on the wedding date kept since 1.17
  (`nabwarrend_config.mastodon_wed_at`, written when the marriage is made). A Mastodon marriage
  from before 1.17 has no sure date (pynab did not keep it): no anniversaries.

## States

Free
```
spouse_handle = None
spouse_state = None
```

Proposed
```
spouse_handle = "<proposed_peer>"
spouse_state = "proposed"
```

Waiting approval
```
spouse_handle = "<proposing_peer>"
spouse_state = "waiting_approval"
```

Married
```
spouse_handle = "<peer>"
spouse_state = "married"
```

## Messages

Parentheses and text in parentheses must be included in the message.

* Proposal

```(NabPairing Proposal - https://github.com/nabaztag2018/pynab)```

* Acceptation

```(NabPairing Acceptation - https://github.com/nabaztag2018/pynab)```

* Rejection

```(NabPairing Rejection - https://github.com/nabaztag2018/pynab)```

* Divorce

```(NabPairing Divorce - https://github.com/nabaztag2018/pynab)```

* Ears

```(NabPairing Ears <left> <right> - https://github.com/nabaztag2018/pynab)```

## Transitions

### Free

#### -> Proposed

| Events                              | Outputs                           |
|-------------------------------------|-----------------------------------|
| User enters the account of a peer   | A propose DM is sent to peer      |

#### -> Waiting approval

| Events                              | Outputs                           |
|-------------------------------------|-----------------------------------|
| Nabaztag receives a proposal DM     | Proposal choregraphy              |

#### -> Free

| Events                              | Outputs                                                |
|-------------------------------------|--------------------------------------------------------|
| Nabaztag receives an acceptation DM | A divorce DM is sent to peer                           |
| Nabaztag receives a rejection DM    | (none)                                                 |
| Nabaztag receives a divorce DM      | (none)                                                 |
| Nabaztag receives an ears DM        | A divorce DM is sent to peer                           |

### Proposed

#### -> Free

| Events                                    | Outputs                           |
|-------------------------------------------|-----------------------------------|
| User cancels the proposal                 | A divorce DM is sent to peer      |
| Nabaztag receives a matching rejection DM | Rejection choregraphy             |
| Nabaztag receives a matching divorce DM   | Rejection choregraphy             |

#### -> Married

| Events                                      | Outputs                                                |
|---------------------------------------------|--------------------------------------------------------|
| Nabaztag receives a matching acceptation DM | Wedding choregraphy                                    |
| Nabaztag receives a matching proposal DM    | Wedding choregraphy, an acceptation DM is sent to peer |

#### -> Proposed

| Events                                          | Outputs                           |
|-------------------------------------------------|-----------------------------------|
| Nabaztag receives a non-matching acceptation DM | A divorce DM is sent to peer      |
| Nabaztag receives a non-matching divorce DM     | (none)                            |
| Nabaztag receives a non-matching rejection DM   | (none)                            |
| Nabaztag receives a non-matching proposal DM    | A rejection DM is sent to peer    |
| Nabaztag receives a matching ears DM            | (none)                            |
| Nabaztag receives a non-matching ears DM        | A divorce DM is sent to peer      |

### Waiting approval

#### -> Married

| Events                              | Outputs                                                 |
|-------------------------------------|---------------------------------------------------------|
| User accepts the proposal           | Wedding choregraphy & An acceptation DM is sent to peer |

#### -> Free

| Events                                      | Outputs                                                    |
|---------------------------------------------|------------------------------------------------------------|
| User rejects the proposal                   | Rejection choregraphy (?) & A rejection DM is sent to peer |
| Nabaztag receives a matching divorce DM     | Divorce choregraphy (?)                                    |
| Nabaztag receives a matching rejection DM   | (none)                                                     |
| Nabaztag receives a matching acceptation DM | A divorce DM is sent to peer                               |

#### -> Waiting approval

| Events                                          | Outputs                                                        |
|-------------------------------------------------|----------------------------------------------------------------|
| Nabaztag receives a matching proposal DM        | Proposal choregraphy                                           |
| Nabaztag receives a non-matching proposal DM    | Proposal choregraphy & A rejection DM is sent to previous peer |
| Nabaztag receives a non-matching divorce DM     | (none)                                                         |
| Nabaztag receives a non-matching rejection DM   | (none)                                                         |
| Nabaztag receives a non-matching acceptation DM | A divorce DM is sent to peer                                   |
| Nabaztag receives a matching ears DM            | (none)                                                         |
| Nabaztag receives a non-matching ears DM        | A divorce DM is sent to peer                                   |

### Married

#### -> Free

| Events                                    | Outputs                                                |
|-------------------------------------------|--------------------------------------------------------|
| User breaks the wedding                   | Divorce choregraphy (?) & A divorce DM is sent to peer |
| Nabaztag receives a matching divorce DM   | Divorce choregraphy (?)                                |
| Nabaztag receives a matching rejection DM | Divorce choregraphy (?)                                |

### Married -> Married

| Events                                          | Outputs                                    |
|-------------------------------------------------|--------------------------------------------|
| Nabaztag receives a matching proposal DM        | An acceptation DM is sent to peer          |
| Nabaztag receives a matching acceptation DM     | (none)                                     |
| Nabaztag receives a matching ears DM            | Ears choregraphy + ears movement           |
| Nabaztag receives a non-matching proposal DM    | A rejection DM is sent to peer             |
| Nabaztag receives a non-matching acceptation DM | A divorce DM is sent to peer               |
| Nabaztag receives a non-matching rejection DM   | (none)                                     |
| Nabaztag receives a non-matching divorce DM     | (none)                                     |
| Nabaztag receives a non-matching ears DM        | A divorce DM is sent to peer               |
