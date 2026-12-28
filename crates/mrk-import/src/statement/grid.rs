//! The lines of a file, whatever its format, and the limits on what they hold.

use mrk_domain::recurring::Date;

use super::{MAX_CELLS, MAX_ROWS, MAX_UNPACKED_BYTES, Refusal, Spent};

/// Most columns, and most characters in a cell (N-533).
pub(super) const MAX_COLUMNS: u32 = 256;
pub(super) const MAX_CELL_CHARS: usize = 100_000;
/// Lines with something in them that may come before the first movement, on top of
/// [`MAX_ROWS`]. Where the titles are isn't known yet while the lines are read.
const MAX_LINES_ABOVE: u32 = 1_000;

pub(super) enum Cell {
    Text(Box<str>),
    /// A spreadsheet's number, in digits: `-45990.5`.
    Number(Box<str>),
    /// A spreadsheet's date cell.
    Date(Date),
    /// A formula that nobody calculated, or whose result is an error.
    NoResult,
}

impl Cell {
    /// As text, without the spaces around it. A formula without a result has none.
    pub(super) fn text(&self) -> String {
        match self {
            Self::Text(text) | Self::Number(text) => text.trim().to_owned(),
            Self::Date(date) => date.to_string(),
            Self::NoResult => String::new(),
        }
    }
}

pub(super) struct Line {
    /// Counted from 1.
    pub(super) number: u32,
    /// Those that aren't empty, by column.
    cells: Vec<(u32, Cell)>,
}

impl Grid {
    /// How many columns its widest line has.
    pub(super) fn width(&self) -> u32 {
        self.lines.iter().map(Line::width).max().unwrap_or(0)
    }

    pub(super) fn line(&self, number: u32) -> Option<&Line> {
        let index = self.lines.binary_search_by_key(&number, |l| l.number);
        index.ok().map(|i| &self.lines[i])
    }
}

impl Line {
    /// `cells` are in the order of their columns.
    pub(super) fn new(number: u32, cells: Vec<(u32, Cell)>) -> Self {
        Self { number, cells }
    }

    pub(super) fn width(&self) -> u32 {
        self.cells.last().map_or(0, |(column, _)| column + 1)
    }

    /// Its cells as text, up to its last one.
    pub(super) fn texts(&self) -> Vec<String> {
        let text = |column| self.cell(column).map(Cell::text).unwrap_or_default();
        (0..self.width()).map(text).collect()
    }

    pub(super) fn cells(&self) -> impl Iterator<Item = (u32, &Cell)> {
        self.cells.iter().map(|(column, cell)| (*column, cell))
    }

    pub(super) fn cell(&self, column: u32) -> Option<&Cell> {
        let index = self.cells.binary_search_by_key(&column, |(at, _)| *at);
        index.ok().map(|i| &self.cells[i].1)
    }
}

/// The lines that aren't blank, in order.
#[derive(Default)]
pub(super) struct Grid {
    pub(super) lines: Vec<Line>,
}

/// Takes cells in the file's order and stops at the first one over a limit.
pub(super) struct Builder<'a> {
    cells: Vec<(u32, u32, Cell)>,
    lines: u32,
    spent: &'a mut Spent,
}

impl<'a> Builder<'a> {
    pub(super) fn new(spent: &'a mut Spent) -> Self {
        Self {
            cells: Vec::new(),
            lines: 0,
            spent,
        }
    }

    /// Text that was copied to get here, kept or not.
    pub(super) fn count_text(&mut self, text: &str) -> Result<(), Refusal> {
        self.spent.text_bytes += text.len() as u64;
        match self.spent.text_bytes > MAX_UNPACKED_BYTES {
            true => Err(Refusal::TooLargeUnpacked),
            false => Ok(()),
        }
    }

    /// `line` counts from 1 and `column` from 0. Whether it is kept: an empty cell is not.
    pub(super) fn add(&mut self, line: u32, column: u32, cell: Cell) -> Result<bool, Refusal> {
        if let Cell::Text(text) | Cell::Number(text) = &cell {
            self.count_text(text)?;
            if text.trim().is_empty() {
                return Ok(false);
            }
            check_length(text)?;
        }
        if column >= MAX_COLUMNS {
            return Err(Refusal::NotATable);
        }
        self.spent.cells += 1;
        if self.spent.cells > MAX_CELLS {
            return Err(Refusal::NotATable);
        }
        if self.cells.last().is_none_or(|(last, ..)| *last != line) {
            self.lines += 1;
            if self.lines > MAX_ROWS + MAX_LINES_ABOVE {
                return Err(Refusal::TooManyRows);
            }
        }
        self.cells.push((line, column, cell));
        Ok(true)
    }

    pub(super) fn finish(self) -> Grid {
        let mut cells = self.cells;
        // Stable: of two cells in one place, the later one counts.
        cells.sort_by_key(|(line, column, _)| (*line, *column));
        let mut grid = Grid::default();
        for (number, column, cell) in cells {
            match grid.lines.last_mut() {
                Some(line) if line.number == number => match line.cells.last_mut() {
                    Some((last, same)) if *last == column => *same = cell,
                    _ => line.cells.push((column, cell)),
                },
                _ => grid.lines.push(Line {
                    number,
                    cells: vec![(column, cell)],
                }),
            }
        }
        grid
    }
}

/// Of a cell, or of its formula.
pub(super) fn check_length(text: &str) -> Result<(), Refusal> {
    match text.len() > MAX_CELL_CHARS && text.chars().count() > MAX_CELL_CHARS {
        true => Err(Refusal::NotATable),
        false => Ok(()),
    }
}

/// `C3`: its line, from 1, and its column, from 0.
pub(super) fn place(cell: &str) -> Option<(u32, u32)> {
    let digits = cell.find(|c: char| c.is_ascii_digit())?;
    let (letters, line) = cell.split_at(digits);
    if !(1..=3).contains(&letters.len()) || !line.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let column = letters.bytes().try_fold(0_u32, |column, letter| {
        let letter = letter.to_ascii_uppercase();
        let place = letter.is_ascii_uppercase().then(|| letter - b'A')?;
        Some(column * 26 + u32::from(place) + 1)
    })?;
    Some((line.parse().ok()?, column - 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cell_s_place() {
        assert_eq!(place("A1"), Some((1, 0)));
        assert_eq!(place("af12"), Some((12, 31)));
        assert_eq!(place("XFD1048576"), Some((1_048_576, 16_383)));
        for cell in ["", "A", "7", "ABCD1", "A1:B2", "$A$1", "ñ1", "A99999999999"] {
            assert_eq!(place(cell), None, "{cell}");
        }
    }
}
