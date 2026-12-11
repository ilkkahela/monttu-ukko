use std::collections::HashSet;

use crate::piece::{Piece, PieceKind};

/// Columns. At most 62, so a row and the walls either side fit in a `u64`
/// bitmask.
pub const BOARD_WIDTH: usize = 19;
/// Rows, including the open air above the pit where pieces enter.
pub const BOARD_HEIGHT: usize = 42;

/// A settled square. Squares that came from the same piece share an `id`
/// and move together when shoved or when they fall.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Block {
    pub kind: PieceKind,
    pub id: u32,
}

type Row = [Option<Block>; BOARD_WIDTH];

/// The well of settled blocks. Row 0 is the bottom.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Board {
    rows: [Row; BOARD_HEIGHT],
}

impl Default for Board {
    fn default() -> Self {
        Board {
            rows: [[None; BOARD_WIDTH]; BOARD_HEIGHT],
        }
    }
}

impl Board {
    pub fn new() -> Self {
        Self::default()
    }

    /// The shape of the block at `(x, y)`, or `None` if empty or off the board.
    pub fn get(&self, x: i32, y: i32) -> Option<PieceKind> {
        self.block(x, y).map(|block| block.kind)
    }

    pub fn block(&self, x: i32, y: i32) -> Option<Block> {
        if Self::in_bounds(x, y) {
            self.rows[y as usize][x as usize]
        } else {
            None
        }
    }

    pub fn set(&mut self, x: i32, y: i32, block: Option<Block>) {
        if Self::in_bounds(x, y) {
            self.rows[y as usize][x as usize] = block;
        }
    }

    pub fn in_bounds(x: i32, y: i32) -> bool {
        (0..BOARD_WIDTH as i32).contains(&x) && (0..BOARD_HEIGHT as i32).contains(&y)
    }

    /// True if `(x, y)` is on the board and empty.
    pub fn is_free(&self, x: i32, y: i32) -> bool {
        Self::in_bounds(x, y) && self.rows[y as usize][x as usize].is_none()
    }

    pub fn fits(&self, piece: &Piece) -> bool {
        piece.cells().iter().all(|&(x, y)| self.is_free(x, y))
    }

    /// Where `piece` comes to rest if dropped straight down.
    pub fn drop_position(&self, piece: Piece) -> Piece {
        let mut landed = piece;
        while self.fits(&landed.moved(0, -1)) {
            landed = landed.moved(0, -1);
        }
        landed
    }

    /// Writes the piece's cells into the board as group `id`.
    pub fn place(&mut self, piece: &Piece, id: u32) {
        let block = Block {
            kind: piece.kind,
            id,
        };
        for (x, y) in piece.cells() {
            self.set(x, y, Some(block));
        }
    }

    /// Every settled block with its position.
    pub fn blocks(&self) -> impl Iterator<Item = (i32, i32, Block)> + '_ {
        self.rows.iter().enumerate().flat_map(|(y, row)| {
            row.iter()
                .enumerate()
                .filter_map(move |(x, cell)| cell.map(|block| (x as i32, y as i32, block)))
        })
    }

    /// Moves every block in the groups `ids` by `(dx, dy)`, if each lands on the
    /// board in a cell that is empty (or vacated by the move) and not `blocked`.
    /// Returns whether anything moved.
    pub fn move_groups(
        &mut self,
        ids: &[u32],
        dx: i32,
        dy: i32,
        blocked: impl Fn(i32, i32) -> bool,
    ) -> bool {
        let moving: Vec<_> = self.blocks().filter(|(_, _, b)| ids.contains(&b.id)).collect();
        let room = moving.iter().all(|&(x, y, _)| {
            let (nx, ny) = (x + dx, y + dy);
            Self::in_bounds(nx, ny)
                && !blocked(nx, ny)
                && self.block(nx, ny).is_none_or(|b| ids.contains(&b.id))
        });
        if moving.is_empty() || !room {
            return false;
        }
        for &(x, y, _) in &moving {
            self.set(x, y, None);
        }
        for &(x, y, block) in &moving {
            self.set(x + dx, y + dy, Some(block));
        }
        true
    }

    /// Groups with nothing holding them up: not on the floor, and not resting
    /// (directly or through other groups) on something that is. Cells in
    /// `props` also hold groups up.
    pub fn loose_groups(&self, props: &[(i32, i32)]) -> Vec<u32> {
        let mut held: HashSet<u32> = HashSet::new();
        loop {
            let before = held.len();
            for (x, y, block) in self.blocks() {
                if held.contains(&block.id) {
                    continue;
                }
                let resting = y == 0
                    || props.contains(&(x, y - 1))
                    || self
                        .block(x, y - 1)
                        .is_some_and(|under| under.id != block.id && held.contains(&under.id));
                if resting {
                    held.insert(block.id);
                }
            }
            if held.len() == before {
                break;
            }
        }
        let mut loose: Vec<u32> = self
            .blocks()
            .map(|(_, _, block)| block.id)
            .filter(|id| !held.contains(id))
            .collect();
        loose.sort_unstable();
        loose.dedup();
        loose
    }

    pub fn row_is_full(&self, y: usize) -> bool {
        self.rows[y].iter().all(Option::is_some)
    }

    /// Indices of complete rows, bottom first.
    pub fn full_rows(&self) -> Vec<usize> {
        (0..BOARD_HEIGHT).filter(|&y| self.row_is_full(y)).collect()
    }

    /// Removes every complete row, drops the rows above, and returns how many went.
    pub fn clear_full_rows(&mut self) -> usize {
        let mut write = 0;
        for read in 0..BOARD_HEIGHT {
            if !self.row_is_full(read) {
                self.rows[write] = self.rows[read];
                write += 1;
            }
        }
        for row in &mut self.rows[write..] {
            *row = [None; BOARD_WIDTH];
        }
        BOARD_HEIGHT - write
    }

    /// Height of each column: one above its highest block, 0 if empty.
    pub fn column_heights(&self) -> [usize; BOARD_WIDTH] {
        let mut heights = [0; BOARD_WIDTH];
        for (x, height) in heights.iter_mut().enumerate() {
            *height = (0..BOARD_HEIGHT)
                .rev()
                .find(|&y| self.rows[y][x].is_some())
                .map_or(0, |y| y + 1);
        }
        heights
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(id: u32) -> Option<Block> {
        Some(Block {
            kind: PieceKind::O,
            id,
        })
    }

    #[test]
    fn spawned_pieces_fit_an_empty_board() {
        let board = Board::new();
        for kind in PieceKind::ALL {
            assert!(board.fits(&Piece::spawn(kind)), "{kind:?}");
        }
    }

    #[test]
    fn drop_lands_on_the_floor() {
        let board = Board::new();
        let landed = board.drop_position(Piece::spawn(PieceKind::O));
        assert!(landed.cells().iter().any(|&(_, y)| y == 0));
        assert!(board.fits(&landed));
    }

    #[test]
    fn clearing_shifts_rows_down() {
        let mut board = Board::new();
        for x in 0..BOARD_WIDTH as i32 {
            board.set(x, 0, block(1));
        }
        board.set(3, 1, block(2));
        assert_eq!(board.full_rows(), vec![0]);
        assert_eq!(board.clear_full_rows(), 1);
        assert_eq!(board.block(3, 0), block(2));
        assert_eq!(board.get(3, 1), None);
        assert_eq!(board.column_heights()[3], 1);
    }

    #[test]
    fn groups_move_together_and_only_into_room() {
        let mut board = Board::new();
        board.set(2, 0, block(1));
        board.set(3, 0, block(1));
        board.set(5, 0, block(2));
        assert!(board.move_groups(&[1], 1, 0, |_, _| false));
        assert_eq!((board.block(3, 0), board.block(4, 0)), (block(1), block(1)));
        // Next to group 2 now: no room.
        assert!(!board.move_groups(&[1], 1, 0, |_, _| false));
        assert!(!board.move_groups(&[1], -1, 0, |x, _| x == 2));
    }

    #[test]
    fn finds_groups_with_nothing_underneath() {
        let mut board = Board::new();
        board.set(0, 0, block(1));
        board.set(0, 1, block(2)); // on group 1
        board.set(1, 1, block(2));
        board.set(4, 3, block(3)); // floating
        board.set(4, 4, block(4)); // on the floating one
        board.set(7, 2, block(5)); // held up by a prop
        assert_eq!(board.loose_groups(&[(7, 1)]), vec![3, 4]);
    }
}
