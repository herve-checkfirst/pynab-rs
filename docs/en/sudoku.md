**English** · [Français](../sudoku.md)

# The Sudoku

A game of sudoku in the browser, on a phone or a computer, that the rabbit plays along with. It
is the first [third-party application](applications-tierces.md) of nabz: delivered with nabz, and
stopped by default.

[Back to contents](README.md)

## Getting started

On the **Services** page, **Games and surprises** category, **Sudoku** row, click **Start**, then
**Open Sudoku** (or go straight to `http://<rabbit>/applis/sudoku/`). The page asks for the
password of the interface. The program only starts on the first visit and stops after 20 minutes
without any action on the page;
**Stop** removes it completely (and it no longer starts with the rabbit).

## The game

- **Grids with a single solution**, drawn at random by the rabbit, symmetric, on three levels set
  by the number of digits given: *Easy* (about 40), *Medium* (about 30), *Hard* (about 25).
- **Playing**: tap a cell, then a digit on the pad (or use the keys 1 to 9; the arrows to move,
  Backspace, Delete or 0 to erase, N for notes, Escape to deselect). The row, column and block of
  the selected cell are highlighted, as are the same digits across the grid. Each key of the pad
  shows how many of its digit are left to place.
- **Notes**: the *Notes* switch writes small candidate digits; placing a digit (or having it
  revealed by a hint) removes it from the notes of its row, column and block. *Erase* on an empty
  cell clears its notes.
- **Conflicts**: a digit already present in its row, column or block shows in red (the game
  does not tell whether a digit is wrong, only whether it clashes with another).
- **Hint**: the *Hint* button, or a press on **the rabbit's head** (the real one), reveals a cell
  (in orange, with a small animation); once the grid is full, a hint fixes a wrong cell.
- **Clock**: it only counts playing time. Between two actions (digit, note, hint), at most 5
  minutes count, so a game left aside for an hour or a night does not count the break. It stops
  at the victory.
- **Status bar**: level, clock, progress (mirroring the rabbit's LEDs), and whether the rabbit is
  connected.
- **Victory**: confetti, time and number of hints; *New game* offers the three levels.
- The game is **kept by the rabbit**: reloading the page, switching devices or restarting the
  rabbit brings it back as it was (digits, notes, hints, clock).
- Language: the interface's (French, otherwise English). Theme: light or dark following the
  device's setting, or the *Day* / *Night* choice of the interface.

## What the rabbit does

| When | The rabbit |
|---|---|
| During the game | The three LEDs on its belly fill with green, from left to right, as you progress (cells filled out of cells to fill): an "info", shown in turn with the others (weather…) while it is idle. |
| Conflicting digit | Ears down and every LED red for a second. |
| Victory | A short tune (two arpeggios from `nabd/sounds/choreographies`, sounds already there) and a dance: LEDs in the colours of the theme, ears waving. Then the progress info goes away. |
| Press on its head (click) | A cell is revealed in the page, which learns it at once (event stream); only while a page of the game is open and the rabbit is idle (a click that wakes it up, or while another service holds it, gives no hint). |

The page works without the rabbit (nabd stopped, missing or restarting): the badge in the title
bar switches to *Rabbit offline*, and the Sudoku reconnects by itself when nabd comes back.

### Why "idle" mode rather than interactive mode

nabd offers two ways of receiving the button ([PROTOCOL.en.md](../../PROTOCOL.en.md), `mode`
packet):

- **interactive mode** hands the rabbit over to a single service: it hides the infos, holds the
  other services' commands and keeps the rabbit from sleeping, until the service gives it back;
- **idle mode with `events: ["button"]`** receives the clicks without taking anything away from
  the others.

A game of sudoku lasts many minutes, with breaks: in interactive mode the clock would stop
chiming, messages would wait, the rabbit would never fall asleep, and we would have to guess when
to give it back. So the Sudoku stays in **idle mode**, subscribed to the button, and shows its
progress with an **info**. What this means, as checked in nabd-rs (`nabz-rs/nabd-rs/src/nabd.rs`
and `perform.rs`):

- a **click** goes to every subscribed service: nabz uses it too (the clock takes it as "stay
  awake", which changes nothing when the rabbit is already awake; MQTT publishes it);
- a click during a cancelable command cancels it and is not passed on, so the Sudoku's commands
  are **not cancelable**: a click during the dance still gives a hint;
- **holding** the button starts a voice command (with `nabz-kws`): the Sudoku only uses the
  click;
- a triple click still shuts the rabbit down;
- the info is shown in turn with the other services' infos, 15 seconds each (`INFO_LOOP_LENGTH`
  in `perform.rs`); at the end of a choreography, nabd puts the LEDs and ears back as they were;
- nabd holds commands back while the rabbit is asleep or another service is in interactive mode,
  so the Sudoku only sends its reactions (mistake, victory) **while the rabbit is idle**: it won't
  dance on waking up for a game finished the night before;
- nabd keeps an info after the connection that set it is closed (as pynab's does): the Sudoku
  removes its own when it stops; if it dies without doing so, systemd restarts it and it sets or
  removes its info again when it reconnects.

## Under the hood

| | |
|---|---|
| Crate | `nabz-sudoku` (`nabz-rs/applis/sudoku`), program `/opt/nabz/applis/sudoku/nabz-sudoku`. |
| Units | `nabz-appli-sudoku.socket` (`/run/nabz-appli-sudoku.sock`) and `nabz-appli-sudoku.service` (`DynamicUser`, stops after `NABZ_SUDOKU_IDLE_EXIT_S` = 1200 s without a request from the page). |
| Game | `/var/lib/nabz-appli-sudoku/partie.json` (actually under `/var/lib/private`, because of `DynamicUser`): grid, solution, digits, notes, hints, playing time. Rewritten in full after each change, by a separate task that groups changes made close together, and one last time on stopping. |
| Generator | Written for nabz (the `sudoku` crate is under the AGPL): a full grid (the solution of the empty grid from a bit-mask solver, most constrained cell first, then shuffled: rows and columns within their bands, bands, stacks, transposition, digits), then cells removed two at a time, symmetrically, as long as the solution stays unique (solution count stopped at 2). |
| Measurements | Static ARMv6 binary of 2.0 MB. Grid generation under qemu (the Pi Zero's arm1176 processor, on the server, `test-armv6.sh`): 7 ms on average for a hard grid (over 10), less for the other levels; a real Pi Zero is slower, but stays well under a second. Memory: a few MB (8 MB measured on a development machine, x86 without optimisation, +0.8 MB after five hard grids), capped by `MemoryMax=32M`; nothing while the program is stopped. |
| API | `GET api/game`, `POST api/cell`, `api/note`, `api/hint`, `api/new` (JSON), `GET api/events` (SSE: at most 8 open streams, each renewed after 30 minutes). The solution never leaves the rabbit. |

The tests (`cargo test -p nabz-sudoku`) cover the solver (known grids, a grid with two solutions,
one with none, conflicts), the uniqueness, symmetry and variety of the generated grids, refused
moves (with no effect), notes, hints (and the notes of neighbouring cells), the victory, the
clock, saving (damaged or inconsistent files ignored, a failed write, writing in a separate
task), the API, requests from another site, the event stream, its limit and renewal, clicks
outside a game, and the packets sent to the rabbit. What needs the real rabbit is not tested
automatically (the dance and the sound, the ears, the look of the LEDs, the click, the unit under
the rabbit's systemd): all of it was tried by hand on a rabbit on 6 December 2026.
