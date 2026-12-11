//! The autopilot: picks a landing spot for each piece and steers it there.
//!
//! Placements are judged with Pierre Dellacherie's six board features, using
//! the weights Islam El-Ashi tuned for them ("El-Tetris"), one piece deep. It
//! plays to keep the pit low and free of holes.

use crate::board::{BOARD_HEIGHT, BOARD_WIDTH, Board};
use crate::game::{Action, Falling, Game, Move, Phase, ROTATION_KICKS};
use crate::piece::{Piece, PieceKind};

/// How much each feature counts when judging a placement.
/// `eroded_cells` is a reward; the others are penalties.
#[derive(Clone, Copy, Debug)]
pub struct Weights {
    /// How high the piece comes to rest.
    pub landing_height: f32,
    /// Rows cleared times the piece's own cells in them.
    pub eroded_cells: f32,
    /// Changes between filled and empty along each row, walls counting as filled.
    pub row_transitions: f32,
    /// Changes between filled and empty up each column, the floor counting as filled.
    pub column_transitions: f32,
    /// Empty cells with something above them.
    pub holes: f32,
    /// Cells walled in on both sides, counting deeper wells far more.
    pub wells: f32,
}

impl Default for Weights {
    /// El-Ashi's tuned values for Dellacherie's features.
    fn default() -> Self {
        Weights {
            landing_height: 4.500_159,
            eroded_cells: 3.418_127,
            row_transitions: 3.217_888,
            column_transitions: 9.348_695,
            holes: 7.899_265,
            wells: 3.385_597,
        }
    }
}

/// The result of locking one piece into a grid.
#[derive(Clone, Copy)]
struct Placed {
    grid: Grid,
    /// The middle row of the piece where it landed.
    landing_height: f32,
    eroded_cells: u32,
}

impl Placed {
    /// What the move itself is worth, apart from the board it leaves.
    fn move_value(&self, weights: &Weights) -> f32 {
        weights.eroded_cells * self.eroded_cells as f32 - weights.landing_height * self.landing_height
    }
}

/// The board reduced to one bitmask per row, for searching quickly.
#[derive(Clone, Copy)]
struct Grid {
    rows: [u64; BOARD_HEIGHT],
}

const FULL_ROW: u64 = (1 << BOARD_WIDTH) - 1;

/// Only this many of the best first placements are looked at again with the
/// next piece, to keep planning quick on a wide board.
const LOOKAHEAD_BEAM: usize = 12;

impl Grid {
    fn from_board(board: &Board) -> Self {
        let mut rows = [0; BOARD_HEIGHT];
        for (x, y, _) in board.blocks() {
            rows[y as usize] |= 1u64 << x;
        }
        Grid { rows }
    }

    fn fits(&self, piece: &Piece) -> bool {
        piece.cells().iter().all(|&(x, y)| {
            (0..BOARD_WIDTH as i32).contains(&x)
                && (0..BOARD_HEIGHT as i32).contains(&y)
                && self.rows[y as usize] & (1u64 << x) == 0
        })
    }

    fn drop_position(&self, piece: Piece) -> Piece {
        let mut landed = piece;
        while self.fits(&landed.moved(0, -1)) {
            landed = landed.moved(0, -1);
        }
        landed
    }

    /// Locks `piece` in and clears full rows.
    fn after_placing(&self, piece: &Piece) -> Placed {
        let cells = piece.cells();
        let mut placed = *self;
        for &(x, y) in &cells {
            placed.rows[y as usize] |= 1u64 << x;
        }
        let mut grid = Grid {
            rows: [0; BOARD_HEIGHT],
        };
        let mut kept = 0;
        let mut cleared = 0;
        let mut own_cells_cleared = 0;
        for (y, &row) in placed.rows.iter().enumerate() {
            if row == FULL_ROW {
                cleared += 1;
                own_cells_cleared += cells.iter().filter(|c| c.1 == y as i32).count() as u32;
            } else {
                grid.rows[kept] = row;
                kept += 1;
            }
        }
        let (low, high) = cells
            .iter()
            .fold((i32::MAX, i32::MIN), |(lo, hi), c| (lo.min(c.1), hi.max(c.1)));
        Placed {
            grid,
            landing_height: (low + high) as f32 / 2.0,
            eroded_cells: cleared * own_cells_cleared,
        }
    }

    /// How good the board is to play on: higher is better.
    fn evaluate(&self, weights: &Weights) -> f32 {
        let height = self.rows.iter().rposition(|&row| row != 0).map_or(0, |top| top + 1);
        // Empty rows have a transition at each wall; the floor counts as filled.
        let mut row_transitions = 2 * (BOARD_HEIGHT - height) as u32;
        let mut column_transitions = (!self.rows[0] & FULL_ROW).count_ones();
        let mut holes = 0;
        let mut wells = 0;
        let mut well_depths = [0u32; BOARD_WIDTH];
        let mut above_wells = 0u64;
        let mut covered = 0u64;
        let walls = 1 | (1u64 << (BOARD_WIDTH + 1));
        let pairs = (1u64 << (BOARD_WIDTH + 1)) - 1;
        for y in (0..height).rev() {
            let row = self.rows[y];
            let above = self.rows.get(y + 1).copied().unwrap_or(0);

            let walled = (row << 1) | walls;
            row_transitions += ((walled ^ (walled >> 1)) & pairs).count_ones();
            column_transitions += (row ^ above).count_ones();

            covered |= row;
            holes += (covered & !row).count_ones();

            // Empty cells with something solid on both sides; a well n deep
            // counts 1 + 2 + ... + n.
            let left_filled = (row << 1) | 1;
            let right_filled = (row >> 1) | (1 << (BOARD_WIDTH - 1));
            let well = !row & FULL_ROW & left_filled & right_filled;
            let mut cells = well;
            while cells != 0 {
                let x = cells.trailing_zeros() as usize;
                cells &= cells - 1;
                let depth = &mut well_depths[x];
                *depth = if above_wells >> x & 1 == 1 { *depth + 1 } else { 1 };
                wells += *depth;
            }
            above_wells = well;
        }

        -weights.row_transitions * row_transitions as f32
            - weights.column_transitions * column_transitions as f32
            - weights.holes * holes as f32
            - weights.wells * wells as f32
    }

    fn landing_spots(&self, from: Piece) -> Vec<Piece> {
        let mut spots = Vec::with_capacity(4 * BOARD_WIDTH);
        for rotation in 0..from.kind.distinct_rotations() {
            let turned = Piece { rotation, ..from };
            let Some(start) = ROTATION_KICKS
                .iter()
                .map(|&dx| turned.moved(dx, 0))
                .find(|candidate| self.fits(candidate))
            else {
                continue;
            };
            for (first, dx) in [(start, -1), (start.moved(1, 0), 1)] {
                let mut piece = first;
                while self.fits(&piece) {
                    spots.push(self.drop_position(piece));
                    piece = piece.moved(dx, 0);
                }
            }
        }
        spots
    }
}

/// Every resting place reachable from `from` by turning where it is, sliding
/// sideways, then dropping straight down.
pub fn landing_spots(board: &Board, from: Piece) -> Vec<Piece> {
    Grid::from_board(board).landing_spots(from)
}

/// The best landing spot for the piece `current`, looking one piece ahead when `next` is known.
pub fn choose_placement(
    board: &Board,
    current: Piece,
    next: Option<PieceKind>,
    weights: &Weights,
) -> Option<Piece> {
    choose_placement_where(board, current, next, weights, |_| true)
}

/// Like [`choose_placement`], but prefers spots that pass `reachable`, falling
/// back to any spot if none do.
pub fn choose_placement_where(
    board: &Board,
    current: Piece,
    next: Option<PieceKind>,
    weights: &Weights,
    reachable: impl Fn(&Piece) -> bool,
) -> Option<Piece> {
    let grid = Grid::from_board(board);
    let all = grid.landing_spots(current);
    let in_reach: Vec<Piece> = all.iter().copied().filter(|spot| reachable(spot)).collect();
    let candidates = if in_reach.is_empty() { all } else { in_reach };
    // Judge every spot on its own first.
    let mut first: Vec<(f32, Piece, Placed)> = candidates
        .into_iter()
        .map(|spot| {
            let placed = grid.after_placing(&spot);
            let value = placed.move_value(weights) + placed.grid.evaluate(weights);
            (value, spot, placed)
        })
        .collect();
    first.sort_by(|a, b| b.0.total_cmp(&a.0));
    let Some(next) = next else {
        return first.first().map(|&(_, spot, _)| spot);
    };

    // Then look again at the most promising ones with the next piece in mind.
    let mut best: Option<(f32, Piece)> = None;
    for (_, spot, placed) in first.into_iter().take(LOOKAHEAD_BEAM) {
        let value = placed.move_value(weights)
            + placed
                .grid
                .landing_spots(Piece::spawn(next))
                .iter()
                .map(|spot2| {
                    let second = placed.grid.after_placing(spot2);
                    second.move_value(weights) + second.grid.evaluate(weights)
                })
                // No room for the next piece means this spot loses the game.
                .fold(f32::NEG_INFINITY, f32::max);
        if best.is_none_or(|(best_value, _)| value > best_value) {
            best = Some((value, spot));
        }
    }
    best.map(|(_, spot)| spot)
}

/// What the autopilot means to do with one falling piece.
#[derive(Clone, Debug)]
struct Course {
    serial: u64,
    target: Option<Piece>,
    /// Ticks to wait before the next steering move.
    cooldown: u32,
    /// The piece as it was when the last steering move was sent.
    last_steer: Option<Piece>,
    /// Set when steering stopped making progress; the piece is just dropped.
    blocked: bool,
}

/// Plays the game in real time. It plans a landing spot for each piece as it
/// appears, and keeps re-planning while the pieces fall, so it reacts to the
/// board changing and to how far each piece has already come. With several
/// pieces in play it steers them all at once, each at its own pace, planning
/// each one on the board the pieces below it are expected to leave. Its
/// moves are paced so they can be followed by eye.
#[derive(Clone, Debug)]
pub struct Autopilot {
    pub weights: Weights,
    /// Ticks to wait after a piece appears before moving it.
    pub think_ticks: u32,
    /// Ticks between sideways moves.
    pub move_ticks: u32,
    /// Ticks between turns.
    pub turn_ticks: u32,
    /// Ticks between soft-drop steps once the piece is lined up.
    pub drop_ticks: u32,
    /// Plans afresh this often while pieces fall.
    pub replan_ticks: u32,
    /// One for each piece in play, in the order they came in.
    courses: Vec<Course>,
    /// The board revision the plans were made for.
    planned_for: Option<u64>,
    since_plan: u32,
}

impl Default for Autopilot {
    fn default() -> Self {
        Autopilot {
            weights: Weights::default(),
            think_ticks: 8,
            move_ticks: 3,
            turn_ticks: 3,
            drop_ticks: 2,
            replan_ticks: 12,
            courses: Vec::new(),
            planned_for: None,
            since_plan: 0,
        }
    }
}

/// Quarter turns needed to get from one rotation to another, either way round.
fn turns_between(from: u8, to: u8) -> i32 {
    let clockwise = i32::from((to + 4 - from) % 4);
    clockwise.min(4 - clockwise)
}

impl Autopilot {
    pub fn new() -> Self {
        Self::default()
    }

    /// Where the autopilot means to land the pieces now falling, for those
    /// it has planned: each falling piece paired with its landing spot.
    pub fn targets(&self, game: &Game) -> Vec<(Falling, Piece)> {
        if game.lull_ticks() > 0 {
            return Vec::new();
        }
        game.falling()
            .iter()
            .filter_map(|falling| {
                let target = self
                    .courses
                    .iter()
                    .find(|course| course.serial == falling.serial)?
                    .target?;
                Some((*falling, target))
            })
            .collect()
    }

    /// Where the next piece should come in while the stack blocks its usual
    /// entry (see [`Game::entry_blocked`]): of the places along the top
    /// where it has room, turned any way, the one that leaves the best
    /// board if it drops straight down from there, the nearest the middle
    /// if several are as good. `None` if the entry is clear, or the piece
    /// has no room anywhere along the top. Pass it to [`Game::enter_at`].
    pub fn choose_entry(&self, game: &Game) -> Option<Piece> {
        if !game.entry_blocked() {
            return None;
        }
        let usual = Piece::spawn(game.upcoming().next()?);
        let grid = Grid::from_board(game.board());
        let mut best: Option<(f32, Piece)> = None;
        for rotation in 0..usual.kind.distinct_rotations() {
            // A piece's box can hang past the walls where it has no cells.
            for x in -usual.kind.box_size()..BOARD_WIDTH as i32 {
                let entry = Piece {
                    rotation,
                    x,
                    ..usual
                };
                if !game.can_enter(&entry) {
                    continue;
                }
                let placed = grid.after_placing(&grid.drop_position(entry));
                let off_middle = (x - usual.x).abs() as f32;
                let value = placed.move_value(&self.weights) + placed.grid.evaluate(&self.weights)
                    - 1e-3 * off_middle;
                if best.is_none_or(|(best_value, _)| value > best_value) {
                    best = Some((value, entry));
                }
            }
        }
        best.map(|(_, entry)| entry)
    }

    /// Ticks a steering action takes up.
    fn pace(&self, action: Action) -> u32 {
        match action {
            Action::RotateCw | Action::RotateCcw => self.turn_ticks,
            Action::Left | Action::Right => self.move_ticks,
            Action::SoftDrop | Action::HardDrop => self.drop_ticks,
        }
        .max(1)
    }

    /// Picks a landing spot for every piece in play. The oldest goes first:
    /// it should land first, and each later piece is planned on the board
    /// with the earlier ones already in their spots.
    fn plan(&mut self, game: &Game) {
        // Only aim where a piece can still be lined up before it has fallen
        // to its landing height.
        let ticks_per_turn = self.pace(Action::RotateCw) as f32;
        let ticks_per_move = self.pace(Action::Left) as f32;
        let ticks_per_row = game.gravity_interval() as f32;
        let falling = game.falling();
        let mut board = *game.board();
        for (index, (course, falling)) in self.courses.iter_mut().zip(falling).enumerate() {
            let piece = falling.piece;
            let reachable = |spot: &Piece| {
                let turns = turns_between(piece.rotation, spot.rotation) as f32;
                let slides = (spot.x - piece.x).abs() as f32;
                let rows_fallen = (turns * ticks_per_turn + slides * ticks_per_move) / ticks_per_row;
                piece.y as f32 - rows_fallen >= spot.y as f32
            };
            let next = game
                .falling()
                .get(index + 1)
                .map(|later| later.piece.kind)
                .or_else(|| game.upcoming().next());
            course.target = choose_placement_where(&board, piece, next, &self.weights, reachable);
            course.last_steer = None;
            course.blocked = false;
            if let Some(target) = course.target {
                board.place(&target, u32::MAX);
                board.clear_full_rows();
            }
        }
        self.since_plan = 0;
    }

    /// The moves to pass to the next [`Game::tick`]: at most one for each
    /// falling piece.
    pub fn next_moves(&mut self, game: &Game) -> Vec<Move> {
        if *game.phase() != Phase::Falling || game.lull_ticks() > 0 {
            // Nothing to do while the game isn't taking moves.
            for course in &mut self.courses {
                course.last_steer = None;
            }
            return Vec::new();
        }

        // Keep up with the pieces in play: forget the ones that have landed,
        // and take on new ones after a moment's thought.
        let mut new_piece = false;
        let courses: Vec<Course> = game
            .falling()
            .iter()
            .map(|falling| {
                let known = self.courses.iter().find(|c| c.serial == falling.serial);
                known.cloned().unwrap_or_else(|| {
                    new_piece = true;
                    Course {
                        serial: falling.serial,
                        target: None,
                        cooldown: self.think_ticks,
                        last_steer: None,
                        blocked: false,
                    }
                })
            })
            .collect();
        self.courses = courses;
        if self.courses.is_empty() {
            return Vec::new();
        }

        self.since_plan += 1;
        let revision = Some(game.revision());
        if new_piece || self.planned_for != revision || self.since_plan >= self.replan_ticks {
            self.planned_for = revision;
            self.plan(game);
        }

        let mut courses = std::mem::take(&mut self.courses);
        let moves = courses
            .iter_mut()
            .zip(game.falling())
            .filter_map(|(course, falling)| {
                let action = self.steer(course, falling.piece, game)?;
                Some(Move {
                    serial: falling.serial,
                    action,
                })
            })
            .collect();
        self.courses = courses;
        moves
    }

    /// The next action for one piece, if it is time for one.
    fn steer(&self, course: &mut Course, piece: Piece, game: &Game) -> Option<Action> {
        if course.cooldown > 0 {
            course.cooldown -= 1;
            return None;
        }

        // A steering move that changed nothing means the way is blocked.
        if let Some(before) = course.last_steer.take()
            && before.x == piece.x
            && before.rotation == piece.rotation
        {
            course.blocked = true;
        }

        let action = match course.target {
            _ if course.blocked => Action::SoftDrop,
            Some(t) if piece.rotation != t.rotation => {
                if (t.rotation + 4 - piece.rotation) % 4 == 3 {
                    Action::RotateCcw
                } else {
                    Action::RotateCw
                }
            }
            Some(t) if piece.x < t.x => Action::Right,
            Some(t) if piece.x > t.x => Action::Left,
            _ => Action::SoftDrop,
        };

        let pace = if action == Action::SoftDrop {
            self.pace(action).min(game.gravity_interval())
        } else {
            course.last_steer = Some(piece);
            self.pace(action)
        };
        course.cooldown = pace.saturating_sub(1);
        Some(action)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::Rules;

    #[test]
    fn counts_every_spot_on_an_empty_board() {
        let board = Board::new();
        let spots = |kind| landing_spots(&board, Piece::spawn(kind)).len();
        let w = BOARD_WIDTH;
        assert_eq!(spots(PieceKind::O), w - 1);
        assert_eq!(spots(PieceKind::I), (w - 3) + w);
        assert_eq!(spots(PieceKind::T), 2 * ((w - 2) + (w - 1)));
    }

    #[test]
    fn prefers_completing_a_row() {
        let mut board = Board::new();
        // Bottom row full except the last column.
        for x in 0..BOARD_WIDTH as i32 - 1 {
            board.set(x, 0, Some(crate::board::Block { kind: PieceKind::O, id: 1 }));
        }
        let i_piece = Piece::spawn(PieceKind::I);
        let spot = choose_placement(&board, i_piece, None, &Weights::default()).unwrap();
        assert!(spot.cells().contains(&(BOARD_WIDTH as i32 - 1, 0)));
    }

    #[test]
    fn brings_pieces_in_beside_a_tower_that_blocks_the_entry() {
        let mut game = Game::with_rules(
            11,
            Rules {
                restart_on_top_out: false,
                fall_ticks: Some(2),
                next_piece_at: None,
            },
        );
        game.clear_falling_for_tests();
        // A tower up to the top over the middle third of the pit.
        let third = BOARD_WIDTH as i32 / 3;
        for x in third..2 * third {
            for y in 0..BOARD_HEIGHT as i32 {
                let block = crate::board::Block { kind: PieceKind::O, id: 1 };
                game.board_mut_for_tests().set(x, y, Some(block));
            }
        }
        let mut pilot = Autopilot::new();
        assert!(game.entry_blocked());
        let entry = pilot.choose_entry(&game).expect("room either side of the tower");
        assert!(entry.cells().iter().all(|&(x, _)| x < third || x >= 2 * third));

        // Left alone it would wait for ever; picking entries, it plays on.
        for _ in 0..3000 {
            if let Some(entry) = pilot.choose_entry(&game) {
                assert!(game.enter_at(entry));
            }
            let moves = pilot.next_moves(&game);
            game.tick(&moves);
        }
        assert!(game.stats().pieces >= 20, "only {} pieces", game.stats().pieces);
    }

    #[test]
    fn no_entry_is_chosen_while_the_usual_one_is_clear() {
        let game = Game::new(3);
        assert_eq!(Autopilot::new().choose_entry(&game), None);
    }

    #[test]
    fn holds_off_during_a_lull_then_carries_on() {
        let mut game = Game::new(7);
        let mut pilot = Autopilot::new();
        let serial = game.falling()[0].serial;
        assert!(game.force_turn(serial, true));
        for _ in 0..crate::game::LULL_TICKS {
            assert!(pilot.next_moves(&game).is_empty());
            game.tick(&[]);
        }
        let acted = (0..120).any(|_| {
            let moves = pilot.next_moves(&game);
            game.tick(&moves);
            !moves.is_empty()
        });
        assert!(acted);
    }

    #[test]
    fn plays_a_long_game_without_topping_out() {
        let mut game = Game::new(2026);
        let mut pilot = Autopilot::new();
        // About five and a half minutes of play at normal speed.
        for _ in 0..20_000 {
            let moves = pilot.next_moves(&game);
            game.tick(&moves);
            assert!(!matches!(game.phase(), Phase::GameOver { .. }), "topped out");
        }
        // A row takes BOARD_WIDTH cells to fill, and on a taller board each
        // piece has further to fall, so expect fewer on bigger boards.
        let expected = 400 / BOARD_WIDTH as u32;
        let lines = game.stats().lines;
        assert!(lines >= expected, "only {lines} lines, wanted {expected}");
    }

    #[test]
    fn steers_several_falling_pieces_at_once_without_topping_out() {
        let mut game = Game::with_rules(
            2026,
            Rules {
                restart_on_top_out: true,
                fall_ticks: Some(6),
                next_piece_at: Some(0.5),
            },
        );
        let mut pilot = Autopilot::new();
        let mut steered_two_at_once = false;
        for _ in 0..20_000 {
            let moves = pilot.next_moves(&game);
            let mut serials: Vec<u64> = moves.iter().map(|m| m.serial).collect();
            serials.dedup();
            steered_two_at_once |= serials.len() > 1;
            assert_eq!(serials.len(), moves.len(), "one move per piece");
            game.tick(&moves);
            assert!(!matches!(game.phase(), Phase::GameOver { .. }), "topped out");
        }
        assert!(steered_two_at_once, "never moved two pieces in the same tick");
        let lines = game.stats().lines;
        assert!(lines >= 10, "only {lines} lines");
    }
}
