**English** · [Français](README.md)

# kws: the rabbit's voice commands

Embedded **keyword** recognition, replacing Kaldi and Snips (too heavy for the
Pi Zero): a closed vocabulary, a small convolutional network (DS-CNN) exported to ONNX and run
by [tract](https://github.com/sonos/tract) (pure Rust), on the rabbit itself.

The features (16 kHz log-mel, 40 bands, 148 frames for 1.5 s: `src/features.rs`)
are computed by the **same Rust code** for training and on the rabbit: the model always
sees the same numbers.

Classes of the `kws-v1` model (`modele/`):

| Class | What you say | Intent sent by nabd-rs |
|---|---|---|
| `dis_moi` | "dis-moi", "dis-moi lapin" (tell me, tell me rabbit) | `nab8balld/8ball` |
| `dodo` | "dodo", "au dodo !" (bedtime) | `nabclockd/sleep` |
| `heure` | "quelle heure", "quelle heure est-il ?" (what time is it) | `nabclockd/clock` |
| `meteo` | "météo", "la météo" (weather) | `nabweatherd/forecast` (today) |
| `meteo_demain` | "météo demain", "la météo de demain" (tomorrow's weather) | `nabweatherd/forecast` (tomorrow) |
| `pollution` | "pollution", "la pollution" | `nabairqualityd/forecast` |
| `radio` | "radio", "la radio" | `nabradio/play` |
| `surprise` | "surprise", "surprise !" | `nabsurprised/surprise` |
| `taichi` | "taï-chi", "le taï-chi" | `nabtaichid/taichi` |
| `autre` | any other word or sentence | nothing (not understood) |
| `silence` | nothing, background noise | nothing (not understood) |

## The `nabz-kws` binary

A single binary, training tool on the server and listener on the rabbit:

```sh
nabz-kws dataset --speech DIR [--background DIR] --out DIR   # training set
nabz-kws classify MODELE.onnx CLASSES.json FICHIER…          # recognises wav or mp3 files
nabz-kws bench MODELE.onnx [N]                               # speed and memory
nabz-kws listen [--model M] [--classes C] [--rate 16000] [--channels 2] [--channel 1]
nabz-kws micro measure [--json] [--channels 2]               # microphone levels (see below)
```

`listen` is started by nabd-rs while the button is pressed: it reads raw S16_LE PCM on
standard input until its end, keeps the last 4 seconds of one channel (the **right** one by
default: the rabbit's left one is very noisy), takes the loudest 1.5 s window from it and writes
one JSON line:

```json
{"class":"meteo","probability":0.97}
```

Exit code 0 if recognition ran, anything else otherwise (model missing, wrong
options…). Default paths: `/opt/nabz/share/kws/kws.onnx` and `kws.json`.

The slight hiss used in training (±0.001) is added to every recording: without it, a
digital silence (empty input, muted microphone) was taken for "météo" at 99 %.

## On the nabd-rs side

Button held for 2 s while the rabbit is idle: state `recording`, purple nose, sound
`asr/listen.mp3`, then `arecord -D plughw:CARD=tagtagtagsound -f S16_LE -r 16000 -c 2 -t raw`
writes into a pipe read by `nabz-kws listen`. On release (or after 5 s), arecord receives
SIGTERM, `asr/acquired.mp3` is played during recognition (5 s at most, otherwise nabz-kws is
killed), then the `asr_event` event goes to the services (`asr/<app>`, `asr/*`), or the sound
`asr/failed/*.mp3` if nothing was understood (class `autre` or `silence`, or probability below the
threshold). Nothing of the recording is kept; the log gives the class, the probability and
the durations.

Settings, through environment variables of `nabd-rs.service` (`Environment=`), all optional:

| Variable | Default |
|---|---|
| `NABD_KWS` | `/opt/nabz/bin/nabz-kws` |
| `NABD_KWS_MODEL` | `/opt/nabz/share/kws/kws.onnx` |
| `NABD_KWS_CLASSES` | `/opt/nabz/share/kws/kws.json` |
| `NABD_KWS_THRESHOLD` | `0.6` (minimum probability, from 0 to 1) |
| `NABD_KWS_CHANNEL` | microphone channel, `0` (left) or `1` (right); without it, the one chosen on the "Microphone" page (`micro.json`), otherwise `1` |
| `NABD_MICRO_FILE` | `/var/lib/nabz/micro.json` (the channel chosen on the "Microphone" page) |
| `NABD_TONE_FILE` | `/var/lib/nabz/tone.json` (the bass and treble, set on the "Rabbit" page) |
| `NABD_MIXER_CONF` | `/var/lib/tagtagtag-sound/mixer.conf` (tagtagtag-mixerd settings, "Microphone" page) |
| `NABD_MIXERD_PID` | `/run/tagtagtag-mixerd.pid` (PID of tagtagtag-mixerd, "Microphone" page) |

If one of the three files is missing, nabd-rs says so at startup (`info` log) and the long press
stays a `button_event` `hold` for the services, as before.

## Setting the microphone

### When to use it

The microphone differs from one rabbit to another. On the production one, the left channel is
unusable (saturated, with a constant offset), a strong hum lies between 8 and 25 Hz, and too
much gain saturates both channels. The model was trained on recordings made with capture 39 and
boost 3. If voice commands are often misunderstood, after a hardware change,
or for a new rabbit: check the microphone.

### How

In the web interface, **System** page, Hardware section: **Microphone…** button
(`/micro/`). A step-by-step wizard:

1. "Start the check", then the silence: the rabbit (idle) plays a short beep, its nose turns
   purple, it records 3 s; say nothing.
2. "I am ready", then, after the beep, speak normally at 30 cm ("quelle heure
   est-il ?", what time is it?): 4 s. The per-channel table is shown, with a verdict per
   channel and what to do.
3. **Look for the best setting**: 9 trials (boost 1, 2 or 3, with a few capture
   values, from +25 to +41 dB), for each one a silence then the same sentence after the
   beep; progress is shown, **Stop** interrupts. The proposal: the best
   signal-to-noise ratio without saturation, the voice peaking between −12 and −3 dBFS. If the
   rabbit is busy (the time, a message…), the page waits and tries again; if it falls asleep or
   this lasts, it stops and proposes the best of the settings already tried.
4. **Apply** keeps the proposal; **Restore the previous setting** undoes it.

During the trials, the gains are changed only for the time of the recording, then put back as
before (even after an error). Nothing is written before "Apply", and no recording is
kept.

Who does what: nabweb-rs (user `nabweb`, without access to sound) sends the packets
`mic_test`, `mic_apply` and `mic_restore` to nabd-rs (see `PROTOCOL.en.md`), which sets amixer,
records with arecord and has each recording measured by `nabz-kws micro measure --json` (the PCM
on input, one JSON line on output: the levels of each channel). The judgement (verdicts,
best channel, best setting) is in the library, `src/micro.rs`, used by
nabweb-rs without the model (`default-features = false`).

By hand, over SSH (nabd-rs must not be listening at the same time: the microphone accepts only
one reader):

```sh
arecord -q -D plughw:CARD=tagtagtagsound -f S16_LE -r 16000 -c 2 -t raw -d 3 | nabz-kws micro measure
```

### Reading the table

| Row | What it is | Good sign |
|---|---|---|
| Background noise | level of the silence, after the filter that cuts below 100 Hz | low: −50 dBFS or less |
| Hum below 100 Hz | share of the silence's energy below 100 Hz (cut before recognition) | irrelevant as long as the background noise stays low |
| Constant offset | mean of the signal, as a share of full scale | close to 0; above 10 %: unusable |
| Saturation in silence | share of clipped samples (absolute value ≥ 32 700) | 0; above 0.1 %: unusable |
| Voice level | the loudest second and a half of speech, what recognition reads | |
| Voice peak | the loudest sample of speech | between −12 and −3 dBFS (target of the search); below −20 dBFS: "Too faint" |
| Saturation of the voice | share of clipped samples of speech | 0, otherwise "Saturated" |
| Voice above the noise | voice level minus background noise | 15 dB or more, otherwise "Too faint" |

Verdicts: **Clear** (green), **Too faint** or **Saturated** (orange: change the gain),
**Unusable** (red: saturated or offset even in silence, or mute). The best channel is the one
with the best verdict, then with the best voice-to-noise ratio.

Two different thresholds: the verdict says "Too faint" below −20 dBFS of peak (or below 15 dB
above the noise), whereas the search aims at a peak between −12 and −3 dBFS. A "Clear" voice
at −15 dBFS is therefore not chosen by the search; conversely, the search may
propose a "Too faint" trial: at the right peak level, without saturation, but less than 15 dB
above the noise, when no trial does better (the rabbit is noisy: speaking closer helps).

### What "Apply" does

- In `/var/lib/tagtagtag-sound/mixer.conf` (read by `tagtagtag-mixerd`, the tagtagtag-sound
  daemon that sets the mixer at startup), only the microphone keys are rewritten:
  `microphone-enabled=true`, `input1-base=<boost>`, `capture-base=<capture>`; the other lines
  and the comments stay as they are. Written through a renamed temporary file; the
  first time, a copy `mixer.conf.avant-calibration` is made (empty if there was no
  file).
- mixerd rereads the file (SIGUSR1, PID in `/run/tagtagtag-mixerd.pid`, process name
  checked).
- The voice-command channel goes into `/var/lib/nabz/micro.json` (`{"channel": 0}`), read by
  nabd-rs at each listening. The `NABD_KWS_CHANNEL` variable of `nabd-rs.service`, if it is
  set, takes precedence (the page says so).

### Going back

- On the page: **Restore the previous setting**. The three microphone keys of `mixer.conf`
  take back the values of the copy (removed if it has none); the other lines, including the
  speaker volume (`speaker-base`, rewritten by `nabz-volume`), stay as they
  are. The copy and `micro.json` are removed, mixerd rereads. Without a copy, the page answers
  that the setting in place is already the original one.
- By hand, as root: put back into `/var/lib/tagtagtag-sound/mixer.conf` the lines
  `microphone-enabled`, `input1-base` and `capture-base` from `mixer.conf.avant-calibration` (the
  whole copy would also bring back the old speaker volume), then:

  ```sh
  rm -f /var/lib/tagtagtag-sound/mixer.conf.avant-calibration /var/lib/nabz/micro.json
  kill -USR1 "$(cat /run/tagtagtag-mixerd.pid)"
  ```

## `kws-v1` figures

- Test on voices never heard in training: **95 %**.
- On the rabbit (Pi Zero W): model loading 0.36 s (while you speak), features
  and inference 0.61 s, memory peak 10 MB.
- Model: 92 KiB.

## Training a model

Everything happens on the server. The data stays **outside the repository**:

- `~/dev/kws-donnees/<classe>/<voix>-<n>[-<variante>].wav`: the spoken examples, one directory per
  class (except `silence`, made from the backgrounds). The prefix before the first `-` is the
  voice: testing is done on voices never seen in training.
- `~/dev/kws-fonds/`: 250 background sounds (sounds of the rabbit and its services…), wav or mp3.

### 1. Spoken examples

The `kws-v1` examples are synthetic voices and recordings, in French: two
phrasings per class (those of the table, plus "météo !" for some of the voices),
resampled to 16 kHz mono; 116 to 148 files per class. The `autre` class (290
files) takes a few utterances per voice from a list of arbitrary words and sentences, including
traps close to the keywords ("métro", "rodéo", "radis", "dodu", "surpris",
"taxi", "c'est l'heure"…). The examples are not in the repository: only the tree
above matters here.

### 2. Training set

```sh
nabz-kws dataset --speech ~/dev/kws-donnees --background ~/dev/kws-fonds --out ~/dev/kws-jeu
```

Each example is cut down to its loudest second and a half, then copied 8 times
(`--variants`) with random changes: speed ±10 %, volume, position in the window,
background sound 5 to 25 dB below the voice, hiss. 1500 windows of background only (`--silences`)
make up the `silence` class. Output: `features.npy`, `labels.npy`, `meta.json`.

### 3. Training and export

```sh
python entrainer.py ~/dev/kws-jeu kws-v2.onnx [--epoques 30] [--voix-test 8]
```

With torch (and onnx for the export). 8 voices are drawn for the test; per-class accuracy and
the confusions are shown at the end. The script writes `kws-v2.onnx` (normalisation included:
the Rust code supplies raw features) and `kws-v2.json` (the classes, in the order of the
outputs). `entrainer.py` passes `ruff check` and `ruff format --check`.

### 4. Verification

```sh
nabz-kws classify kws-v2.onnx kws-v2.json enregistrement.wav…
nabz-kws bench kws-v2.onnx            # on the rabbit: time and memory
```

## Adding voices

Real voices help much more than additional synthetic voices.

1. Record each keyword several times (5 to 10 takes, at various distances and tones),
   and a few arbitrary sentences for `autre`. Any wav or mp3 format and any
   sample rate (resampled to 16 kHz), mono or stereo (channels are averaged). On the
   rabbit, keep only the right channel (for example `sox prise.wav droite.wav remix 2`).
2. Put them in `~/dev/kws-donnees/<classe>/` under the name `<prénom>-<n>.wav`: the first name is
   the voice (with no `-` in it).
3. Redo the set (step 2) and the training (step 3). Since the test voices are drawn at random,
   one of these voices may end up in the test: the accuracy shown then measures it.

## Installing on the rabbit

The files, from the server (see also
[Deploying by hand](../../docs/en/dev/deployer-a-la-main.md#deploying)):

| On the server | On the rabbit |
|---|---|
| `target/arm-unknown-linux-musleabihf/release/nabz-kws` | `/opt/nabz/bin/nabz-kws` (755) |
| `kws/modele/kws-v1.onnx` | `/opt/nabz/share/kws/kws.onnx` (644) |
| `kws/modele/kws-v1.json` | `/opt/nabz/share/kws/kws.json` (644) |

```sh
install -d /opt/nabz/share/kws
install -m 755 nabz-kws /opt/nabz/bin/nabz-kws
install -m 644 kws-v1.onnx /opt/nabz/share/kws/kws.onnx
install -m 644 kws-v1.json /opt/nabz/share/kws/kws.json
/opt/nabz/bin/nabz-kws listen < /dev/null    # must write one JSON line
systemctl restart nabd-rs                     # the files are looked up at startup
```

The sounds `asr/listen.mp3`, `asr/acquired.mp3` and `asr/failed/*.mp3` are pynab's
(`/opt/nabz/donnees/nabd/sounds/`), already on the rabbit. To change the model, replace
`kws.onnx` and `kws.json` together (the classes must match the outputs): nabz-kws rereads them
at each listening, without restarting nabd-rs. The restart is only needed at the first
installation: nabd-rs looks for the files only at its startup, and without them leaves the long
press to the services.
