//! The 9×9 grid, its conflicts, a solver that counts the solutions, and a
//! generator of grids with a unique solution (written for nabz rather than
//! taken from the crate `sudoku`, which is under the AGPL).
//!
//! The solver fills the empty cell with the fewest candidates first (digits
//! kept as bit masks per row, column and block); counting stops at a limit,
//! 2 to tell a unique solution. The generator draws a full grid (a solution
//! of the empty grid, then shuffled by moves that keep a grid valid), then
//! empties cells two by two, symmetric about the centre, keeping only the
//! removals after which the solution stays unique, until the level's number
//! of clues.

use serde::{Deserialize, Serialize};

pub const CELLS: usize = 81;
/// All the digits 1 to 9, as bits 1 to 9.
pub const ALL_DIGITS: u16 = 0b11_1111_1110;

/// A cell of the grid, 0 to 80, row by row: the only way to name one from
/// outside (a request, the state file), checked once.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "usize", into = "usize")]
pub struct Cell(usize);

impl Cell {
    pub fn index(self) -> usize {
        self.0
    }
}

impl TryFrom<usize> for Cell {
    type Error = String;

    fn try_from(index: usize) -> Result<Cell, String> {
        if index < CELLS {
            Ok(Cell(index))
        } else {
            Err(format!("a cell is 0 to {}, not {index}", CELLS - 1))
        }
    }
}

impl From<Cell> for usize {
    fn from(cell: Cell) -> usize {
        cell.0
    }
}

/// For the tests: the cell `index`, taken modulo 81.
#[cfg(test)]
pub fn cell(index: usize) -> Cell {
    Cell(index % CELLS)
}

/// The digits of a grid, 0 for an empty cell. Written as 81 characters
/// `0`-`9`, row by row (the state file, the page).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Grid(pub [u8; CELLS]);

impl Default for Grid {
    fn default() -> Self {
        Grid([0; CELLS])
    }
}

impl From<Grid> for String {
    fn from(grid: Grid) -> String {
        grid.0
            .iter()
            .map(|&digit| char::from(b'0' + digit))
            .collect()
    }
}

impl TryFrom<String> for Grid {
    type Error = String;

    fn try_from(text: String) -> Result<Grid, String> {
        text.parse()
    }
}

impl std::str::FromStr for Grid {
    type Err = String;

    /// 81 digits; `.` also stands for an empty cell.
    fn from_str(text: &str) -> Result<Grid, String> {
        let bytes = text.as_bytes();
        if bytes.len() != CELLS {
            return Err(format!("a grid has {CELLS} cells, not {}", bytes.len()));
        }
        let mut grid = Grid::default();
        for (cell, &byte) in grid.0.iter_mut().zip(bytes) {
            *cell = match byte {
                b'.' => 0,
                b'0'..=b'9' => byte - b'0',
                _ => return Err(format!("not a digit: {:?}", char::from(byte))),
            };
        }
        Ok(grid)
    }
}

pub fn row(cell: usize) -> usize {
    cell / 9
}

pub fn column(cell: usize) -> usize {
    cell % 9
}

pub fn block(cell: usize) -> usize {
    row(cell) / 3 * 3 + column(cell) / 3
}

/// Do two different cells share a row, a column or a block?
pub fn peers(a: usize, b: usize) -> bool {
    a != b && (row(a) == row(b) || column(a) == column(b) || block(a) == block(b))
}

fn bit(digit: u8) -> u16 {
    1 << digit
}

impl Grid {
    pub fn filled(&self) -> usize {
        self.0.iter().filter(|&&digit| digit != 0).count()
    }

    /// The cells whose digit is also in one of their peers.
    pub fn conflicts(&self) -> Vec<usize> {
        (0..CELLS)
            .filter(|&cell| {
                let digit = self.0[cell];
                digit != 0 && (0..CELLS).any(|other| peers(cell, other) && self.0[other] == digit)
            })
            .collect()
    }

    /// Does `digit` in `cell` repeat a digit of its peers?
    pub fn conflicts_at(&self, cell: usize, digit: u8) -> bool {
        (0..CELLS).any(|other| peers(cell, other) && self.0[other] == digit)
    }
}

/// Digits used in each row, column and block, as bits.
#[derive(Clone)]
struct Used {
    rows: [u16; 9],
    columns: [u16; 9],
    blocks: [u16; 9],
}

impl Used {
    /// None if the clues already conflict.
    fn of(grid: &Grid) -> Option<Used> {
        let mut used = Used {
            rows: [0; 9],
            columns: [0; 9],
            blocks: [0; 9],
        };
        for (cell, &digit) in grid.0.iter().enumerate() {
            if digit == 0 {
                continue;
            }
            if digit > 9 || used.candidates(cell) & bit(digit) == 0 {
                return None;
            }
            used.set(cell, digit);
        }
        Some(used)
    }

    fn candidates(&self, cell: usize) -> u16 {
        ALL_DIGITS & !(self.rows[row(cell)] | self.columns[column(cell)] | self.blocks[block(cell)])
    }

    fn set(&mut self, cell: usize, digit: u8) {
        self.rows[row(cell)] |= bit(digit);
        self.columns[column(cell)] |= bit(digit);
        self.blocks[block(cell)] |= bit(digit);
    }

    fn unset(&mut self, cell: usize, digit: u8) {
        self.rows[row(cell)] &= !bit(digit);
        self.columns[column(cell)] &= !bit(digit);
        self.blocks[block(cell)] &= !bit(digit);
    }
}

/// A search of solutions: the grid being filled, and what was found.
struct Search<'a> {
    grid: Grid,
    used: Used,
    limit: usize,
    found: usize,
    first: Option<Grid>,
    /// Order in which the digits are tried: random for the generator.
    order: &'a [u8; 9],
}

impl Search<'_> {
    fn run(&mut self) {
        // The empty cell with the fewest candidates.
        let mut best: Option<(usize, u16)> = None;
        for cell in 0..CELLS {
            if self.grid.0[cell] != 0 {
                continue;
            }
            let candidates = self.used.candidates(cell);
            if best.is_none_or(|(_, fewest)| candidates.count_ones() < fewest.count_ones()) {
                best = Some((cell, candidates));
                if candidates.count_ones() <= 1 {
                    break;
                }
            }
        }
        let Some((cell, candidates)) = best else {
            // Full: a solution.
            self.found += 1;
            if self.first.is_none() {
                self.first = Some(self.grid);
            }
            return;
        };
        for &digit in self.order {
            if candidates & bit(digit) == 0 {
                continue;
            }
            self.grid.0[cell] = digit;
            self.used.set(cell, digit);
            self.run();
            self.used.unset(cell, digit);
            self.grid.0[cell] = 0;
            if self.found >= self.limit {
                return;
            }
        }
    }
}

const IN_ORDER: [u8; 9] = [1, 2, 3, 4, 5, 6, 7, 8, 9];

/// Number of solutions of `grid`, counted up to `limit`; the first one.
pub fn solutions(grid: &Grid, limit: usize) -> (usize, Option<Grid>) {
    solutions_in_order(grid, limit, &IN_ORDER)
}

fn solutions_in_order(grid: &Grid, limit: usize, order: &[u8; 9]) -> (usize, Option<Grid>) {
    let Some(used) = Used::of(grid) else {
        return (0, None);
    };
    let mut search = Search {
        grid: *grid,
        used,
        limit: limit.max(1),
        found: 0,
        first: None,
        order,
    };
    search.run();
    (search.found, search.first)
}

/// The solution, if there is exactly one.
pub fn unique_solution(grid: &Grid) -> Option<Grid> {
    match solutions(grid, 2) {
        (1, solution) => solution,
        _ => None,
    }
}

/// Difficulty: the number of clues (cells given).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Easy,
    Medium,
    Hard,
}

impl Level {
    /// The number of clues aimed at (cells go two by two; after `ATTEMPTS`
    /// grids, a pair or so more may stay).
    pub fn clues(self) -> usize {
        match self {
            Level::Easy => 40,
            Level::Medium => 32,
            Level::Hard => 26,
        }
    }

    pub fn parse(name: &str) -> Option<Level> {
        match name {
            "easy" => Some(Level::Easy),
            "medium" => Some(Level::Medium),
            "hard" => Some(Level::Hard),
            _ => None,
        }
    }
}

/// A new puzzle and its solution.
#[derive(Debug, Clone)]
pub struct Puzzle {
    pub clues: Grid,
    pub solution: Grid,
}

/// Full grids tried, at most, before keeping the one with the fewest clues
/// (a removal pass seldom stops above the level).
const ATTEMPTS: usize = 4;

/// A puzzle of `level` with a unique solution.
pub fn generate(level: Level, rng: &mut fastrand::Rng) -> Puzzle {
    let mut best = attempt(level, rng);
    for _ in 1..ATTEMPTS {
        if best.clues.filled() <= level.clues() + 1 {
            break;
        }
        let puzzle = attempt(level, rng);
        if puzzle.clues.filled() < best.clues.filled() {
            best = puzzle;
        }
    }
    best
}

/// A permutation of 0..9 that keeps the bands (or stacks) of three: the
/// bands in a random order, the rows of each band in a random order.
fn band_preserving_order(rng: &mut fastrand::Rng) -> [usize; 9] {
    let mut bands = [0, 1, 2];
    rng.shuffle(&mut bands);
    let mut order = [0; 9];
    for (slot, band) in bands.into_iter().enumerate() {
        let mut rows = [0, 1, 2];
        rng.shuffle(&mut rows);
        for (offset, row) in rows.into_iter().enumerate() {
            order[slot * 3 + offset] = band * 3 + row;
        }
    }
    order
}

/// A full grid drawn at random. The solver's first solution of the empty
/// grid always has the same pattern (only its digits follow the random
/// order); rows, columns, bands and stacks are then shuffled, and the grid
/// is transposed half of the time: each move keeps every row, column and
/// block whole.
fn full_grid(rng: &mut fastrand::Rng) -> Grid {
    let mut digits = IN_ORDER;
    rng.shuffle(&mut digits);
    // An empty grid always has solutions.
    let pattern = solutions_in_order(&Grid::default(), 1, &digits)
        .1
        .unwrap_or_default();
    let rows = band_preserving_order(rng);
    let columns = band_preserving_order(rng);
    let transposed = rng.bool();
    Grid(std::array::from_fn(|cell| {
        let (at_row, at_column) = if transposed {
            (column(cell), row(cell))
        } else {
            (row(cell), column(cell))
        };
        pattern.0[rows[at_row] * 9 + columns[at_column]]
    }))
}

fn attempt(level: Level, rng: &mut fastrand::Rng) -> Puzzle {
    let solution = full_grid(rng);
    let mut clues = solution;
    // The pairs of cells symmetric about the centre (the centre alone).
    let mut pairs: Vec<usize> = (0..=CELLS / 2).collect();
    rng.shuffle(&mut pairs);
    for cell in pairs {
        if clues.filled() <= level.clues() {
            break;
        }
        let twin = CELLS - 1 - cell;
        let kept = (clues.0[cell], clues.0[twin]);
        clues.0[cell] = 0;
        clues.0[twin] = 0;
        if solutions(&clues, 2).0 != 1 {
            (clues.0[cell], clues.0[twin]) = kept;
        }
    }
    Puzzle { clues, solution }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A well-known grid (Wikipedia's example) and its solution.
    const WIKIPEDIA: &str =
        "530070000600195000098000060800060003400803001700020006060000280000419005000080079";
    const WIKIPEDIA_SOLUTION: &str =
        "534678912672195348198342567859761423426853791713924856961537284287419635345286179";
    /// Arto Inkala's "hardest sudoku" (2012), 21 clues.
    const INKALA: &str =
        "800000000003600000070090200050007000000045700000100030001000068008500010090000400";
    const INKALA_SOLUTION: &str =
        "812753649943682175675491283154237896369845721287169534521974368438526917796318452";

    fn grid(text: &str) -> Grid {
        text.parse().unwrap_or_default()
    }

    /// A full grid follows the rules: each row, column and block holds
    /// the nine digits.
    fn valid_solution(grid: &Grid) -> bool {
        let nine = |cells: Vec<usize>| {
            let mut seen = 0u16;
            cells.iter().for_each(|&cell| seen |= bit(grid.0[cell]));
            seen == ALL_DIGITS
        };
        (0..9).all(|index| {
            nine((0..CELLS).filter(|&c| row(c) == index).collect())
                && nine((0..CELLS).filter(|&c| column(c) == index).collect())
                && nine((0..CELLS).filter(|&c| block(c) == index).collect())
        })
    }

    #[test]
    fn lecture_et_ecriture() {
        assert_eq!(String::from(grid(WIKIPEDIA)), WIKIPEDIA);
        let dots = WIKIPEDIA.replace('0', ".");
        assert_eq!(dots.parse::<Grid>(), Ok(grid(WIKIPEDIA)));
        assert!("123".parse::<Grid>().is_err());
        assert!(WIKIPEDIA.replacen('0', "x", 1).parse::<Grid>().is_err());
        assert!(format!("{WIKIPEDIA}0").parse::<Grid>().is_err());
        // Multi-byte characters: refused, not cut.
        assert!(WIKIPEDIA.replacen("00", "é", 1).parse::<Grid>().is_err());
        assert_eq!(
            serde_json::to_string(&grid(WIKIPEDIA)).unwrap_or_default(),
            format!("\"{WIKIPEDIA}\"")
        );
    }

    #[test]
    fn voisines() {
        assert_eq!((row(40), column(40), block(40)), (4, 4, 4));
        assert_eq!(block(80), 8);
        assert_eq!(block(27), 3);
        assert!(peers(0, 8) && peers(0, 72) && peers(0, 20));
        assert!(!peers(0, 0) && !peers(0, 40) && !peers(0, 31));
        // 20 peers each.
        assert!((0..CELLS).all(|cell| (0..CELLS).filter(|&o| peers(cell, o)).count() == 20));
    }

    #[test]
    fn grilles_connues() {
        for (puzzle, solution) in [(WIKIPEDIA, WIKIPEDIA_SOLUTION), (INKALA, INKALA_SOLUTION)] {
            let found = unique_solution(&grid(puzzle));
            assert_eq!(found, Some(grid(solution)), "{puzzle}");
            assert!(found.is_some_and(|solution| valid_solution(&solution)));
        }
        // A solved grid is its own unique solution.
        assert_eq!(
            unique_solution(&grid(WIKIPEDIA_SOLUTION)),
            Some(grid(WIKIPEDIA_SOLUTION))
        );
    }

    #[test]
    fn plusieurs_solutions_ou_aucune() {
        // The empty grid: counting stops at the limit.
        assert_eq!(solutions(&Grid::default(), 2).0, 2);
        assert_eq!(solutions(&Grid::default(), 5).0, 5);
        assert_eq!(unique_solution(&Grid::default()), None);
        // Inkala's grid without the 2 of its third row: two solutions.
        let mut inkala = grid(INKALA);
        inkala.0[24] = 0;
        assert_eq!(solutions(&inkala, 2).0, 2);
        assert_eq!(unique_solution(&inkala), None);
        // One cell less in a full grid: still one solution.
        let mut one = grid(WIKIPEDIA_SOLUTION);
        one.0[40] = 0;
        assert_eq!(unique_solution(&one), Some(grid(WIKIPEDIA_SOLUTION)));
        // Clues that conflict: no solution, and no search.
        let mut wrong = grid(WIKIPEDIA);
        wrong.0[2] = 5; // a second 5 in row 0
        assert_eq!(solutions(&wrong, 2), (0, None));
        // A digit out of range.
        let mut ten = grid(WIKIPEDIA);
        ten.0[2] = 10;
        assert_eq!(solutions(&ten, 2), (0, None));
        // No conflict, but no solution either (a cell without candidate).
        let blocked = grid(
            "123456780000000009000000000000000000000000000000000000000000000000000000000000000",
        );
        assert_eq!(solutions(&blocked, 2).0, 0);
    }

    #[test]
    fn conflits() {
        let mut grid = grid(WIKIPEDIA);
        assert!(grid.conflicts().is_empty());
        assert!(!grid.conflicts_at(2, 4));
        assert!(grid.conflicts_at(2, 5), "row");
        assert!(grid.conflicts_at(2, 8), "column");
        assert!(grid.conflicts_at(2, 9), "block");
        grid.0[2] = 5;
        assert_eq!(grid.conflicts(), [0, 2]);
        grid.0[2] = 0;
        assert!(grid.conflicts().is_empty());
    }

    #[test]
    fn niveaux() {
        assert_eq!(Level::parse("hard"), Some(Level::Hard));
        assert_eq!(Level::parse("Hard"), None);
        assert_eq!(
            serde_json::to_string(&Level::Medium).unwrap_or_default(),
            "\"medium\""
        );
        assert!(Level::Easy.clues() > Level::Medium.clues());
        assert!(Level::Medium.clues() > Level::Hard.clues());
    }

    /// Generated puzzles: unique solution, which completes the clues and
    /// follows the rules, about the level's number of clues, symmetric.
    #[test]
    fn generation() {
        let mut rng = fastrand::Rng::with_seed(1789);
        for level in [Level::Easy, Level::Medium, Level::Hard] {
            for _ in 0..5 {
                let puzzle = generate(level, &mut rng);
                assert!(valid_solution(&puzzle.solution));
                assert_eq!(unique_solution(&puzzle.clues), Some(puzzle.solution));
                assert!((0..CELLS).all(|cell| puzzle.clues.0[cell] == 0
                    || puzzle.clues.0[cell] == puzzle.solution.0[cell]));
                // About the level: after ATTEMPTS grids, the best may stay a
                // pair of cells or so above it (fastrand draws otherwise on
                // 32 and 64 bits: the same seed, other grids).
                let clues = puzzle.clues.filled();
                assert!(
                    clues <= level.clues() + 3 && clues + 6 >= level.clues(),
                    "{level:?}: {clues} clues"
                );
                assert!(
                    (0..CELLS).all(|cell| (puzzle.clues.0[cell] == 0)
                        == (puzzle.clues.0[CELLS - 1 - cell] == 0))
                );
                assert!(puzzle.clues.conflicts().is_empty());
            }
        }
        // Another seed, another grid.
        let first = generate(Level::Easy, &mut fastrand::Rng::with_seed(1));
        let second = generate(Level::Easy, &mut fastrand::Rng::with_seed(2));
        assert_ne!(first.solution, second.solution);
    }

    /// The digits renamed in their order of appearance: two grids equal
    /// up to a renaming of the digits have the same form.
    fn renamed(grid: &Grid) -> Grid {
        let mut names = [0u8; 10];
        let mut next = 0;
        Grid(grid.0.map(|digit| {
            if names[usize::from(digit)] == 0 {
                next += 1;
                names[usize::from(digit)] = next;
            }
            names[usize::from(digit)]
        }))
    }

    /// The first band repeats its first row shifted by three cells, then
    /// by six: the pattern of the solver's first solution.
    fn cyclic_first_band(grid: &Grid) -> bool {
        (1..3).all(|row| {
            (0..9).all(|column| grid.0[row * 9 + column] == grid.0[(column + 3 * row) % 9])
        })
    }

    /// Full grids are valid, and varied: not all the same grid with its
    /// digits renamed, nor all of the solver's pattern.
    #[test]
    fn grilles_pleines_variees() {
        let mut rng = fastrand::Rng::with_seed(2026);
        let grids: Vec<Grid> = (0..50).map(|_| full_grid(&mut rng)).collect();
        assert!(grids.iter().all(valid_solution));
        let forms: std::collections::HashSet<String> = grids
            .iter()
            .map(|grid| String::from(renamed(grid)))
            .collect();
        assert!(forms.len() > 1, "all equal up to a renaming");
        assert!(!grids.iter().all(cyclic_first_band));
        // The solver's own pattern is cyclic: the test can tell.
        let pattern = solutions(&Grid::default(), 1).1.unwrap_or_default();
        assert!(cyclic_first_band(&pattern), "{}", String::from(pattern));
        // The orders of the bands keep each band whole.
        for _ in 0..20 {
            let order = band_preserving_order(&mut rng);
            let mut sorted = order;
            sorted.sort_unstable();
            assert_eq!(sorted, [0, 1, 2, 3, 4, 5, 6, 7, 8]);
            assert!(
                order
                    .chunks(3)
                    .all(|band| band.iter().all(|&row| row / 3 == band[0] / 3))
            );
        }
    }

    #[test]
    fn cases() {
        assert_eq!(Cell::try_from(0).map(Cell::index), Ok(0));
        assert_eq!(Cell::try_from(80).map(usize::from), Ok(80));
        assert!(Cell::try_from(81).is_err());
        assert!(serde_json::from_str::<Cell>("81").is_err());
        assert!(serde_json::from_str::<Cell>("-1").is_err());
        assert_eq!(
            serde_json::from_str::<Cell>("40").ok(),
            Cell::try_from(40).ok()
        );
    }
}
