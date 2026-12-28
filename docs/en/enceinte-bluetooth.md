**English** · [Français](../enceinte-bluetooth.md)

# The Bluetooth speaker

A phone paired with the rabbit plays its music through it, as through a Bluetooth speaker. Alerts
and the alarm wait for the end of the music; bedtime stops it. The speaker is **off by
default**: you turn it on in the **Services** page of the web interface.

[Back to the contents](README.md)

## Before you start

- The rabbit's Bluetooth must be prepared, as for
  [Welcome home](accueil.md#setting-up-bluetooth-once): it is done already on a rabbit installed
  from the nabz image.
- The rabbit's system must be Raspbian 13 (Trixie), that of the nabz image: Raspbian 11 has no
  BlueALSA, the program that receives the music.
- The first time, the rabbit must be connected to the Internet: it installs BlueALSA (a few MB).

## Turning the speaker on

In the web interface, **Services** page, **House** section, **Bluetooth speaker** row: click
**Turn on**. The row says "Turning on…" as long as it takes (a few minutes the first time), then
shows the speaker on. It stays on after a restart of the rabbit.

If it does not turn on, the row says why:

| What the row says | What to do |
|---|---|
| The Bluetooth of the rabbit is not installed. | Prepare it once (see [Setting up Bluetooth](accueil.md#setting-up-bluetooth-once)), then try again. |
| The Bluetooth of the rabbit does not answer. | Restart the rabbit (System page), then try again. |
| The system of this rabbit is too old for the speaker. | Move the rabbit to Raspbian 13 (see [Installation](installation.md)). |
| The rabbit could not install what the speaker needs. | Check that the rabbit is connected to the Internet, then try again. |
| The speaker does not start. | Restart the rabbit, then try again; otherwise, the log: `journalctl -u nabz-enceinte-bluetoothd -u nabz-enceinte-bluealsa`. |

## Pairing a phone

1. In the **Bluetooth speaker** row, click **Pair a phone**. The rabbit becomes visible for
   2 minutes; the bottom LED of the rabbit is blue meanwhile. Keep the phone in hand.
2. On the phone, open the Bluetooth settings and choose the rabbit, by its name: that of the
   **Messages** row (the rabbit's name), or "Nabaztag" if it has none.
3. The rabbit plays a sound: the phone is paired. The window closes, and the phone appears in the
   **Paired phones** list.

The first phone that pairs is kept; another one must wait for a new window. The rabbit keeps
**4 phones** at most: to pair a fifth one, forget one first. No code is asked (the rabbit has no
screen nor keyboard): that is why the window is short.

## Listening

Start some music on the phone: it comes out of the rabbit, with the choreography of a radio. The
phone's volume and the rabbit's both apply.

- **Stop**: a press on the rabbit's head, or **Stop** in the Rabbit page; the music is paused on
  the phone too.
- **Pause** on the phone: the rabbit is free again after a few seconds.
- **Two phones**: the first that plays keeps the rabbit until it pauses; the other plays on its
  own speaker.
- **An alert, the alarm, a message** wait for the end of the music, as during a radio.
- **Bedtime** (Clock row) stops the music, then the rabbit falls asleep.
- **Dormir** (Sleep: Rabbit page, Telegram, the voice…) stops the music too.
- **During sleep**, starting the music again on the phone wakes the rabbit for the time of the
  music (for a bedridden person, for instance); it goes back to sleep afterwards, if it is still
  time to sleep.

## Forgetting a phone

**Forget**, next to a phone, opens a window that asks "Forget this phone?"; **Forget**, in the
window, erases its pairing. To find it again, it will have to be paired again. Also forget the
rabbit in the phone's Bluetooth settings.

## Turning the speaker off

**Turn off**, in the row: off, the speaker no longer receives the phones, also after a restart.
The paired phones stay in the list: turn the speaker on again to find them. BlueALSA stays installed.

## Privacy and security

- The **name a phone gives** (often its owner's name) is shown in the row only: nabz neither
  keeps it nor writes it in any log. Nor its Bluetooth **address**: nabz writes it nowhere, and
  the Bluetooth daemons of the speaker keep only their critical messages in the log.
- Speaker on, the rabbit is **reachable** over Bluetooth by anyone in range, like any speaker,
  but **invisible** outside the pairing window, and it refuses any pairing outside it. After every
  window, nabz checks with the chip that the rabbit is no longer visible.
- Only the services of a speaker are offered (music playback and its controls): no hands-free
  phone, no network, no keyboard.
- A paired phone can play music on the rabbit at any hour: the quiet hours do not apply, the
  person starts the music.

## With Welcome home

The speaker and [Welcome home](accueil.md) share the Bluetooth chip: both work together. Speaker
on, the rabbit stays reachable by the paired phones between two questions of Welcome home; a phone
that plays is seen at home.

## Limits

- Wi-Fi and Bluetooth share one antenna: during the music, Wi-Fi is slower, and a big download
  (an upgrade, a podcast) can make the sound stutter.
- The sound comes a little late: noticeable with a video.
- No phone call on the rabbit: the call stays on the phone.

The design, the trial and their measurements: [design notes](dev/enceinte-bluetooth.md).
