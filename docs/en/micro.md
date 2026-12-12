**English** · [Français](../micro.md)

# Setting up the microphone

The **Microphone** page of the web interface checks the rabbit's microphone, says which channel
to use, and looks for the gain setting that gives the clearest voice for the
[voice commands](commandes-vocales.md). It is a step-by-step assistant: you do not need to know
anything about sound to use it.

[Back to contents](README.md)

## Why set up the microphone

The microphone differs from one rabbit to another. On the rabbit used to develop nabz:

- the left channel is unusable: saturated, with a constant offset;
- a strong hum sits between 8 and 25 Hz;
- too much gain saturates both channels.

The voice command model was trained on recordings made with a precise setting (capture 39,
boost 3). A microphone that is too faint, saturated, or listened to on the wrong channel makes
the words poorly understood.

Check the microphone:

- if voice commands are often misunderstood;
- after a hardware change (board, microphone);
- on a new rabbit.

## Where to find it

Web interface, **System** page, **Hardware** section: **Microphone…** button. The button only appears if the sound card has an input. The page is
also at the `/micro/` address of the interface.

## Before you start

- Choose a quiet moment: no radio, television or conversation nearby.
- The rabbit must be idle: awake, and not playing anything. If it is asleep, wake it up first.
- Stand about 30 cm from the rabbit, and keep the same distance throughout the test.
- Allow one minute for the check, and a few minutes for the search for the best setting (nine
  trials of two recordings each).

For each recording, the rabbit plays a short sound, then its nose turns purple while it records.

## Step by step

### 1. The check

1. Click **Start the check**. The page shows "Silence, please: do not speak for a few
   seconds…". The rabbit records 3 seconds of silence: say nothing.
2. The page then shows "Stand about 30 cm from the rabbit. After its sound, speak normally, for
   example: « quelle heure est-il ? »" (what time is it?). Click **I am ready**.
3. After the sound, say the sentence in a normal voice. The rabbit records 4 seconds.
4. The table of measurements appears, one column per channel (left and right), with a verdict
   per channel and a sentence saying what to do. See [Reading the table](#reading-the-table).

If the verdict of the channel in use is "Clear", you can stop there.

### 2. Looking for the best setting

After the check, the page offers **Look for the best setting**. The rabbit tries nine gain
settings. For each one:

1. "Setting n of 9: silence, please…": say nothing;
2. "Setting n of 9: after the sound, say « quelle heure est-il ? »": say the same sentence
   again, at the same distance, in the same tone.

A progress bar follows the trials. **Stop** interrupts the search at the end of the current
trial; the proposal is then made with the settings already tried.

The nine settings range from +25 to +41 dB of total gain:

| Trial | Capture | Boost | Total gain |
|---|---|---|---|
| 1 | 39 | 1 | +25 dB |
| 2 | 31 | 2 | +26 dB |
| 3 | 23 | 3 | +29 dB |
| 4 | 47 | 1 | +31 dB |
| 5 | 39 | 2 | +32 dB |
| 6 | 31 | 3 | +35 dB |
| 7 | 55 | 1 | +37 dB |
| 8 | 47 | 2 | +38 dB |
| 9 | 39 | 3 | +41 dB |

"Capture" is the sound card's recording volume, "boost" the microphone amplification (0, +13,
+20 or +29 dB); the boost alone would be too coarse, hence the combinations.

At the end, the page shows a table of the trials (for each channel: the voice peak and the gap
between the voice and the noise) and its proposal, for example: "Proposed setting: capture 39,
boost 3 (41 dB), channel right (1)."

The proposal is the trial with the best ratio between voice and noise, without saturation, with
a voice peak between −12 and −3 dBFS. If no trial is suitable, the page says so: "No setting
gives a clear voice without saturation: speak a little louder or closer, then try again."

### 3. Applying

**Apply** saves the proposal: the microphone gain and the voice command channel. The page
confirms: "The setting is kept. The voice commands use it from now on." Nothing needs
restarting.

Until you click **Apply**, nothing is saved: during the trials, the gains only change for the
duration of the recording, then go back to their previous value, even after an error.

### 4. Going back

The first time you apply a setting, the old one is put aside. **Restore the previous setting**,
at the bottom of the page, brings it back. The page answers "The previous setting is
restored.", or "The setting in place is already the original one." if there is nothing to
restore.

Going back only affects the microphone: the loudspeaker volume stays as you have set it since.

## Reading the table

| Row | What it is | Good sign |
|---|---|---|
| Background noise (dBFS) | The level of the silence, after the filter that cuts below 100 Hz. | Low: −50 dBFS or less. |
| Hum below 100 Hz | The part of the silence below 100 Hz, cut before recognition. | Does not matter as long as the background noise stays low. |
| Constant offset | The average of the signal, as a share of full scale. | Close to 0; above 10 %: unusable. |
| Saturation in silence | The share of clipped samples during the silence. | 0; above 0.1 %: unusable. |
| Voice level (dBFS) | The loudest second and a half of speech: what recognition listens to. | |
| Voice peak (dBFS) | The loudest sample of speech. | Between −12 and −3 dBFS; below −20 dBFS: "Too faint". |
| Saturation of the voice | The share of clipped samples during speech. | 0, otherwise "Saturated". |
| Voice above the noise (dB) | The voice level minus the background noise. | 15 dB or more, otherwise "Too faint". |

dBFS measures a level relative to the maximum the sound card can record: 0 dBFS is that maximum,
so the values are negative, and the closer they are to 0, the louder the sound.

### The verdicts

| Verdict | Colour | Meaning | What to do |
|---|---|---|---|
| Clear | green | The voice is clear, well above the background noise. | Nothing. |
| Too faint | orange | The voice is too faint, or too close to the background noise. | Speak closer, or look for the best setting. |
| Saturated | orange | The voice is too loud and gets distorted. | Look for the best setting. |
| Unusable | red | The channel saturates or is offset even in silence, or records nothing. | Nothing if the other channel is good: the page will choose it. If no channel is usable, check the microphone, or look for the best setting. |

The best channel is the one with the best verdict, then the best ratio between voice and noise.
Below the table, the page says which one the voice commands use: "The voice commands use the
best channel, …", or, if it is not the best one, "The best channel is …, but the voice commands
use …: look for the best setting, then apply it."

### Two different thresholds

The verdict says "Too faint" below −20 dBFS of peak (or below 15 dB above the noise), whereas
the search aims for a peak between −12 and −3 dBFS. So:

- a "Clear" voice at −15 dBFS of peak is not picked by the search, which prefers a slightly
  louder setting;
- the search may propose a "Too faint" trial: at the right peak level, without saturation, but
  less than 15 dB above the noise, when no trial does better. The rabbit is noisy: speaking
  closer helps.

## The channel

The rabbit's microphone records two channels, left (0) and right (1). The voice commands listen
to only one: the right one by default, or the one chosen on this page.

An administrator can also force the channel through the `NABD_KWS_CHANNEL` variable of the
`nabd-rs` service. In that case it wins, and the page says so: "NABD_KWS_CHANNEL is set in
nabd-rs.service: it decides the channel, whatever this page applies."

## Error messages

| Message | What to do |
|---|---|
| "The rabbit is busy, trying again…" | Nothing: the rabbit is playing something (the time, a message…). The page tries again, five times, three seconds apart. |
| "The rabbit is busy: wait until it is idle, then try again." | Wait for the end of what it is playing; if it is asleep, wake it up. |
| "The rabbit is busy: the search stops with the settings tried so far." | The rabbit fell asleep, or stayed busy for too long. The proposal covers the trials done; run it again later for the others. |
| "The microphone could not record (see the journal of nabd)." | See the journal: `journalctl -u nabd-rs`. |
| "Nabd is not running." | The hardware program is stopped: `systemctl status nabd-rs`. |

## What the page does behind the scenes

For those who want to know, or to go back by hand:

- **Apply** rewrites only three lines of `/var/lib/tagtagtag-sound/mixer.conf`, the file of the
  daemon that sets up the sound card at startup: `microphone-enabled=true`,
  `input1-base=<boost>` and `capture-base=<capture>`. The other lines and the comments stay as
  they are. The first time, a copy is made: `mixer.conf.avant-calibration`. The daemon reads the
  file again immediately.
- The channel goes into `/var/lib/nabz/micro.json` (for example `{"channel": 1}`), read again
  for each voice command.
- No recording is kept: each recording is measured, then forgotten.
- During a recording, as during a voice command, the NFC reader of the 2022 cards stops looking
  for tags: its field disturbs the left microphone. It starts again right after. A tag
  already on the nose is not counted twice; one put on during the pause is seen at the end.

Going back by hand, as root: put back into `mixer.conf` the `microphone-enabled`,
`input1-base` and `capture-base` lines from `mixer.conf.avant-calibration` (the whole copy
would also bring back the old loudspeaker volume), then:

```sh
rm -f /var/lib/tagtagtag-sound/mixer.conf.avant-calibration /var/lib/nabz/micro.json
kill -USR1 "$(cat /run/tagtagtag-mixerd.pid)"
```

Measuring the microphone by hand, over SSH (nothing else must be listening to the microphone at
the same time):

```sh
arecord -q -D plughw:CARD=tagtagtagsound -f S16_LE -r 16000 -c 2 -t raw -d 3 | /opt/nabz/bin/nabz-kws micro measure
```

The technical details (packets exchanged with `nabd-rs`, computing the verdicts) are in
[nabz-rs/kws/README.en.md](../../nabz-rs/kws/README.en.md), "Setting the microphone".
