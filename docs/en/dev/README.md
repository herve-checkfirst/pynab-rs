**English** · [Français](../../dev/README.md)

# Documentation for contributors

For whoever wants to change nabz, review it or publish a release of it. The documentation for
rabbit owners is in [docs/en/](../README.md). To propose a change, start with
[Contributing](../../../CONTRIBUTING.en.md).

| Page | For |
|---|---|
| [Architecture](architecture.md) | The programs of the rabbit, who talks to whom, where the data is, who runs as root, the logs. |
| [Writing a service](ecrire-un-service.md) | Adding a service, step by step, on the example of the Magic 8 Ball (`nab8balld`): database, nabz, card, translations, tests. |
| [Security model](securite.md) | What nabz protects, how, and what it leaves open on purpose. |
| [The Docker environment](environnement.md) | Building, testing with PostgreSQL, opening the interface without a rabbit (`nabz-rs/dev/compose.yaml`). |
| [Working without a rabbit](sans-lapin.md) | What can be tried without a rabbit, with what, and what needs the real one. |
| [The test battery](batterie.md) | The full test battery (except the full image build, the switchovers and the Warren: see the page), before a pull request or a release (`nabz-rs/batterie.sh`). |
| [Building and testing the image](image.md) | The SD card image, its pitfalls, and what ARMv7 will take. |
| [Publishing a release](publier.md) | For maintainers: number, notes, package, upgrade, signature. |
| [Boot time](demarrage.md) | Measuring the rabbit's startup, and what made it shorter, version by version, with the measured gains. |
| [Deploying by hand](deployer-a-la-main.md) | Installing nabz piece by piece on a rabbit, setting up PostgreSQL. |
| [Audiobooks from LibriVox](livres-audio.md) | Design note (1.13): finding a book, listening with a tag, resuming where it was closed. |
| [The Bluetooth speaker](enceinte-bluetooth.md) | Design (not shipped yet): the rabbit as a phone's speaker, the options, Welcome home, security, the decisions; and [its trial on a real rabbit](essai-enceinte-bluetooth.md). |

Elsewhere in the repository:

- [Building nabz](../compilation.md): ARMv6, and what would be possible beyond;
- [nabz-rs/README.en.md](../../../nabz-rs/README.en.md): the crates, the services, nabd-rs, nabzctl;
- [nabz-rs/nabweb-rs/README.en.md](../../../nabz-rs/nabweb-rs/README.en.md): the interface, the
  database schema, the intended differences with Django;
- [PROTOCOL.en.md](../../../PROTOCOL.en.md): the nabd protocol;
- [Third-party applications](../applications-tierces.md): the contract of added programs;
- [nabz-rs/image/README.en.md](../../../nabz-rs/image/README.en.md): the SD card image in detail.
