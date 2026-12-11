use crate::board::{BOARD_HEIGHT, BOARD_WIDTH};

/// The seven tetromino shapes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PieceKind {
    I,
    O,
    T,
    S,
    Z,
    J,
    L,
}

impl PieceKind {
    pub const ALL: [PieceKind; 7] = [
        PieceKind::I,
        PieceKind::O,
        PieceKind::T,
        PieceKind::S,
        PieceKind::Z,
        PieceKind::J,
        PieceKind::L,
    ];

    /// Side length of the square box the piece rotates inside.
    pub fn box_size(self) -> i32 {
        match self {
            PieceKind::I => 4,
            PieceKind::O => 2,
            _ => 3,
        }
    }

    /// Cells of the spawn orientation as `(column, row)` inside the rotation box,
    /// with row 0 at the top of the box.
    fn spawn_cells(self) -> [(i32, i32); 4] {
        match self {
            PieceKind::I => [(0, 1), (1, 1), (2, 1), (3, 1)],
            PieceKind::O => [(0, 0), (1, 0), (0, 1), (1, 1)],
            PieceKind::T => [(1, 0), (0, 1), (1, 1), (2, 1)],
            PieceKind::S => [(1, 0), (2, 0), (0, 1), (1, 1)],
            PieceKind::Z => [(0, 0), (1, 0), (1, 1), (2, 1)],
            PieceKind::J => [(0, 0), (0, 1), (1, 1), (2, 1)],
            PieceKind::L => [(2, 0), (0, 1), (1, 1), (2, 1)],
        }
    }

    /// Cells for a rotation (0..4, each step a quarter turn clockwise) as
    /// `(column, row)` inside the rotation box, row 0 at the top.
    pub fn cells(self, rotation: u8) -> [(i32, i32); 4] {
        let n = self.box_size();
        let mut cells = self.spawn_cells();
        for _ in 0..rotation % 4 {
            for cell in &mut cells {
                *cell = (n - 1 - cell.1, cell.0);
            }
        }
        cells
    }

    /// How many rotations give different shapes. Rotations past this count
    /// repeat an earlier shape one cell over, so a search can skip them.
    pub fn distinct_rotations(self) -> u8 {
        match self {
            PieceKind::O => 1,
            PieceKind::I | PieceKind::S | PieceKind::Z => 2,
            _ => 4,
        }
    }
}

/// A piece on the board. `(x, y)` is the top-left corner of its rotation box,
/// in board coordinates where y = 0 is the bottom row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Piece {
    pub kind: PieceKind,
    pub rotation: u8,
    pub x: i32,
    pub y: i32,
}

impl Piece {
    /// The piece in its starting orientation, centred at the top of the board.
    pub fn spawn(kind: PieceKind) -> Self {
        Piece {
            kind,
            rotation: 0,
            x: (BOARD_WIDTH as i32 - kind.box_size()) / 2,
            y: BOARD_HEIGHT as i32 - 1,
        }
    }

    /// The four board cells `(x, y)` the piece covers.
    pub fn cells(&self) -> [(i32, i32); 4] {
        self.kind
            .cells(self.rotation)
            .map(|(col, row)| (self.x + col, self.y - row))
    }

    /// The point the piece turns around, in board coordinates (cell corners
    /// at whole numbers): the middle of its rotation box.
    pub fn rotation_center(&self) -> (f32, f32) {
        let half = self.kind.box_size() as f32 / 2.0;
        (self.x as f32 + half, (self.y + 1) as f32 - half)
    }

    pub fn moved(self, dx: i32, dy: i32) -> Self {
        Piece {
            x: self.x + dx,
            y: self.y + dy,
            ..self
        }
    }

    /// The piece turned by `quarter_turns` clockwise (3 = one turn counter-clockwise).
    pub fn rotated(self, quarter_turns: u8) -> Self {
        Piece {
            rotation: (self.rotation + quarter_turns) % 4,
            ..self
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn four_turns_is_identity() {
        for kind in PieceKind::ALL {
            let mut a = kind.cells(0);
            let mut b = kind.cells(4);
            a.sort();
            b.sort();
            assert_eq!(a, b, "{kind:?}");
        }
    }

    #[test]
    fn t_turns_clockwise() {
        let mut cells = PieceKind::T.cells(1);
        cells.sort();
        // Vertical bar in the middle column, nub pointing right.
        assert_eq!(cells, [(1, 0), (1, 1), (1, 2), (2, 1)]);
    }
}
