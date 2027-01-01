**English** · [Français](../README.md)

# nabz documentation

This documentation is for owners of Nabaztag and Nabaztag:tag rabbits fitted with a TagTagTag
board and a Raspberry Pi Zero W. It describes what nabz adds or changes compared with pynab, and
how to use it. The technical details are in the components' READMEs, linked along the way.

## What is nabz?

nabz is a Rust rewrite of [pynab](https://github.com/nabaztag2018/pynab), the software that
brings the rabbit to life on its Raspberry Pi. The rabbit does the same things as with pynab
(clock, weather, air quality, tai chi, Surprise (moods), radio, NFC tags, Magic 8 Ball, books, Mastodon
marriage…), with a few extra features, for a fraction of the memory: the Pi Zero W has only
477 MB, and pynab took about 350 MB of it, with the swap full; with nabz, the rabbit uses about
100 MB (the figure shown by the `/etat` command of [Telegram](telegram.md): total memory minus
available memory).

## What changes compared with pynab

- **No more Python on the rabbit.** The twenty-four services (eleven from pynab, thirteen added) run in
  a single program (`nabz`), the hardware is driven by `nabd-rs`, and the web interface is
  `nabweb-rs`.
- **An open web interface, as with pynab**, which an optional password set on the **System**
  page can protect.
- **Lightweight voice commands**: a closed list of keywords recognised on the rabbit itself,
  instead of pynab's sentence recognition, which is too heavy for the Pi Zero.
- **A choreography generator**: a timeline of the LEDs and ears, an animated preview, and the
  rabbit playing it.
- **A page to set up the microphone**, which measures, compares several settings and picks the
  best one.
- **New services**: a Telegram bot, messages read aloud by the rabbit, birthdays,
  podcasts, Welcome home, the Warren (families of rabbits that move their ears
  together).
- **More robust Wi-Fi**: `nabz-wifi` replaces comitup.
- **Third-party applications**, with their own page behind the same login as the interface: the
  first one is a [Sudoku](sudoku.md) the rabbit plays along with.
- **Signed upgrades**, with an automatic return to the previous version if something goes
  wrong, and recovery after a power cut.
- **Fixes** for pynab defects, listed at the bottom of this page.

## Features

| Feature | In one sentence | Page |
|---|---|---|
| Web interface | The rabbit's settings pages, open as with pynab, with an optional password. | [Web interface](interface-web.md) |
| Microphone setup | A step-by-step assistant that checks the microphone and looks for the best setting for voice commands. | [Microphone](micro.md) |
| NFC tags | The tag applications, including "Shut down the rabbit", and the non-writable tags that the rabbit remembers by their identifier. | [NFC tags](tags-nfc.md) |
| Interactive books | A book left unfinished resumes at the start of the chapter it was left in. | [NFC tags](tags-nfc.md#interactive-books) |
| MQTT and Home Assistant | The rabbit on an MQTT broker: Home Assistant discovers it, shows its state, its button and its tags, and controls it. | [MQTT](mqtt.md) |
| Automations | n8n, Node-RED, Home Assistant without MQTT, Make…: the rabbit sends its events, signed, to a webhook, and obeys the same commands as MQTT through an address protected by a token. | [Automations](automatisations.md) |
| Choreographies | Compose a dance of the LEDs and ears in the web interface, save it, and have it played by the services, an NFC tag, Telegram or Home Assistant (MQTT). | [Choreographies](choregraphies.md) |
| Telegram | Control the rabbit from Telegram: health status, messages, sleep, wake-up, tai chi, restart… | [Telegram](telegram.md) |
| Voice commands | Hold the button, say a keyword, and the rabbit acts. | [Voice commands](commandes-vocales.md) |
| Messages | The rabbit reads aloud the messages written for it on a message server. | [Messages](messages.md) |
| Birthdays | On the day, the rabbit says a birthday wish and sings "Happy birthday"; it also celebrates International Rabbit Day. | [Birthdays](anniversaires.md) |
| Radios | Internet radios, in a list, played from the Services page, Telegram, the voice or an NFC tag. | [Radios](radios.md) |
| Audio books | Books of the public domain read by the volunteers of LibriVox, chosen on a page, started by an NFC tag, resumed where they were left. | [Audio books](livres-audio.md) |
| Podcasts | The rabbit downloads the latest episode of the podcasts it follows, shows it on its LEDs and plays it on request: NFC tag, Telegram, Home Assistant. | [Podcasts](podcasts.md) |
| What's this song? | Experimental: on request, the rabbit listens for 10 seconds and says the title and the artist of the song playing (recognised by Shazam, which only gets a fingerprint of the sound); a history in the interface. | [What's this song?](morceau.md) |
| Exquisite corpses | The rabbit makes up funny sentences with words drawn at random, and says them one to three times a day; /cadavre writes one on Telegram or through the Warren (1.25). | [Exquisite corpses](cadavres.md) |
| Warren | Rabbits married into a family over Nostr: an ear moved on one moves on the others, a press on the head makes a pink wink; chosen people write to the rabbit. | [Warren](garenne.md) |
| Welcome home | The rabbit notices that someone of the house is back from their phone (Bluetooth, no pairing) and greets them; it can sleep while everyone is away. | [Welcome home](accueil.md) |
| Bluetooth speaker | A paired phone plays its music through the rabbit; alerts and the alarm wait for the end, bedtime stops it. Off by default. | [Bluetooth speaker](enceinte-bluetooth.md) |
| Wi-Fi | The rabbit finds its known networks again, or else opens an access point so that you can give it one. | [Wi-Fi](wifi.md) |
| What the rabbit sends | What the rabbit sends by itself on the Internet: the count of the rabbits, asked once, nothing without your yes, and its other contacts. | [What the rabbit sends](envois.md) |
| Upgrades | A section of the System page to install the latest published version, verified and reversible. | [Upgrades](mise-a-jour.md) |
| Installation | Flash the nabz image on an SD card, install nabz on a new rabbit, or move a rabbit from pynab to nabz. | [Installation](installation.md) |
| Startup | The LEDs at startup and shutdown, detection of the NFC or RFID reader. | [Startup](demarrage.md) |
| Sudoku | A sudoku in the browser, which the rabbit plays along with: progress LEDs, ears lowered at a mistake, a dance at the victory, a hint by a press on its head. | [Sudoku](sudoku.md) |
| Third-party applications | The contract of the programs added to the rabbit with their own page (manifest, units without privileges, same login as the interface), and how to install one. | [Third-party applications](applications-tierces.md) |
| nabzctl | The rabbit from the command line, in place of pynab_cli: state, ears, packets of the protocol, services, logs, volume, backup and restoration. | [nabzctl](nabzctl.md) |
| Building | Build the programs yourself, for the Pi Zero W (ARMv6) and beyond. | [Building](compilation.md) |

## The rabbit's programs

| Program | Role |
|---|---|
| `nabd-rs` | Drives the hardware (LEDs, ears, button, sound, NFC reader, microphone) and talks to the services. |
| `nabz` | The twenty-four services, including the MQTT link with Home Assistant, in a single process. |
| `nabz-kws` | Keyword recognition, started only for the duration of a listening session. |
| `nabweb-rs` | The web interface. |
| `nabz-wifi` | Wi-Fi: known networks, access point and portal. |
| `nabz-bt` | The presence of the phones over Bluetooth ([Welcome home](accueil.md)), started on demand, the only one to speak HCI to the chip; it also hides the rabbit after a phone is paired ([Bluetooth speaker](enceinte-bluetooth.md)). |
| `nabz-upgrade` | Upgrading from the published versions. |
| `nabzctl` | The [administration from the command line](nabzctl.md), backup and restoration included. |
| `nabz-sudoku` | The [Sudoku](sudoku.md), first [third-party application](applications-tierces.md), stopped by default. |

## Fixes compared with pynab

pynab defects fixed along the way:

- tomorrow's weather announces tomorrow's maximum temperature (pynab gave today's);
- tai chi and Surprise are scheduled right from startup, even with no date saved;
- air quality (aqicn.org) is queried over HTTPS;
- the Magic 8 Ball gives control back after 10 seconds if the button is not released;
- choreography palette 7, which made pynab crash, is picked at random;
- a sleep request waiting behind others no longer loops;
- a triple click shuts the rabbit down even while the radio is playing;
- the volume set in the interface sticks: it goes through the sound card's mixer daemon, which
  immediately cancelled a direct setting;
- the radio responds to a new voice command, "radio";
- the weather no longer goes silent on an unknown sky description: it falls back on the
  Météo-France pictogram, and otherwise announces the day and the temperature without the sky
  (pynab #371);
- outside mainland France (La Réunion…), the weather no longer asks for rain in the next hour,
  which Météo-France does not provide there (pynab #442);
- the error sounds of the weather and air quality exist in every language, and the rabbit says
  when the weather could not be downloaded (pynab #292, see
  [The added sounds](sons.md));
- an NFC tag that has just been written is no longer seen as a new tag: the "sleep" tag no
  longer puts the rabbit to sleep while you are setting it up (pynab #389);
- the LED breathing is smooth: 40 cosine steps instead of 10 linear steps (pynab #458).

The changes in each version are in [The versions](versions.md).

The complete list, with the intended differences of each program, is in
[nabz-rs/README.en.md](../../nabz-rs/README.en.md) and
[nabz-rs/nabweb-rs/README.en.md](../../nabz-rs/nabweb-rs/README.en.md) ("Intentional differences
from Django").

## Going further

- [The versions](versions.md): what each published version changes.
- [The added sounds](sons.md): the sounds generated by speech synthesis, and their licences.
- [Repository README](../../README.en.md): overview, hardware, branches.
- [nabz-rs/README.en.md](../../nabz-rs/README.en.md): the Rust programs.
- [Documentation for contributors](dev/README.md): architecture, writing a service,
  security, test battery, working without a rabbit, image, publishing releases; and
  [Contributing](../../CONTRIBUTING.en.md).
- [PROTOCOL.en.md](../../PROTOCOL.en.md): the protocol between `nabd-rs` and the services.
- [The Mastodon marriage protocol](protocole-mastodon.md): the messages two rabbits exchange to
  get married and move their ears together, shared with pynab.
- [The Warren protocol](protocole-garenne.md): the Nostr messages the rabbits of a family
  exchange, specific to nabz.
- [Nostr in nabz](nostr.md): the Nostr core shared by the services (relays, key, check of the
  messages), for whoever writes a service.
