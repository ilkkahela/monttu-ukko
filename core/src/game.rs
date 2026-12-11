use std::collections::VecDeque;

use crate::board::{BOARD_HEIGHT, Board};
use crate::piece::{Piece, PieceKind};
use crate::rng::Bag;

/// The simulation advances in fixed ticks; the front end decides how fast to run them.
pub const TICKS_PER_SECOND: u32 = 60;
/// How long completed rows stay on screen before they are removed.
pub const CLEAR_TICKS: u32 = 18;
/// How long the final board stays on screen before a new game starts.
pub const GAME_OVER_TICKS: u32 = 180;
/// How many upcoming pieces are known in advance.
pub const PREVIEW_COUNT: usize = 3;
/// Settled pieces with nothing under them fall one row this often, when
/// the speed goes with the level (see [`Rules::fall_ticks`]).
pub const LOOSE_FALL_TICKS: u32 = 4;
/// Ticks between the columns a kicked piece slides.
pub const KICK_SLIDE_TICKS: u32 = 1;
/// After a kick or a forced turn, ticks during which the game takes no
/// steering actions: a one-second lull before the player at the controls
/// can act again.
pub const LULL_TICKS: u32 = TICKS_PER_SECOND;

/// Points for clearing 1, 2, 3 or 4 rows at once, multiplied by the level.
const LINE_POINTS: [u64; 5] = [0, 100, 300, 500, 800];
const LINES_PER_LEVEL: u32 = 10;

/// Rotation tries these sideways shifts, in order, if the turned piece does not fit in place.
pub(crate) const ROTATION_KICKS: [i32; 5] = [0, -1, 1, -2, 2];

/// One move a player (human or autopilot) can make with a falling piece during a tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Left,
    Right,
    RotateCw,
    RotateCcw,
    /// Move down one row now; locks the piece if it is already resting.
    SoftDrop,
    /// Drop as far as it will go, and lock at once if it came to rest on
    /// settled blocks or the floor.
    HardDrop,
}

/// An action for one of the falling pieces, picked out by its serial.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Move {
    pub serial: u64,
    pub action: Action,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Pieces fall and take actions.
    Falling,
    /// Rows were completed; they disappear when the countdown ends.
    /// Everything else holds still until then.
    Clearing { rows: Vec<usize>, ticks_left: u32 },
    /// The stack reached the top; a new game starts when the countdown ends.
    GameOver { ticks_left: u32 },
}

/// Rule variations.
#[derive(Clone, Copy, Debug)]
pub struct Rules {
    /// When a new piece has no room: end the game and start over (`true`),
    /// or wait until room appears (`false`).
    pub restart_on_top_out: bool,
    /// Ticks between beats of the fall clock. On each beat the pieces in
    /// play all drop one row together, and so do settled blocks that have
    /// lost their footing. `None` means the clock starts slow and speeds up
    /// with the level, and loose blocks drop every `LOOSE_FALL_TICKS`.
    /// Can be changed mid-game with [`Game::set_fall_ticks`].
    pub fall_ticks: Option<u32>,
    /// When the next piece comes in. `Some(share)`: as soon as the newest
    /// piece in play has fallen that share of the way down to where it would
    /// land, so several pieces fall at once (`Some(0.5)` is halfway). `None`:
    /// one piece at a time, the next coming in when the last one lands.
    pub next_piece_at: Option<f32>,
}

impl Default for Rules {
    fn default() -> Self {
        Rules {
            restart_on_top_out: true,
            fall_ticks: None,
            next_piece_at: None,
        }
    }
}

/// Numbers for the current game.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    pub score: u64,
    pub lines: u32,
    pub level: u32,
    pub pieces: u32,
    /// Clears of 1, 2, 3 and 4 rows at once.
    pub clears: [u32; 4],
}

/// A piece in play, on its way down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Falling {
    pub piece: Piece,
    /// Tells pieces apart: each new piece gets the next number, and its
    /// blocks keep it as their group id once it settles.
    pub serial: u64,
    /// The row it came in at.
    entry_y: i32,
}

/// What a falling piece would run into one row further down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Below {
    Nothing,
    /// Settled blocks or the floor: it would come to rest here.
    Ground,
    /// Another falling piece: it has to wait for that one to move on.
    Piece,
}

/// What a kick sent sliding.
#[derive(Clone, Debug)]
enum Sliding {
    /// The falling piece with this serial.
    Piece(u64),
    /// These settled groups.
    Groups(Vec<u32>),
}

/// A piece sent sliding by a kick.
#[derive(Clone, Debug)]
struct Slide {
    what: Sliding,
    dx: i32,
    columns_left: u32,
    counter: u32,
}

/// A full game: board, falling pieces, upcoming pieces, scoring and timing.
/// Knows nothing about rendering; call [`Game::tick`] at [`TICKS_PER_SECOND`].
#[derive(Clone, Debug)]
pub struct Game {
    rules: Rules,
    board: Board,
    /// The pieces in play, in the order they came in.
    falling: Vec<Falling>,
    upcoming: VecDeque<PieceKind>,
    bag: Bag,
    phase: Phase,
    /// Ticks the fall clock has counted this game. It beats whenever this
    /// reaches a multiple of [`Game::gravity_interval`].
    fall_clock: u64,
    /// Cells falling pieces may not slide or turn into (they can still fall onto them).
    obstacles: Vec<(i32, i32)>,
    stats: Stats,
    best_score: u64,
    game_number: u32,
    /// The serial of the newest piece.
    piece_serial: u64,
    /// Increases whenever settled blocks change.
    revision: u64,
    slide: Option<Slide>,
    /// Ticks left before steering actions count again.
    lull_ticks: u32,
}

/// The lowest row a piece covers.
fn bottom(piece: &Piece) -> i32 {
    piece.cells().iter().map(|c| c.1).min().unwrap_or(0)
}

impl Game {
    pub fn new(seed: u64) -> Self {
        Self::with_rules(seed, Rules::default())
    }

    pub fn with_rules(seed: u64, rules: Rules) -> Self {
        let mut game = Game {
            rules,
            board: Board::new(),
            falling: Vec::new(),
            upcoming: VecDeque::with_capacity(PREVIEW_COUNT + 1),
            bag: Bag::new(seed),
            phase: Phase::Falling,
            fall_clock: 0,
            obstacles: Vec::new(),
            stats: Stats::default(),
            best_score: 0,
            game_number: 0,
            piece_serial: 0,
            revision: 0,
            slide: None,
            lull_ticks: 0,
        };
        game.restart();
        game
    }

    /// Starts a new game. The best score and the piece sequence carry on.
    pub fn restart(&mut self) {
        self.best_score = self.best_score.max(self.stats.score);
        self.board = Board::new();
        self.falling.clear();
        self.phase = Phase::Falling;
        self.fall_clock = 0;
        self.revision += 1;
        self.slide = None;
        self.lull_ticks = 0;
        self.stats = Stats {
            level: 1,
            ..Stats::default()
        };
        self.game_number += 1;
        self.upcoming.clear();
        while self.upcoming.len() < PREVIEW_COUNT {
            self.upcoming.push_back(self.bag.next_piece());
        }
        self.try_spawn();
    }

    pub fn board(&self) -> &Board {
        &self.board
    }

    /// The pieces in play, in the order they came in.
    pub fn falling(&self) -> &[Falling] {
        &self.falling
    }

    /// The piece that has been falling longest, if any: with one piece at a
    /// time, the only one.
    pub fn current(&self) -> Option<Piece> {
        self.falling.first().map(|falling| falling.piece)
    }

    /// Where the piece that has been falling longest would land if dropped now.
    pub fn ghost(&self) -> Option<Piece> {
        self.current().map(|piece| self.board.drop_position(piece))
    }

    /// The next pieces, soonest first.
    pub fn upcoming(&self) -> impl Iterator<Item = PieceKind> + '_ {
        self.upcoming.iter().copied()
    }

    pub fn phase(&self) -> &Phase {
        &self.phase
    }

    pub fn stats(&self) -> &Stats {
        &self.stats
    }

    pub fn best_score(&self) -> u64 {
        self.best_score.max(self.stats.score)
    }

    /// 1 for the first game since start-up, then counting.
    pub fn game_number(&self) -> u32 {
        self.game_number
    }

    /// The serial of the newest piece: goes up by one each time a piece appears.
    pub fn piece_serial(&self) -> u64 {
        self.piece_serial
    }

    /// Goes up whenever the settled blocks change, or something other than
    /// an action shoves a falling piece: a cue to plan again.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// True if `(x, y)` holds a settled block or part of a falling piece.
    pub fn solid_at(&self, x: i32, y: i32) -> bool {
        self.board.block(x, y).is_some() || self.falling_at(x, y).is_some()
    }

    /// The serial of the falling piece covering `(x, y)`, if any.
    pub fn falling_at(&self, x: i32, y: i32) -> Option<u64> {
        self.falling
            .iter()
            .find(|falling| falling.piece.cells().contains(&(x, y)))
            .map(|falling| falling.serial)
    }

    fn index_of(&self, serial: u64) -> Option<usize> {
        self.falling.iter().position(|falling| falling.serial == serial)
    }

    /// Cells of every falling piece.
    fn falling_cells(&self) -> Vec<(i32, i32)> {
        self.falling.iter().flat_map(|falling| falling.piece.cells()).collect()
    }

    /// True if `piece` overlaps a falling piece, leaving out the one with serial `except`.
    fn hits_falling(&self, piece: &Piece, except: Option<u64>) -> bool {
        let cells = piece.cells();
        self.falling
            .iter()
            .filter(|falling| Some(falling.serial) != except)
            .any(|falling| falling.piece.cells().iter().any(|cell| cells.contains(cell)))
    }

    /// Serials of the falling pieces covering any of `cells`.
    fn pieces_among(&self, cells: &[(i32, i32)]) -> Vec<u64> {
        let mut serials: Vec<u64> = cells
            .iter()
            .filter_map(|&(x, y)| self.falling_at(x, y))
            .collect();
        serials.sort_unstable();
        serials.dedup();
        serials
    }

    /// Sets the cells falling pieces may not slide or turn into.
    pub fn set_obstacles(&mut self, cells: Vec<(i32, i32)>) {
        self.obstacles = cells;
    }

    /// Ticks between beats of the fall clock, on which the pieces in play
    /// drop a row.
    pub fn gravity_interval(&self) -> u32 {
        if let Some(ticks) = self.rules.fall_ticks {
            return ticks.max(1);
        }
        let level = self.stats.level.saturating_sub(1) as i32;
        (48.0 * 0.8f32.powi(level)).round().max(1.0) as u32
    }

    /// Ticks between the drops of settled blocks that have lost their footing.
    fn loose_interval(&self) -> u32 {
        self.rules.fall_ticks.map_or(LOOSE_FALL_TICKS, |ticks| ticks.max(1))
    }

    /// Resets the fall clock: `Some(ticks)` between beats, or `None` to go
    /// with the level. Takes effect from the next tick; the next beat comes
    /// when the clock's count reaches a multiple of the new interval.
    pub fn set_fall_ticks(&mut self, ticks: Option<u32>) {
        self.rules.fall_ticks = ticks;
    }

    /// Pushes whatever occupies `cells` one column in direction `dx` (±1), if
    /// there is room: either one falling piece, or the settled pieces there.
    /// Returns whether anything moved.
    pub fn shove(&mut self, cells: &[(i32, i32)], dx: i32) -> bool {
        if self.phase != Phase::Falling || cells.is_empty() {
            return false;
        }
        if cells.iter().any(|&(x, y)| !self.solid_at(x, y)) {
            return false;
        }
        let hits_settled = cells.iter().any(|&(x, y)| self.board.block(x, y).is_some());
        match self.pieces_among(cells)[..] {
            [] => {
                let ids = self.group_ids(cells);
                self.shove_groups(&ids, dx)
            }
            [serial] if !hits_settled => self.shift_falling(serial, dx),
            _ => false,
        }
    }

    /// Kicks whatever occupies `cells` in direction `dx` (±1). It moves a
    /// column at once and keeps sliding a column every `KICK_SLIDE_TICKS`,
    /// for up to `columns` columns or until it hits something. A kick that
    /// connects starts a lull. Returns whether the kick connected with
    /// something that can move.
    pub fn kick(&mut self, cells: &[(i32, i32)], dx: i32, columns: u32) -> bool {
        let pieces = self.pieces_among(cells);
        let ids = self.group_ids(cells);
        let moved = self.shove(cells, dx);
        let connected = moved || (!pieces.is_empty() && self.phase == Phase::Falling);
        if connected {
            self.start_lull();
        }
        if moved && columns > 1 {
            let what = match pieces.first() {
                Some(&serial) => Sliding::Piece(serial),
                None => Sliding::Groups(ids),
            };
            self.slide = Some(Slide {
                what,
                dx,
                columns_left: columns - 1,
                counter: 0,
            });
        }
        connected
    }

    /// Turns the falling piece `serial` a quarter turn, clockwise or not,
    /// whoever is steering it, if it has room, and starts a lull. Returns
    /// whether it turned.
    pub fn force_turn(&mut self, serial: u64, clockwise: bool) -> bool {
        if self.phase != Phase::Falling {
            return false;
        }
        let Some(index) = self.index_of(serial) else {
            return false;
        };
        let piece = self.falling[index].piece;
        let turned = self.turned(serial, piece, if clockwise { 1 } else { 3 });
        if turned == piece {
            return false;
        }
        self.falling[index].piece = turned;
        self.start_lull();
        true
    }

    /// Ticks left in the lull after a kick or forced turn; while it lasts,
    /// steering actions passed to [`Game::tick`] are ignored.
    pub fn lull_ticks(&self) -> u32 {
        self.lull_ticks
    }

    fn start_lull(&mut self) {
        self.lull_ticks = LULL_TICKS;
        // Whoever steers should look again once the lull is over.
        self.revision += 1;
    }

    fn group_ids(&self, cells: &[(i32, i32)]) -> Vec<u32> {
        let mut ids: Vec<u32> = cells
            .iter()
            .filter_map(|&(x, y)| self.board.block(x, y))
            .map(|block| block.id)
            .collect();
        ids.sort_unstable();
        ids.dedup();
        ids
    }

    /// Moves a falling piece one column, if it fits.
    fn shift_falling(&mut self, serial: u64, dx: i32) -> bool {
        let Some(index) = self.index_of(serial) else {
            return false;
        };
        let moved = self.falling[index].piece.moved(dx, 0);
        if !self.fits_falling(serial, &moved) {
            return false;
        }
        self.falling[index].piece = moved;
        self.revision += 1;
        true
    }

    /// Moves settled groups one column, if they all fit.
    fn shove_groups(&mut self, ids: &[u32], dx: i32) -> bool {
        let falling = self.falling_cells();
        let obstacles = &self.obstacles;
        let moved = self.board.move_groups(ids, dx, 0, |x, y| {
            obstacles.contains(&(x, y)) || falling.contains(&(x, y))
        });
        if moved {
            self.revision += 1;
            self.check_rows();
        }
        moved
    }

    /// Advances the game by one tick, first applying `moves` to the falling
    /// pieces they name, one per piece.
    pub fn tick(&mut self, moves: &[Move]) {
        let steering = self.lull_ticks == 0;
        self.lull_ticks = self.lull_ticks.saturating_sub(1);
        match &mut self.phase {
            Phase::Falling => {
                self.fall_clock += 1;
                let beat = |interval: u32| self.fall_clock % u64::from(interval) == 0;
                let (pieces_drop, loose_drop) =
                    (beat(self.gravity_interval()), beat(self.loose_interval()));
                self.advance_slide();
                self.tick_falling(if steering { moves } else { &[] }, pieces_drop);
                if loose_drop && self.phase == Phase::Falling {
                    self.drop_loose_blocks();
                }
                if self.phase == Phase::Falling {
                    self.bring_in_next();
                }
            }
            Phase::Clearing { ticks_left, .. } => {
                *ticks_left = ticks_left.saturating_sub(1);
                if *ticks_left == 0 {
                    self.finish_clear();
                }
            }
            Phase::GameOver { ticks_left } => {
                *ticks_left = ticks_left.saturating_sub(1);
                if *ticks_left == 0 {
                    self.restart();
                }
            }
        }
    }

    /// Serials of the falling pieces, lowest first.
    fn lowest_first(&self) -> Vec<u64> {
        let mut order: Vec<(i32, u64)> = self
            .falling
            .iter()
            .map(|falling| (bottom(&falling.piece), falling.serial))
            .collect();
        order.sort_unstable();
        order.into_iter().map(|(_, serial)| serial).collect()
    }

    /// Steers every falling piece and, on a beat, drops them all a row, the
    /// lowest first so the ones above can follow them down.
    fn tick_falling(&mut self, moves: &[Move], beat: bool) {
        for serial in self.lowest_first() {
            // A piece that just completed rows stops everything until they clear.
            if self.phase != Phase::Falling {
                return;
            }
            let action = moves
                .iter()
                .find(|m| m.serial == serial)
                .map(|m| m.action);
            self.tick_piece(serial, action, beat);
        }
    }

    fn tick_piece(&mut self, serial: u64, action: Option<Action>, beat: bool) {
        let Some(index) = self.index_of(serial) else {
            return;
        };
        let mut piece = self.falling[index].piece;

        if let Some(action) = action {
            match action {
                Action::Left => piece = self.shifted(serial, piece, -1),
                Action::Right => piece = self.shifted(serial, piece, 1),
                Action::RotateCw => piece = self.turned(serial, piece, 1),
                Action::RotateCcw => piece = self.turned(serial, piece, 3),
                Action::SoftDrop => match self.below(serial, &piece) {
                    Below::Nothing => {
                        piece = piece.moved(0, -1);
                        self.stats.score += 1;
                    }
                    Below::Ground => {
                        self.lock(serial, piece);
                        return;
                    }
                    Below::Piece => {}
                },
                Action::HardDrop => {
                    let start = piece.y;
                    while self.below(serial, &piece) == Below::Nothing {
                        piece = piece.moved(0, -1);
                    }
                    self.stats.score += 2 * (start - piece.y) as u64;
                    if self.below(serial, &piece) == Below::Ground {
                        self.lock(serial, piece);
                        return;
                    }
                }
            }
            self.falling[index].piece = piece;
        }

        if !beat {
            return;
        }
        match self.below(serial, &piece) {
            Below::Nothing => self.falling[index].piece = piece.moved(0, -1),
            Below::Ground => self.lock(serial, piece),
            // Held up by a piece that could not fall either: try again next beat.
            Below::Piece => {}
        }
    }

    fn below(&self, serial: u64, piece: &Piece) -> Below {
        let lower = piece.moved(0, -1);
        if !self.board.fits(&lower) {
            Below::Ground
        } else if self.hits_falling(&lower, Some(serial)) {
            Below::Piece
        } else {
            Below::Nothing
        }
    }

    /// Carries a kicked piece on another column, now and then.
    fn advance_slide(&mut self) {
        let Some(slide) = &mut self.slide else {
            return;
        };
        slide.counter += 1;
        if slide.counter < KICK_SLIDE_TICKS {
            return;
        }
        slide.counter = 0;
        slide.columns_left -= 1;
        let (what, dx) = (slide.what.clone(), slide.dx);
        let more = slide.columns_left > 0;
        let moved = match what {
            Sliding::Piece(serial) => self.shift_falling(serial, dx),
            Sliding::Groups(ids) => self.shove_groups(&ids, dx),
        };
        if !moved || !more {
            self.slide = None;
        }
    }

    /// A falling piece may not slide or turn into settled blocks, other
    /// falling pieces or obstacles.
    fn fits_falling(&self, serial: u64, piece: &Piece) -> bool {
        self.board.fits(piece)
            && !self.hits_falling(piece, Some(serial))
            && !piece.cells().iter().any(|c| self.obstacles.contains(c))
    }

    fn shifted(&self, serial: u64, piece: Piece, dx: i32) -> Piece {
        let moved = piece.moved(dx, 0);
        if self.fits_falling(serial, &moved) {
            moved
        } else {
            piece
        }
    }

    fn turned(&self, serial: u64, piece: Piece, quarter_turns: u8) -> Piece {
        let turned = piece.rotated(quarter_turns);
        ROTATION_KICKS
            .iter()
            .map(|&dx| turned.moved(dx, 0))
            .find(|candidate| self.fits_falling(serial, candidate))
            .unwrap_or(piece)
    }

    fn lock(&mut self, serial: u64, piece: Piece) {
        self.board.place(&piece, serial as u32);
        self.falling.retain(|falling| falling.serial != serial);
        self.stats.pieces += 1;
        self.revision += 1;
        self.check_rows();
    }

    /// Lowers every settled piece that has nothing under it by one row.
    fn drop_loose_blocks(&mut self) {
        let props = self.falling_cells();
        let loose = self.board.loose_groups(&props);
        if loose.is_empty() {
            return;
        }
        // Loose groups only ever rest on other loose groups, so they all fit one row down.
        self.board.move_groups(&loose, 0, -1, |x, y| props.contains(&(x, y)));
        self.revision += 1;
        self.check_rows();
    }

    /// Starts clearing any complete rows.
    fn check_rows(&mut self) {
        let rows = self.board.full_rows();
        if rows.is_empty() {
            return;
        }
        let cleared = rows.len().min(4);
        self.stats.clears[cleared - 1] += 1;
        self.stats.score += LINE_POINTS[cleared] * u64::from(self.stats.level);
        self.stats.lines += rows.len() as u32;
        self.stats.level = 1 + self.stats.lines / LINES_PER_LEVEL;
        self.phase = Phase::Clearing {
            rows,
            ticks_left: CLEAR_TICKS,
        };
    }

    fn finish_clear(&mut self) {
        self.board.clear_full_rows();
        self.revision += 1;
        self.phase = Phase::Falling;
        // A piece still falling can end up inside blocks that dropped from
        // above it: lift it clear, the lowest piece first.
        for serial in self.lowest_first() {
            let Some(index) = self.index_of(serial) else {
                continue;
            };
            let mut piece = self.falling[index].piece;
            while (!self.board.fits(&piece) || self.hits_falling(&piece, Some(serial)))
                && piece.y < 2 * BOARD_HEIGHT as i32
            {
                piece = piece.moved(0, 1);
            }
            self.falling[index].piece = piece;
        }
        self.bring_in_next();
    }

    /// Brings in the next piece once it is due.
    fn bring_in_next(&mut self) {
        if self.next_due() {
            self.try_spawn();
        }
    }

    /// True once the next piece is due: when the newest piece has landed,
    /// or (if the rules let pieces overlap) has fallen far enough.
    fn next_due(&self) -> bool {
        match self.falling.last() {
            Some(newest) if newest.serial == self.piece_serial => self
                .rules
                .next_piece_at
                .is_some_and(|share| self.share_fallen(newest) >= share),
            // The newest piece has landed.
            _ => true,
        }
    }

    /// True while the next piece is due but settled blocks fill its usual
    /// entry, at the top in the middle, so it is waiting for room. Only
    /// happens when the rules wait rather than restart on a full pit;
    /// [`Game::enter_at`] can bring it in somewhere else along the top.
    pub fn entry_blocked(&self) -> bool {
        self.phase == Phase::Falling
            && self.next_due()
            && self
                .upcoming
                .front()
                .is_some_and(|&kind| !self.board.fits(&Piece::spawn(kind)))
    }

    /// True if `piece` has room to come in where it is: clear of settled
    /// blocks, falling pieces and obstacles.
    pub fn can_enter(&self, piece: &Piece) -> bool {
        self.board.fits(piece)
            && !self.hits_falling(piece, None)
            && !piece.cells().iter().any(|c| self.obstacles.contains(c))
    }

    /// While [`Game::entry_blocked`], brings the next piece in at `piece`
    /// instead of at its usual entry. `piece` must be the next kind, turned
    /// any way and at any column, but at the usual entry's height, and have
    /// room there. Returns whether it came in.
    pub fn enter_at(&mut self, piece: Piece) -> bool {
        let Some(&kind) = self.upcoming.front() else {
            return false;
        };
        let ok = self.entry_blocked()
            && piece.kind == kind
            && piece.y == Piece::spawn(kind).y
            && self.can_enter(&piece);
        if ok {
            self.bring_in(piece);
        }
        ok
    }

    /// How far a falling piece has come, from where it came in (0) to where
    /// it would land if dropped straight down now (1).
    fn share_fallen(&self, falling: &Falling) -> f32 {
        let landing = self.board.drop_position(falling.piece).y;
        let way = falling.entry_y - landing;
        if way <= 0 {
            return 1.0;
        }
        (falling.entry_y - falling.piece.y) as f32 / way as f32
    }

    /// Brings in the next piece if there is room for it.
    fn try_spawn(&mut self) {
        let kind = *self
            .upcoming
            .front()
            .expect("the preview queue is never empty");
        let piece = Piece::spawn(kind);
        if !self.board.fits(&piece) {
            if self.rules.restart_on_top_out {
                self.phase = Phase::GameOver {
                    ticks_left: GAME_OVER_TICKS,
                };
            }
            // Otherwise wait; the next tick tries again.
            return;
        }
        if self.hits_falling(&piece, None) {
            // Wait for the pieces in the way to fall clear.
            return;
        }
        self.bring_in(piece);
    }

    /// Puts `piece`, the next one, in play and moves the queue on.
    fn bring_in(&mut self, piece: Piece) {
        self.upcoming.pop_front();
        self.upcoming.push_back(self.bag.next_piece());
        self.piece_serial += 1;
        self.falling.push(Falling {
            piece,
            serial: self.piece_serial,
            entry_y: piece.y,
        });
    }

    #[cfg(test)]
    pub(crate) fn clear_falling_for_tests(&mut self) {
        self.falling.clear();
    }

    #[cfg(test)]
    pub(crate) fn board_mut_for_tests(&mut self) -> &mut Board {
        &mut self.board
    }

    /// Ticks, with `action` (if any) for the piece that has been falling longest.
    #[cfg(test)]
    pub(crate) fn tick_oldest(&mut self, action: Option<Action>) {
        let moves: Vec<Move> = action
            .zip(self.falling.first())
            .map(|(action, falling)| Move {
                serial: falling.serial,
                action,
            })
            .into_iter()
            .collect();
        self.tick(&moves);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hard_drop_locks_and_spawns_the_next_piece() {
        let mut game = Game::new(1);
        let landing = game.ghost().unwrap();
        let next = game.upcoming().next().unwrap();
        game.tick_oldest(Some(Action::HardDrop));
        assert_eq!(game.stats().pieces, 1);
        assert_eq!(game.current().unwrap().kind, next);
        for (x, y) in landing.cells() {
            assert_eq!(game.board().get(x, y), Some(landing.kind));
        }
    }

    #[test]
    fn gravity_pulls_the_piece_down() {
        let mut game = Game::new(1);
        let start = game.current().unwrap().y;
        for _ in 0..game.gravity_interval() {
            game.tick(&[]);
        }
        assert_eq!(game.current().unwrap().y, start - 1);
    }

    #[test]
    fn dropping_without_steering_tops_out_and_restarts() {
        let mut game = Game::new(7);
        let mut ticks = 0;
        while !matches!(game.phase(), Phase::GameOver { .. }) {
            game.tick_oldest(Some(Action::HardDrop));
            ticks += 1;
            assert!(ticks < 1000, "never topped out");
        }
        for _ in 0..GAME_OVER_TICKS {
            game.tick(&[]);
        }
        assert_eq!(game.game_number(), 2);
        assert_eq!(game.stats().pieces, 0);
        assert!(game.current().is_some());
    }

    #[test]
    fn without_restart_a_full_pit_just_waits() {
        let mut game = Game::with_rules(
            7,
            Rules {
                restart_on_top_out: false,
                ..Rules::default()
            },
        );
        for _ in 0..2000 {
            game.tick_oldest(Some(Action::HardDrop));
        }
        assert_eq!(game.game_number(), 1);
        assert!(game.current().is_none());
    }

    /// A game that waits for room, with nothing in play and a tower of
    /// settled blocks up to the top over columns `columns`.
    fn game_with_tower(columns: std::ops::Range<i32>) -> Game {
        let mut game = Game::with_rules(
            7,
            Rules {
                restart_on_top_out: false,
                ..Rules::default()
            },
        );
        game.falling.clear();
        for x in columns {
            for y in 0..BOARD_HEIGHT as i32 {
                game.board.set(x, y, Some(crate::board::Block { kind: PieceKind::O, id: 1 }));
            }
        }
        game
    }

    #[test]
    fn a_blocked_entry_lets_the_next_piece_come_in_elsewhere_along_the_top() {
        let middle = crate::BOARD_WIDTH as i32 / 2;
        let mut game = game_with_tower(middle - 4..middle + 4);
        assert!(game.entry_blocked());
        game.tick(&[]);
        assert!(game.falling().is_empty(), "waits at the usual entry");

        let kind = game.upcoming().next().unwrap();
        let usual = Piece::spawn(kind);
        let elsewhere = Piece { x: 0, ..usual };
        assert!(!game.enter_at(usual), "no room there");
        assert!(!game.enter_at(elsewhere.moved(0, -5)), "only at the top");
        let other_kind = PieceKind::ALL.into_iter().find(|&k| k != kind).unwrap();
        assert!(!game.enter_at(Piece { kind: other_kind, ..elsewhere }), "only the next piece");
        game.set_obstacles(elsewhere.cells().to_vec());
        assert!(!game.enter_at(elsewhere), "not into an obstacle");
        game.set_obstacles(Vec::new());

        assert!(game.enter_at(elsewhere));
        assert_eq!(game.current(), Some(elsewhere));
        assert!(!game.entry_blocked(), "not due again until it lands");
        let after = Piece::spawn(game.upcoming().next().unwrap());
        assert!(!game.enter_at(Piece { x: 0, ..after }));
    }

    #[test]
    fn an_open_entry_is_not_blocked() {
        let mut game = Game::with_rules(
            7,
            Rules {
                restart_on_top_out: false,
                ..Rules::default()
            },
        );
        game.falling.clear();
        assert!(!game.entry_blocked());
        let piece = Piece { x: 0, ..Piece::spawn(game.upcoming().next().unwrap()) };
        assert!(!game.enter_at(piece), "the usual entry is open: no need");
    }

    #[test]
    fn one_at_a_time_the_next_piece_waits_for_the_landing() {
        let mut game = Game::with_rules(
            3,
            Rules {
                fall_ticks: Some(1),
                ..Rules::default()
            },
        );
        for _ in 0..600 {
            game.tick(&[]);
            assert!(game.falling().len() <= 1);
        }
        assert!(game.stats().pieces > 3);
    }

    fn overlapping_rules() -> Rules {
        Rules {
            restart_on_top_out: false,
            fall_ticks: Some(2),
            next_piece_at: Some(0.5),
        }
    }

    #[test]
    fn the_next_piece_comes_in_when_the_last_is_halfway_down() {
        let mut game = Game::with_rules(3, overlapping_rules());
        let first = game.falling()[0];
        let landing = game.board().drop_position(first.piece).y;
        let halfway = (first.piece.y + landing) as f32 / 2.0;
        while game.falling().len() < 2 {
            assert!(game.current().unwrap().y as f32 >= halfway, "not in yet at halfway");
            game.tick(&[]);
        }
        assert!(game.current().unwrap().y as f32 <= halfway);
        let second = game.falling()[1];
        assert_eq!(second.serial, first.serial + 1);
        assert_eq!(second.piece, Piece::spawn(second.piece.kind));
    }

    #[test]
    fn each_falling_piece_takes_its_own_move() {
        let mut game = Game::with_rules(3, overlapping_rules());
        while game.falling().len() < 2 {
            game.tick(&[]);
        }
        let [a, b] = [game.falling()[0], game.falling()[1]];
        game.tick(&[
            Move {
                serial: a.serial,
                action: Action::Left,
            },
            Move {
                serial: b.serial,
                action: Action::Right,
            },
        ]);
        assert_eq!(game.falling()[0].piece.x, a.piece.x - 1);
        assert_eq!(game.falling()[1].piece.x, b.piece.x + 1);
    }

    /// An O piece in play at `(x, y)`.
    fn falling_o(serial: u64, x: i32, y: i32) -> Falling {
        Falling {
            piece: Piece {
                kind: PieceKind::O,
                rotation: 0,
                x,
                y,
            },
            serial,
            entry_y: y,
        }
    }

    #[test]
    fn pieces_in_play_drop_together_on_the_beat() {
        // Two ticks to a beat.
        let mut game = Game::with_rules(3, overlapping_rules());
        game.falling = vec![falling_o(1, 2, 30), falling_o(2, 10, 40)];
        game.piece_serial = 2;
        let heights = |game: &Game| game.falling().iter().map(|f| f.piece.y).collect::<Vec<_>>();
        // A soft drop between beats moves only the piece it is for...
        game.tick(&[Move {
            serial: 1,
            action: Action::SoftDrop,
        }]);
        assert_eq!(heights(&game), [29, 40]);
        // ...and on the beat they all drop.
        game.tick(&[]);
        assert_eq!(heights(&game), [28, 39]);
        game.tick(&[]);
        assert_eq!(heights(&game), [28, 39]);
        game.tick(&[]);
        assert_eq!(heights(&game), [27, 38]);
    }

    #[test]
    fn the_fall_clock_can_be_reset_mid_game() {
        let mut game = Game::new(1);
        assert_eq!(game.gravity_interval(), 48);
        game.set_fall_ticks(Some(3));
        assert_eq!(game.gravity_interval(), 3);
        let start = game.current().unwrap().y;
        for _ in 0..9 {
            game.tick(&[]);
        }
        assert_eq!(game.current().unwrap().y, start - 3);
        game.set_fall_ticks(None);
        assert_eq!(game.gravity_interval(), 48);
    }

    #[test]
    fn a_piece_falling_onto_another_falling_piece_waits_rather_than_locks() {
        let mut game = Game::with_rules(3, overlapping_rules());
        // Two Os one on top of the other; the upper one is pushed down onto the lower.
        game.falling = vec![falling_o(1, 4, 5), falling_o(2, 4, 7)];
        game.piece_serial = 2;
        game.tick(&[Move {
            serial: 2,
            action: Action::SoftDrop,
        }]);
        assert_eq!(game.falling().len(), 2);
        assert_eq!(game.falling()[1].piece.y, 7, "held up");
        assert_eq!(game.board().blocks().count(), 0, "nothing locked");
        // On the beats both come down together, and land one on the other at once.
        while game.stats().pieces == 0 {
            game.tick(&[]);
        }
        assert_eq!(game.stats().pieces, 2);
        assert_eq!(game.board().get(4, 0), Some(PieceKind::O));
        assert_eq!(game.board().get(4, 3), Some(PieceKind::O));
        assert_eq!(game.board().blocks().count(), 8);
    }

    #[test]
    fn falling_pieces_cannot_slide_into_each_other() {
        let mut game = Game::with_rules(3, overlapping_rules());
        game.falling = vec![falling_o(1, 4, 20), falling_o(2, 6, 20)];
        game.piece_serial = 2;
        game.tick(&[Move {
            serial: 1,
            action: Action::Right,
        }]);
        assert_eq!(game.falling()[0].piece.x, 4);
        // A shove that catches both at once moves neither.
        assert!(!game.shove(&[(5, 20), (6, 20)], 1));
        assert!(game.shove(&[(7, 20)], 1));
        assert_eq!(game.falling()[1].piece.x, 7);
    }

    #[test]
    fn shoved_piece_slides_off_and_falls() {
        let mut game = Game::new(3);
        game.falling.clear(); // keep the falling piece out of the way
        let id = 99;
        let block = |kind| Some(crate::board::Block { kind, id });
        // An O resting on a two-wide ledge at columns 0 and 1.
        for x in [0, 1] {
            game.board.set(x, 0, Some(crate::board::Block { kind: PieceKind::I, id: 1 }));
        }
        for (x, y) in [(0, 1), (1, 1), (0, 2), (1, 2)] {
            game.board.set(x, y, block(PieceKind::O));
        }
        // Pushed from the left: one column over, it still rests on the ledge by one cell.
        assert!(game.shove(&[(0, 1), (0, 2)], 1));
        assert_eq!(game.board.get(2, 1), Some(PieceKind::O));
        assert!(game.board.loose_groups(&[]).is_empty());
        // Another push takes it off the ledge, and it falls.
        assert!(game.shove(&[(1, 1), (1, 2)], 1));
        game.drop_loose_blocks();
        assert_eq!(game.board.get(2, 0), Some(PieceKind::O));
        assert_eq!(game.board.get(2, 2), None);
    }

    #[test]
    fn a_kicked_piece_slides_to_the_wall_and_steering_waits_out_the_lull() {
        let mut game = Game::new(5);
        let piece = game.current().unwrap();
        assert!(game.kick(&piece.cells(), -1, crate::BOARD_WIDTH as u32));
        assert_eq!(game.lull_ticks(), LULL_TICKS);
        for _ in 0..LULL_TICKS {
            game.tick_oldest(Some(Action::Right));
        }
        let kicked = game.current().unwrap();
        assert_eq!(kicked.cells().iter().map(|c| c.0).min(), Some(0));
        assert_eq!(game.lull_ticks(), 0);
        game.tick_oldest(Some(Action::Right));
        assert_eq!(game.current().unwrap().x, kicked.x + 1, "steering again");
    }

    #[test]
    fn a_kicked_settled_piece_slides_until_it_hits_something() {
        let mut game = Game::new(5);
        game.falling.clear();
        let block = |id| Some(crate::board::Block { kind: PieceKind::O, id });
        for (x, y) in [(5, 0), (6, 0), (5, 1), (6, 1)] {
            game.board.set(x, y, block(100));
        }
        game.board.set(12, 0, block(101));
        assert!(game.kick(&[(5, 0), (5, 1)], 1, crate::BOARD_WIDTH as u32));
        for _ in 0..crate::BOARD_WIDTH as u32 * KICK_SLIDE_TICKS {
            game.tick(&[]);
        }
        assert_eq!(game.board.get(10, 0), Some(PieceKind::O));
        assert_eq!(game.board.get(11, 1), Some(PieceKind::O));
        assert_eq!(game.board.get(9, 0), None);
    }

    #[test]
    fn a_forced_turn_turns_the_piece_and_marks_a_change() {
        let mut game = Game::new(5);
        let falling = game.falling()[0];
        let revision = game.revision();
        assert!(game.force_turn(falling.serial, false));
        assert_eq!(game.current().unwrap().rotation, (falling.piece.rotation + 3) % 4);
        assert!(game.revision() > revision);
        assert_eq!(game.lull_ticks(), LULL_TICKS);
    }

    #[test]
    fn obstacles_block_sliding_but_not_falling() {
        let mut game = Game::new(5);
        let piece = game.current().unwrap();
        let right_of_piece: Vec<_> = piece.cells().iter().map(|&(x, y)| (x + 1, y)).collect();
        game.set_obstacles(right_of_piece);
        game.tick_oldest(Some(Action::Right));
        assert_eq!(game.current().unwrap().x, piece.x);
        game.tick_oldest(Some(Action::SoftDrop));
        assert_eq!(game.current().unwrap().y, piece.y - 1);
    }
}
