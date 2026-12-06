//! A game: the puzzle, what the player wrote (digits and notes), the cells
//! revealed by hints, and the time played. Kept on the server, in a file of
//! the state folder: a reload of the page, or a restart of the program,
//! finds the game as it was.
//!
//! The clock counts the time of play only: between two moves, at most
//! [`PAUSE_LIMIT`] counts, so a game left aside for an hour or a night
//! does not count the break.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::sync::{Notify, watch};

use crate::grid::{self, ALL_DIGITS, CELLS, Cell, Grid, Level, Puzzle};

/// Name of the file of the game in the state folder.
pub const STATE_FILE: &str = "partie.json";
/// A larger state file is not read.
const MAX_STATE_BYTES: u64 = 64 * 1024;
/// At most this much time counts between two moves (seconds).
pub const PAUSE_LIMIT: u64 = 5 * 60;

/// The candidates noted in each cell, as bits 1 to 9.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Vec<u16>", into = "Vec<u16>")]
pub struct Notes(pub [u16; CELLS]);

impl Default for Notes {
    fn default() -> Self {
        Notes([0; CELLS])
    }
}

impl TryFrom<Vec<u16>> for Notes {
    type Error = String;

    fn try_from(notes: Vec<u16>) -> Result<Notes, String> {
        let notes: [u16; CELLS] = notes
            .try_into()
            .map_err(|notes: Vec<u16>| format!("{CELLS} cells of notes, not {}", notes.len()))?;
        if notes.iter().any(|&bits| bits & !ALL_DIGITS != 0) {
            return Err("notes are the digits 1 to 9".to_owned());
        }
        Ok(Notes(notes))
    }
}

impl From<Notes> for Vec<u16> {
    fn from(notes: Notes) -> Vec<u16> {
        notes.0.to_vec()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Game {
    pub level: Level,
    /// The cells given.
    pub clues: Grid,
    pub solution: Grid,
    /// Digits written by the player, and revealed by hints (0: empty).
    pub entries: Grid,
    pub notes: Notes,
    /// Cells revealed by a hint, in order.
    pub revealed: Vec<Cell>,
    /// Seconds of play counted up to the last move.
    pub played: u64,
    /// Unix time of the last move (or of the start).
    pub last_move: i64,
    /// Solved: nothing changes any more, the clock is stopped.
    pub won: bool,
}

/// What a move did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Outcome {
    /// The digit repeats one of the row, the column or the block.
    pub conflict: bool,
    /// This move solved the grid.
    pub won: bool,
}

/// A cell revealed by a hint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hint {
    pub cell: Cell,
    /// This hint solved the grid.
    pub won: bool,
}

/// Why a move is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// Not a digit.
    Invalid,
    /// A clue, or a cell revealed by a hint.
    Fixed,
    /// The game is won: nothing changes any more.
    Finished,
}

impl Game {
    pub fn new(level: Level, puzzle: Puzzle, now: i64) -> Game {
        Game {
            level,
            clues: puzzle.clues,
            solution: puzzle.solution,
            entries: Grid::default(),
            notes: Notes::default(),
            revealed: Vec::new(),
            played: 0,
            last_move: now,
            won: false,
        }
    }

    /// The digit shown in a cell: given or written.
    pub fn digit(&self, cell: usize) -> u8 {
        match self.clues.0[cell] {
            0 => self.entries.0[cell],
            clue => clue,
        }
    }

    /// The grid as shown: clues and entries.
    pub fn shown(&self) -> Grid {
        Grid(std::array::from_fn(|cell| self.digit(cell)))
    }

    fn fixed(&self, cell: Cell) -> bool {
        self.clues.0[cell.index()] != 0 || self.revealed.contains(&cell)
    }

    fn check_move(&self, cell: Cell, digit: u8) -> Result<(), Refusal> {
        if digit > 9 {
            return Err(Refusal::Invalid);
        }
        if self.won {
            return Err(Refusal::Finished);
        }
        if self.fixed(cell) {
            return Err(Refusal::Fixed);
        }
        Ok(())
    }

    /// Writes `digit` (0 empties) in `cell`: its notes go, and the digit
    /// leaves the notes of its peers.
    fn write(&mut self, cell: usize, digit: u8) {
        self.entries.0[cell] = digit;
        self.notes.0[cell] = 0;
        if digit != 0 {
            for (other, notes) in self.notes.0.iter_mut().enumerate() {
                if grid::peers(cell, other) {
                    *notes &= !(1 << digit);
                }
            }
        }
    }

    /// Writes `digit` in `cell` (0 empties it), as [`Game::write`].
    pub fn place(&mut self, cell: Cell, digit: u8) -> Result<Outcome, Refusal> {
        self.check_move(cell, digit)?;
        let conflict = digit != 0 && self.shown().conflicts_at(cell.index(), digit);
        self.write(cell.index(), digit);
        Ok(Outcome {
            conflict,
            won: self.record_win(),
        })
    }

    /// Adds or removes the note `digit` (1-9) in an empty cell.
    pub fn toggle_note(&mut self, cell: Cell, digit: u8) -> Result<(), Refusal> {
        self.check_move(cell, digit)?;
        if digit == 0 || self.digit(cell.index()) != 0 {
            return Err(Refusal::Invalid);
        }
        self.notes.0[cell.index()] ^= 1 << digit;
        Ok(())
    }

    /// Reveals a cell drawn among the empty ones, or, once none is empty,
    /// among the wrong ones; written as a move of the player would be. None
    /// when there is nothing to reveal (won).
    pub fn hint(&mut self, rng: &mut fastrand::Rng) -> Option<Hint> {
        if self.won {
            return None;
        }
        let shown = self.shown();
        let empty: Vec<usize> = (0..CELLS).filter(|&cell| shown.0[cell] == 0).collect();
        let candidates = if empty.is_empty() {
            (0..CELLS)
                .filter(|&cell| shown.0[cell] != self.solution.0[cell])
                .collect()
        } else {
            empty
        };
        let index = *candidates.get(rng.usize(..candidates.len().max(1)))?;
        let cell = Cell::try_from(index).ok()?;
        self.write(index, self.solution.0[index]);
        self.revealed.push(cell);
        Some(Hint {
            cell,
            won: self.record_win(),
        })
    }

    /// Marks the game won if the grid is solved; true if it just was. The
    /// solution is unique: a full grid without conflict is the solution.
    fn record_win(&mut self) -> bool {
        if !self.won && self.shown() == self.solution {
            self.won = true;
            return true;
        }
        false
    }

    /// Seconds since the last move that count: at most [`PAUSE_LIMIT`]
    /// (none if the system clock went back).
    fn counted_since_move(&self, now: i64) -> u64 {
        u64::try_from(now.saturating_sub(self.last_move))
            .unwrap_or(0)
            .min(PAUSE_LIMIT)
    }

    /// A move at `now`: the time since the last one counts, up to the
    /// limit.
    pub fn tick(&mut self, now: i64) {
        self.played = self.played.saturating_add(self.counted_since_move(now));
        self.last_move = now;
    }

    /// Seconds played: those counted, and, until the victory, those since
    /// the last move (up to the limit).
    pub fn elapsed(&self, now: i64) -> u64 {
        if self.won {
            return self.played;
        }
        self.played.saturating_add(self.counted_since_move(now))
    }

    /// Seconds the clock still runs without a move (0 once won): the page
    /// stops its own clock there.
    pub fn clock_stops_in(&self, now: i64) -> u64 {
        if self.won {
            return 0;
        }
        PAUSE_LIMIT - self.counted_since_move(now)
    }

    /// Cells written out of the cells to fill (0 to 1), for the LEDs of the
    /// rabbit and the page: says nothing of whether they are right.
    pub fn progress(&self) -> f64 {
        let to_fill = CELLS - self.clues.filled();
        if to_fill == 0 {
            return 1.0;
        }
        let written = (0..CELLS)
            .filter(|&cell| self.clues.0[cell] == 0 && self.entries.0[cell] != 0)
            .count();
        written as f64 / to_fill as f64
    }

    /// A game read back is coherent (a state file may be damaged or edited
    /// by hand): the solution is the only one of the clues, nothing is
    /// written over a clue, the revealed cells are distinct, not clues,
    /// and right, a written cell has no notes, and a game marked won is
    /// solved.
    fn valid(&self) -> bool {
        let mut revealed = self
            .revealed
            .iter()
            .map(|cell| cell.index())
            .collect::<Vec<_>>();
        revealed.sort_unstable();
        revealed.dedup();
        grid::unique_solution(&self.clues) == Some(self.solution)
            && (0..CELLS).all(|cell| self.clues.0[cell] == 0 || self.entries.0[cell] == 0)
            && revealed.len() == self.revealed.len()
            && revealed.iter().all(|&cell| {
                self.clues.0[cell] == 0 && self.entries.0[cell] == self.solution.0[cell]
            })
            && (0..CELLS).all(|cell| self.digit(cell) == 0 || self.notes.0[cell] == 0)
            && (!self.won || self.shown() == self.solution)
    }

    /// The game read back, if it is coherent; solved but not marked won
    /// (written by an older version, or by hand): won.
    fn checked(mut self) -> Option<Game> {
        if !self.valid() {
            return None;
        }
        self.record_win();
        Some(self)
    }
}

/// Where the game is kept.
pub struct Store {
    directory: PathBuf,
    path: PathBuf,
}

impl Store {
    pub fn new(directory: &Path) -> Store {
        Store {
            directory: directory.to_owned(),
            path: directory.join(STATE_FILE),
        }
    }

    /// The saved game, if there is a coherent one.
    pub fn load(&self) -> Option<Game> {
        let size = std::fs::metadata(&self.path).ok()?.len();
        if size > MAX_STATE_BYTES {
            tracing::warn!("{}: too large, not read", self.path.display());
            return None;
        }
        let text = std::fs::read_to_string(&self.path).ok()?;
        match serde_json::from_str::<Game>(&text) {
            Ok(game) => {
                let checked = game.checked();
                if checked.is_none() {
                    tracing::warn!("{}: incoherent game, not read", self.path.display());
                }
                checked
            }
            Err(error) => {
                tracing::warn!("{}: {error}", self.path.display());
                None
            }
        }
    }

    /// Writes a game (`bytes`, its JSON) whole: a file next to it, synced,
    /// renamed over the old one, then the folder synced (the rename lasts
    /// through a power cut). On a failure, the file next to it is removed.
    pub fn save(&self, bytes: &[u8]) -> std::io::Result<()> {
        let temporary = self.path.with_extension("json.nouveau");
        let written = (|| {
            let mut file = std::fs::File::create(&temporary)?;
            file.write_all(bytes)?;
            file.sync_all()?;
            std::fs::rename(&temporary, &self.path)
        })();
        if written.is_err() {
            let _ = std::fs::remove_file(&temporary);
        }
        written?;
        std::fs::File::open(&self.directory)?.sync_all()
    }
}

/// How long the saving task waits after a change before writing: changes
/// close together (a hint just after a move) make one write.
const SAVE_DELAY: Duration = Duration::from_millis(200);

/// The saving of the game, off the thread of the requests (a write ends
/// with two `fsync`, slow on a memory card): the requests hand the game, as
/// JSON made under its lock, to a single task, which writes the latest one
/// (the changes made meanwhile are written together).
pub struct Saves {
    latest: watch::Sender<Option<Arc<[u8]>>>,
    finish: Arc<Notify>,
}

impl Saves {
    /// The handle of the requests, and the saving task to spawn: it runs
    /// until [`Saves::finish`], then writes the last change if it is not
    /// written yet.
    pub fn new(store: Store) -> (Saves, impl Future<Output = ()> + Send + 'static) {
        let (latest, mut pending) = watch::channel(None::<Arc<[u8]>>);
        let finish = Arc::new(Notify::new());
        let finishing = Arc::clone(&finish);
        let store = Arc::new(store);
        let task = async move {
            loop {
                tokio::select! {
                    biased;
                    changed = pending.changed() => {
                        if changed.is_err() {
                            break;
                        }
                        tokio::time::sleep(SAVE_DELAY).await;
                        let bytes = pending.borrow_and_update().clone();
                        write(&store, bytes).await;
                    }
                    () = finishing.notified() => break,
                }
            }
            if pending.has_changed().unwrap_or(false) {
                let bytes = pending.borrow_and_update().clone();
                write(&store, bytes).await;
            }
        };
        (Saves { latest, finish }, task)
    }

    /// The game changed: `bytes` is to be written.
    pub fn queue(&self, bytes: Vec<u8>) {
        self.latest.send_replace(Some(bytes.into()));
    }

    /// The program stops: the task writes what is left, then ends.
    pub fn finish(&self) {
        self.finish.notify_one();
    }
}

/// Writes a game on the thread of the blocking tasks; a failure is logged
/// (the game goes on, in memory).
async fn write(store: &Arc<Store>, bytes: Option<Arc<[u8]>>) {
    let Some(bytes) = bytes else {
        return;
    };
    let store = Arc::clone(store);
    match tokio::task::spawn_blocking(move || store.save(&bytes)).await {
        Ok(Ok(())) => {}
        Ok(Err(error)) => tracing::error!("saving the game: {error}"),
        Err(error) => tracing::error!("saving the game: {error}"),
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::grid::cell;

    pub const CLUES: &str =
        "530070000600195000098000060800060003400803001700020006060000280000419005000080079";
    pub const SOLUTION: &str =
        "534678912672195348198342567859761423426853791713924856961537284287419635345286179";

    pub fn game() -> Game {
        let puzzle = Puzzle {
            clues: CLUES.parse().unwrap_or_default(),
            solution: SOLUTION.parse().unwrap_or_default(),
        };
        Game::new(Level::Easy, puzzle, 1_000)
    }

    /// The empty cells of the test grid.
    fn empty_cells(game: &Game) -> Vec<usize> {
        (0..CELLS).filter(|&cell| game.clues.0[cell] == 0).collect()
    }

    /// The test game, solved but for `last`.
    fn all_but_last() -> (Game, usize) {
        let mut game = game();
        let empty = empty_cells(&game);
        let last = empty.last().copied().unwrap_or(0);
        for &index in &empty[..empty.len() - 1] {
            game.place(cell(index), game.solution.0[index]).ok();
        }
        (game, last)
    }

    #[test]
    fn coups() {
        let mut game = game();
        // Cell 2 (row 0): 4 is right, 5 repeats the 5 of cell 0.
        assert_eq!(game.place(cell(2), 4), Ok(Outcome::default()));
        assert_eq!(game.digit(2), 4);
        assert_eq!(
            game.place(cell(2), 5),
            Ok(Outcome {
                conflict: true,
                won: false
            })
        );
        assert_eq!(game.place(cell(2), 0), Ok(Outcome::default()));
        assert_eq!(game.digit(2), 0);
        // A wrong digit without conflict is no conflict.
        assert_eq!(game.place(cell(2), 1), Ok(Outcome::default()));
        // Refused: a clue, not a digit.
        assert_eq!(game.place(cell(0), 1), Err(Refusal::Fixed));
        assert_eq!(game.place(cell(2), 10), Err(Refusal::Invalid));
        assert_eq!(
            game.clues,
            CLUES.parse().unwrap_or_default(),
            "clues unchanged"
        );
    }

    #[test]
    fn notes() {
        let mut game = game();
        assert_eq!(game.toggle_note(cell(2), 4), Ok(()));
        assert_eq!(game.toggle_note(cell(2), 1), Ok(()));
        assert_eq!(game.notes.0[2], (1 << 4) | (1 << 1));
        assert_eq!(game.toggle_note(cell(2), 1), Ok(()));
        assert_eq!(game.notes.0[2], 1 << 4);
        // Peers lose the note of a digit written; the cell its notes.
        game.toggle_note(cell(3), 6).ok();
        game.toggle_note(cell(11), 4).ok();
        game.toggle_note(cell(40), 4).ok();
        assert_eq!(game.place(cell(3), 6), Ok(Outcome::default()));
        assert_eq!(game.notes.0[3], 0);
        game.place(cell(2), 4).ok();
        assert_eq!(game.notes.0[11], 0, "same block");
        assert_eq!(game.notes.0[40], 1 << 4, "not a peer");
        // No note in a written cell, nor note 0, nor on a clue.
        assert_eq!(game.toggle_note(cell(2), 3), Err(Refusal::Invalid));
        assert_eq!(game.toggle_note(cell(5), 0), Err(Refusal::Invalid));
        assert_eq!(game.toggle_note(cell(0), 3), Err(Refusal::Fixed));
    }

    #[test]
    fn victoire_et_progression() {
        let (mut game, last) = all_but_last();
        assert!(game.progress() > 0.97 && game.progress() < 1.0);
        assert!(!game.won);
        // A wrong last digit: full, not won.
        let wrong = game.solution.0[last] % 9 + 1;
        assert!(!game.place(cell(last), wrong).unwrap_or_default().won);
        assert_eq!(game.progress(), 1.0);
        assert!(!game.won);
        assert!(
            game.place(cell(last), game.solution.0[last])
                .unwrap_or_default()
                .won
        );
        assert!(game.won);
        // Nothing changes after the victory.
        assert_eq!(game.place(cell(last), 0), Err(Refusal::Finished));
        assert_eq!(game.toggle_note(cell(last), 1), Err(Refusal::Finished));
        assert_eq!(game.hint(&mut fastrand::Rng::with_seed(1)), None);
        assert_eq!(self::game().progress(), 0.0);
    }

    #[test]
    fn indices() {
        let mut game = game();
        let mut rng = fastrand::Rng::with_seed(7);
        let empty = empty_cells(&game);
        // Each hint reveals a different empty cell, right, then fixed.
        let mut revealed = Vec::new();
        for _ in 0..10 {
            let hint = game.hint(&mut rng);
            assert!(hint.is_some_and(|hint| !hint.won), "{hint:?}");
            let shown = hint.map_or(cell(0), |hint| hint.cell);
            assert!(empty.contains(&shown.index()));
            assert!(!revealed.contains(&shown));
            assert_eq!(game.digit(shown.index()), game.solution.0[shown.index()]);
            assert_eq!(game.place(shown, 1), Err(Refusal::Fixed));
            revealed.push(shown);
        }
        assert_eq!(game.revealed, revealed);
        // Every cell written, one wrong: the hint corrects it.
        for &index in &empty {
            if !revealed.contains(&cell(index)) {
                game.place(cell(index), game.solution.0[index]).ok();
            }
        }
        let wrong_cell = *empty
            .iter()
            .find(|&&c| !revealed.contains(&cell(c)))
            .unwrap_or(&0);
        game.won = false;
        game.entries.0[wrong_cell] = game.solution.0[wrong_cell] % 9 + 1;
        assert_eq!(
            game.hint(&mut rng),
            Some(Hint {
                cell: cell(wrong_cell),
                won: true
            })
        );
        assert!(game.won);
    }

    /// A revealed digit leaves the notes of its peers, as a digit written
    /// does, and the notes of its cell.
    #[test]
    fn indice_et_notes() {
        let mut game = game();
        // Only cells 2 and 3 (row 0, digits 4 and 6) left empty, each with
        // the digit of the other noted.
        for index in empty_cells(&game) {
            if index != 2 && index != 3 {
                game.place(cell(index), game.solution.0[index]).ok();
            }
        }
        game.toggle_note(cell(2), 6).ok();
        game.toggle_note(cell(2), 1).ok();
        game.toggle_note(cell(3), 4).ok();
        let revealed = game
            .hint(&mut fastrand::Rng::with_seed(5))
            .map(|hint| hint.cell.index());
        let other = match revealed {
            Some(2) => 3,
            Some(3) => 2,
            _ => CELLS,
        };
        assert!(other < CELLS, "{revealed:?}");
        let revealed = 5 - other;
        assert_eq!(game.notes.0[revealed], 0, "its notes go");
        let digit = game.solution.0[revealed];
        assert_eq!(
            game.notes.0[other] & (1 << digit),
            0,
            "the peer's note goes"
        );
        if other == 2 {
            assert_eq!(game.notes.0[2], 1 << 1, "the other notes stay");
        }
    }

    /// The clock counts the time between moves, up to PAUSE_LIMIT, and
    /// stops at the victory.
    #[test]
    fn chronometre() {
        let mut game = game();
        assert_eq!(game.elapsed(1_000), 0);
        assert_eq!(game.elapsed(1_030), 30);
        assert_eq!(game.clock_stops_in(1_030), PAUSE_LIMIT - 30);
        game.tick(1_030);
        assert_eq!(game.played, 30);
        // A night away: only PAUSE_LIMIT counts.
        assert_eq!(game.elapsed(1_030 + 36_000), 30 + PAUSE_LIMIT);
        assert_eq!(game.clock_stops_in(1_030 + 36_000), 0);
        game.tick(1_030 + 36_000);
        assert_eq!(game.played, 30 + PAUSE_LIMIT);
        // The system clock went back: nothing counts, nothing wraps.
        game.tick(500);
        assert_eq!(game.played, 30 + PAUSE_LIMIT);
        assert_eq!(game.elapsed(i64::MIN), 30 + PAUSE_LIMIT);
        game.last_move = i64::MIN;
        assert_eq!(game.elapsed(i64::MAX), 30 + 2 * PAUSE_LIMIT);
        game.played = u64::MAX;
        assert_eq!(game.elapsed(i64::MAX), u64::MAX);
        // Won: stopped.
        let mut game = self::game();
        game.tick(1_100);
        game.won = true;
        assert_eq!(game.elapsed(9_000), 100);
        assert_eq!(game.clock_stops_in(9_000), 0);
    }

    fn reloaded(store: &Store, game: &Game) -> anyhow::Result<Option<Game>> {
        store.save(&serde_json::to_vec(game)?)?;
        Ok(store.load())
    }

    #[test]
    fn sauvegarde() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let store = Store::new(directory.path());
        assert_eq!(store.load(), None, "no file");
        let mut game = game();
        game.place(cell(2), 4).ok();
        game.toggle_note(cell(3), 6).ok();
        game.hint(&mut fastrand::Rng::with_seed(3));
        assert_eq!(reloaded(&store, &game)?, Some(game.clone()));
        assert!(!directory.path().join("partie.json.nouveau").exists());

        // Damaged or too large files are not read.
        let path = directory.path().join(STATE_FILE);
        std::fs::write(&path, "{")?;
        assert_eq!(store.load(), None);
        std::fs::write(&path, vec![b' '; 70_000])?;
        assert_eq!(store.load(), None, "too large");
        let text = serde_json::to_string(&game)?;
        for (from, to, why) in [
            ("\"notes\":[0,", "\"notes\":[", "80 notes"),
            ("\"notes\":[0,", "\"notes\":[1,", "note 0"),
            ("\"notes\":[0,", "\"notes\":[1024,", "note 10"),
            ("\"revealed\":[", "\"revealed\":[81,", "cell 81"),
            ("\"played\":0", "\"played\":-1", "negative time"),
        ] {
            assert!(text.contains(from), "{from}");
            std::fs::write(&path, text.replacen(from, to, 1))?;
            assert_eq!(store.load(), None, "{why}");
        }
        Ok(())
    }

    /// Games that read well but do not hold together are not read.
    #[test]
    fn parties_incoherentes() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let store = Store::new(directory.path());
        let mut game = game();
        let hint = game.hint(&mut fastrand::Rng::with_seed(3));
        let revealed = hint.map_or(0, |hint| hint.cell.index());
        type Change = Box<dyn Fn(&mut Game)>;
        let incoherent: [(&str, Change); 7] = [
            (
                "not the solution of the clues",
                Box::new(|game| game.solution.0[0] = 1),
            ),
            (
                "an entry over a clue",
                Box::new(|game| game.entries.0[0] = 5),
            ),
            (
                "revealed twice",
                Box::new(|game| game.revealed.push(game.revealed[0])),
            ),
            (
                "a clue revealed",
                Box::new(|game| game.revealed.push(cell(0))),
            ),
            (
                "a wrong digit revealed",
                Box::new(move |game| game.entries.0[revealed] = game.solution.0[revealed] % 9 + 1),
            ),
            (
                "notes in a written cell",
                Box::new(move |game| game.notes.0[revealed] = 1 << 2),
            ),
            ("won, not solved", Box::new(|game| game.won = true)),
        ];
        for (why, change) in incoherent {
            let mut other = game.clone();
            change(&mut other);
            assert_eq!(reloaded(&store, &other)?, None, "{why}");
        }
        // Solved but not marked won: won once read.
        let (mut solved, last) = all_but_last();
        solved.entries.0[last] = solved.solution.0[last];
        assert!(!solved.won);
        assert!(reloaded(&store, &solved)?.is_some_and(|game| game.won));
        Ok(())
    }

    /// A failed write leaves the saved game as it was, and no file next to
    /// it. (A folder where the file goes: refused even to root, as the
    /// tests run in the CI.)
    #[test]
    fn echec_d_enregistrement() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let store = Store::new(directory.path());
        std::fs::create_dir_all(directory.path().join(STATE_FILE).join("dedans"))?;
        assert!(store.save(b"{}").is_err());
        assert!(!directory.path().join("partie.json.nouveau").exists());
        assert!(directory.path().join(STATE_FILE).join("dedans").is_dir());
        Ok(())
    }

    /// The saving task writes the last change, and at the end what is
    /// left.
    #[tokio::test]
    async fn enregistrement_en_tache() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let (saves, task) = Saves::new(Store::new(directory.path()));
        let task = tokio::spawn(task);
        let mut game = game();
        for digit in [1, 2, 4] {
            game.place(cell(2), digit).ok();
            saves.queue(serde_json::to_vec(&game)?);
        }
        let store = Store::new(directory.path());
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        while store.load().map(|saved| saved.entries.0[2]) != Some(4) {
            assert!(tokio::time::Instant::now() < deadline, "not written");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        // A change just before the end is still written.
        game.place(cell(3), 6).ok();
        saves.queue(serde_json::to_vec(&game)?);
        saves.finish();
        tokio::time::timeout(Duration::from_secs(5), task).await??;
        assert_eq!(store.load(), Some(game));
        Ok(())
    }
}
