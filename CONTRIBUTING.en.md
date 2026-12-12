**English** · [Français](CONTRIBUTING.md)

# Contributing to nabz

Thank you for wanting to help the rabbits. This page says how to propose a change, what a pull
request is expected to hold, and how it is reviewed. The documentation for contributors is in
[docs/en/dev/](docs/en/dev/README.md).

## The product rule: "can my mother do it?"

Before any change, one question: would someone who knows nothing about computers be able to use
it?

- **The basic functions work without jargon and without SSH**: flashing the card, connecting it
  to Wi-Fi, setting up the services in the interface, upgrading. Nothing to type in a terminal, no
  technical word in the interface when an everyday word will do.
- **Extra security is chosen afterwards, as an option**: a password, SSH access, applications
  installed from an address. It must never get in the way of a first setup.
- **But never a vulnerability by default**: nothing open from the start that would hand the
  rabbit to a stranger (see the [security model](docs/en/dev/securite.md)).

## Proposing a change

1. **A significant change is discussed first**, in an issue: what it brings to the rabbit's
   owner, what it costs (memory of the Pi Zero, complexity).
2. **A branch**, from `main`, and one commit per logical change, each with a message that says
   what changes and why.
3. **The tests**: the full [battery](docs/en/dev/batterie.md) passes on your machine
   (`nabz-rs/batterie.sh`). For the interface, the
   [Docker environment](docs/en/dev/environnement.md) (`docker compose up` in `nabz-rs/dev/`);
   for the rest, [working without a rabbit](docs/en/dev/sans-lapin.md), then, if possible, a
   real rabbit.
4. **The pull request** says what changes, how it was tried, and what was not (on a real
   rabbit, for example).

## What a pull request is expected to hold

- [ ] `cargo fmt`: the code is formatted (cargo is run in `nabz-rs/`).
- [ ] `cargo clippy -- -D warnings`, for the machine and for the rabbit (ARMv6:
      `./batterie.sh clippy-arm`): no warnings.
- [ ] **Tests** for what changes, edge cases included; the tests that need PostgreSQL marked
      `#[ignore]` (and, in the `nabz` crate (`nabz-rs/src/`), `postgres` in their name).
- [ ] The full **battery** passes (`nabz-rs/batterie.sh`).
- [ ] The **documentation** up to date, in French and in English, **aligned**: same content,
      same sections (`docs/` and `docs/en/`, `*.md` and `*.en.md`).
- [ ] The **interface texts** in English in the code, translated into French
      (`nabz-rs/nabweb-rs/locale/nabweb-rs/fr_FR/LC_MESSAGES/nabweb-rs.po`).
- [ ] A new **migration** for any schema change, never a released migration modified
      ([Writing a service](docs/en/dev/ecrire-un-service.md)).
- [ ] The **scripts** clean for `shellcheck`; Docker images and dependencies **pinned** (digest,
      commit, `Cargo.lock`).
- [ ] No secret, no personal data: no real IP address (examples in `192.0.2.0/24`), no network
      name, MAC address or e-mail address; made-up first names in the examples.

## The languages

The code, its comments and its logs are in English. The documentation is in French (the
reference) and in English. The scripts and the systemd units are commented in French. Test
names follow the language of those already in the file.

## The review

Each pull request is reviewed along this grid. Better go through it yourself first.

| Axis | The question |
|---|---|
| **Simplicity** | Nothing more than needed? No `null` case, condition or abstraction that serves no purpose, no code for a need that does not exist yet. |
| **Clarity** | Names say what they designate; comments say why, not what the code already says; the documentation reads without knowing the code. |
| **Security** | Inputs from outside (network, files, interface) checked; no secret in the repository nor in a log; as few rights as possible; pinned dependencies. |
| **Consistency** | The same word for the same thing everywhere (code, interface, documentation, FR and EN), the same structures as the neighbouring code, complete documentation. |
| **Edge cases and tests** | What happens when it is empty, too big, cut off in the middle, run twice, without network; a test for each of those cases that matters. |
| **Rust** | No `unsafe` outside the `-sys` crates; no panic on an input; ownership and types that state the intent; async without blocking; ARMv6 cross-compilation (Pi Zero W); memory (477 MB for the whole rabbit). |

## Reporting a vulnerability

No public issue for a vulnerability: a private report, through the **Security** tab of the
repository on GitHub ("Report a vulnerability"). Say what is affected, how to reproduce it, and
on which version.

## The licence

nabz is under the GPL 3.0 licence, like pynab ([LICENSE](LICENSE)). A contribution is published
under the same licence.

## The contributors' pages

- [Architecture](docs/en/dev/architecture.md)
- [Writing a service](docs/en/dev/ecrire-un-service.md)
- [Security model](docs/en/dev/securite.md)
- [The Docker environment](docs/en/dev/environnement.md)
- [Working without a rabbit](docs/en/dev/sans-lapin.md)
- [The test battery](docs/en/dev/batterie.md)
- [Building and testing the image](docs/en/dev/image.md)
- [Publishing a release](docs/en/dev/publier.md)
- [Deploying by hand](docs/en/dev/deployer-a-la-main.md)
