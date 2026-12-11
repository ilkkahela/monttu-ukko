//! The player's character: a quick little runner stuck at the bottom of the pit.
//!
//! Positions are in cells: x grows to the right from the pit's left wall,
//! y grows up from the pit floor. The pit is [`BOARD_WIDTH`] cells wide and
//! [`PIT_DEPTH`] deep, dug into flat ground; above the ground is open sky,
//! where pieces enter.
//!
//! He moves like a classic speed-running platformer hero: he builds up speed
//! rather than starting at full tilt, skids when turning around, runs much
//! faster with the run button held, and jumps higher the faster he is going
//! and the longer the jump button is held.

use crate::board::BOARD_WIDTH;
use crate::game::{Game, TICKS_PER_SECOND};

/// Depth of the pit, in rows. The ground beside it is this high.
pub const PIT_DEPTH: i32 = 30;

pub const DUDE_WIDTH: f32 = 0.8;
pub const DUDE_HEIGHT: f32 = 1.5;
const HALF_WIDTH: f32 = DUDE_WIDTH / 2.0;

// Speeds are in cells per second, rates in cells per second squared.
pub const WALK_SPEED: f32 = 28.0;
pub const RUN_SPEED: f32 = 50.0;
/// Pulling away is quick; the last stretch up to top speed takes longer.
/// Acceleration slides from `LAUNCH_ACCEL` at a standstill down to
/// `TOP_END_ACCEL` at top speed.
const LAUNCH_ACCEL: f32 = 200.0;
const TOP_END_ACCEL: f32 = 60.0;
/// Braking while pressing the other way on the ground: a skid.
const SKID_DECEL: f32 = 300.0;
/// Slowing down on the ground with nothing pressed, or after letting go of run.
const COAST_DECEL: f32 = 136.0;
const AIR_ACCEL: f32 = 120.0;
const AIR_TURN: f32 = 180.0;

/// Upward speed of a jump from standing, and the extra at full run.
const JUMP_SPEED: f32 = 34.0;
const RUN_JUMP_BONUS: f32 = 5.0;
/// Gravity is light while rising with the jump button held, and heavy
/// otherwise, so a tap is a hop and a hold is a big floaty jump.
const RISE_GRAVITY: f32 = 76.0;
const FALL_GRAVITY: f32 = 220.0;
const MAX_FALL_SPEED: f32 = 48.0;
/// Longest move in one collision check, in cells; faster moves are split up.
const MAX_STEP: f32 = 0.4;
/// A jump still works this many ticks after running off a ledge.
const COYOTE_TICKS: u32 = 5;
/// A jump pressed this many ticks before landing happens on landing.
const JUMP_BUFFER_TICKS: u32 = 6;

/// How low a block can squash him before it crushes him, in cells. Blocks
/// come down a whole row at a time, so one that stops a row above his feet
/// leaves him a cell of room: enough to crouch in.
const CROUCH_HEIGHT: f32 = 0.9;
/// Top speed while squashed under something.
const CROUCH_SPEED: f32 = 16.0;
/// How fast he straightens up once there's room, in cells per second.
const STAND_RATE: f32 = 10.0;
/// A block that reaches no further than this into his side just nudges him
/// aside, in cells: past his middle by a little. Only a block coming down
/// squarely over the middle of him can crush him.
const SIDESTEP: f32 = HALF_WIDTH + 0.12;
/// Downward speed a block knocks him to when it hits him in mid-air.
const KNOCK_SPEED: f32 = 8.0;

/// Ticks a kick lasts. A new kick can't start until it's over.
const KICK_TICKS: u32 = 14;
/// How far past his side a kick reaches, in cells.
const KICK_REACH: f32 = 2.5;
/// How far above his head a kick still connects, in cells: high enough to
/// catch a piece on its way down before it reaches him.
const KICK_HIGH: f32 = 2.0;
/// A kicked piece slides until it hits something.
const KICK_COLUMNS: u32 = BOARD_WIDTH as u32;
/// Ticks his arm stays raised after forcing the falling piece round.
const FORCE_TICKS: u32 = 12;
/// To turn the falling piece he has to be touching it: no further from it
/// than this, in cells...
const TOUCH_GAP: f32 = 0.25;
/// ...with at least this much of his side, head or feet against it.
const TOUCH_OVERLAP: f32 = 0.3;

/// Ticks of leaning on a piece before it budges one column.
const PUSH_TICKS: u32 = 6;
/// Hitting a piece at least this fast shoves it straight away.
const RAM_SPEED: f32 = 20.0;
const EPS: f32 = 1e-4;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

/// The buttons held down during a tick.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DudeInput {
    pub left: bool,
    pub right: bool,
    pub jump: bool,
    pub run: bool,
    /// Kick the way he's facing.
    pub kick: bool,
    /// Force the falling piece a quarter turn anticlockwise.
    pub turn_left: bool,
    /// Force the falling piece a quarter turn clockwise.
    pub turn_right: bool,
}

#[derive(Clone, Debug)]
pub struct Dude {
    /// Middle of the feet.
    pub pos: Point,
    /// `pos` one tick earlier, for drawing smoothly between ticks.
    pub prev_pos: Point,
    /// Cells per second.
    pub vel: Point,
    /// `DUDE_HEIGHT`, or less while squashed under something.
    pub height: f32,
    pub facing_right: bool,
    pub on_ground: bool,
    /// Braking hard against his own momentum.
    pub skidding: bool,
    /// Strides taken on the ground, for animating the legs. Strides
    /// lengthen with speed, so the legs don't blur at a sprint.
    pub gait: f32,
    push_ticks: u32,
    kick_ticks: u32,
    kick_held: bool,
    force_ticks: u32,
    /// The turn buttons as they were last tick: left, right.
    turns_held: (bool, bool),
    coyote: u32,
    jump_buffer: u32,
    jump_held: bool,
}

/// True if the world is solid at `(x, y)`: the ground around and under the
/// pit, settled blocks, or the falling piece.
pub fn world_solid(game: &Game, x: i32, y: i32) -> bool {
    if y < 0 {
        return true;
    }
    if x < 0 || x >= BOARD_WIDTH as i32 {
        return y < PIT_DEPTH;
    }
    game.solid_at(x, y)
}

impl Dude {
    pub fn new(x: f32, y: f32) -> Self {
        let pos = Point { x, y };
        Dude {
            pos,
            prev_pos: pos,
            vel: Point::default(),
            height: DUDE_HEIGHT,
            facing_right: true,
            on_ground: false,
            skidding: false,
            gait: 0.0,
            push_ticks: 0,
            kick_ticks: 0,
            kick_held: false,
            force_ticks: 0,
            turns_held: (false, false),
            coyote: 0,
            jump_buffer: 0,
            jump_held: false,
        }
    }

    /// Leaning into something, trying to shove it.
    pub fn is_pushing(&self) -> bool {
        self.push_ticks > 0
    }

    /// How far through a kick he is, from 0 to 1, while kicking.
    pub fn kick_progress(&self) -> Option<f32> {
        (self.kick_ticks > 0).then(|| 1.0 - self.kick_ticks as f32 / KICK_TICKS as f32)
    }

    /// Just forced the falling piece round, and still has his arm up.
    pub fn is_forcing(&self) -> bool {
        self.force_ticks > 0
    }

    /// The serial of a falling piece he is close enough against to turn:
    /// beside it, on it or under it, with a good part of one side touching.
    pub fn touched_piece(&self, game: &Game) -> Option<u64> {
        let (left, right) = (self.pos.x - HALF_WIDTH, self.pos.x + HALF_WIDTH);
        let (bottom, top) = (self.pos.y, self.pos.y + self.height);
        let touches = |&(x, y): &(i32, i32)| {
            let (cell_left, cell_bottom) = (x as f32, y as f32);
            let (cell_right, cell_top) = (cell_left + 1.0, cell_bottom + 1.0);
            let gap_x = (cell_left - right).max(left - cell_right);
            let gap_y = (cell_bottom - top).max(bottom - cell_top);
            let overlap_x = right.min(cell_right) - left.max(cell_left);
            let overlap_y = top.min(cell_top) - bottom.max(cell_bottom);
            (gap_x <= TOUCH_GAP && overlap_y >= TOUCH_OVERLAP)
                || (gap_y <= TOUCH_GAP && overlap_x >= TOUCH_OVERLAP)
        };
        game.falling()
            .iter()
            .find(|falling| falling.piece.cells().iter().any(touches))
            .map(|falling| falling.serial)
    }

    /// Squashed down under something, and not yet back up to full height.
    pub fn is_squashed(&self) -> bool {
        self.height < DUDE_HEIGHT
    }

    /// Board cells the body covers, ignoring a `margin` around its edges.
    pub fn cells_covered(&self, margin: f32) -> Vec<(i32, i32)> {
        let (x0, x1) = span(self.pos.x - HALF_WIDTH, self.pos.x + HALF_WIDTH, margin);
        let (y0, y1) = span(self.pos.y, self.pos.y + self.height, margin);
        (y0..=y1)
            .flat_map(|y| (x0..=x1).map(move |x| (x, y)))
            .collect()
    }

    /// Something solid has come down on top of him.
    pub fn is_crushed(&self, game: &Game) -> bool {
        self.cells_covered(0.05)
            .iter()
            .any(|&(x, y)| game.solid_at(x, y))
    }

    /// Gets out of the way of blocks that have come down into him, if he can.
    /// A block that only catches his side nudges him aside; one that comes
    /// down on his head knocks him down if he is in the air, and squashes him
    /// into a crouch if there's room. Whatever he can't dodge,
    /// [`Dude::is_crushed`] then reports.
    pub fn make_room(&mut self, game: &Game) {
        let hit: Vec<(i32, i32)> = self
            .cells_covered(EPS)
            .into_iter()
            .filter(|&(x, y)| game.solid_at(x, y))
            .collect();
        let (Some(left), Some(right), Some(lowest)) = (
            hit.iter().map(|c| c.0).min(),
            hit.iter().map(|c| c.0).max(),
            hit.iter().map(|c| c.1).min(),
        ) else {
            return;
        };

        // Clipped at the side: step out from under, nearest side first.
        let mut sidesteps = [left as f32 - HALF_WIDTH, (right + 1) as f32 + HALF_WIDTH];
        sidesteps.sort_by(|a, b| (a - self.pos.x).abs().total_cmp(&(b - self.pos.x).abs()));
        for x in sidesteps {
            if (x - self.pos.x).abs() <= SIDESTEP && self.fits(game, x, self.pos.y, self.height) {
                self.pos.x = x;
                return;
            }
        }

        // Hit on the head: get down under it.
        let ceiling = lowest as f32;
        if !self.on_ground {
            let drop = self.pos.y - (ceiling - self.height);
            let steps = (drop / MAX_STEP).ceil().max(1.0);
            for _ in 0..steps as u32 {
                if self.move_y(-drop / steps, game) {
                    break;
                }
            }
            if !self.on_ground {
                self.vel.y = self.vel.y.min(-KNOCK_SPEED);
            }
        }
        let room = ceiling - self.pos.y;
        if room < self.height && room >= CROUCH_HEIGHT {
            self.height = room;
            self.vel.y = self.vel.y.min(0.0);
        }
    }

    /// Standing on the ground outside the pit, at least `distance` from its edge.
    pub fn is_out(&self, distance: f32) -> bool {
        self.on_ground
            && self.pos.y >= PIT_DEPTH as f32 - EPS
            && (self.pos.x < -distance || self.pos.x > BOARD_WIDTH as f32 + distance)
    }

    /// Advances one tick: runs, jumps, falls, collides, and shoves what he runs into.
    pub fn step(&mut self, input: DudeInput, game: &mut Game) {
        let dt = 1.0 / TICKS_PER_SECOND as f32;
        self.prev_pos = self.pos;
        self.stand_up(dt, game);

        let dir = i32::from(input.right) - i32::from(input.left);
        // He keeps facing the way he kicks until the kick is over.
        if dir != 0 && self.kick_ticks == 0 {
            self.facing_right = dir > 0;
        }
        self.kick(input, game);
        self.force_turn(input, game);
        self.run(dir, input.run, dt);
        self.jump(input.jump);

        let gravity = if self.vel.y > 0.0 && input.jump {
            RISE_GRAVITY
        } else {
            FALL_GRAVITY
        };
        self.vel.y = (self.vel.y - gravity * dt).max(-MAX_FALL_SPEED);

        // Move in small enough steps that nothing is skipped at full speed.
        let impact = self.vel.x.abs();
        let (dx, dy) = (self.vel.x * dt, self.vel.y * dt);
        let steps = (dx.abs().max(dy.abs()) / MAX_STEP).ceil().max(1.0);
        let mut hit = None;
        let mut landed_or_bumped = false;
        self.on_ground = false;
        for _ in 0..steps as u32 {
            if hit.is_none() {
                hit = self.move_x(dx / steps, game);
            }
            if !landed_or_bumped {
                landed_or_bumped = self.move_y(dy / steps, game);
            }
        }

        match hit {
            Some((cells, side)) if self.on_ground && side == dir => {
                // Ramming at speed shoves at once; otherwise lean on it a moment.
                if self.push_ticks == 0 && impact >= RAM_SPEED {
                    self.push_ticks = PUSH_TICKS;
                } else {
                    self.push_ticks += 1;
                }
                if self.push_ticks >= PUSH_TICKS {
                    self.push_ticks = 1;
                    game.shove(&cells, side);
                }
            }
            _ => self.push_ticks = 0,
        }

        if self.on_ground {
            let moved = (self.pos.x - self.prev_pos.x).abs();
            let stride_length = 1.2 + 0.12 * self.vel.x.abs();
            self.gait += moved / stride_length;
        }
    }

    /// Starts a kick when the kick button goes down. It knocks the nearest
    /// piece within reach on the side he faces, falling or settled, sliding
    /// away from him until it hits something, and buys a lull in which the
    /// autopilot can't steer. Within reach means from his feet to well above
    /// his head, and a couple of cells out.
    fn kick(&mut self, input: DudeInput, game: &mut Game) {
        let pressed = input.kick && !self.kick_held;
        self.kick_held = input.kick;
        self.kick_ticks = self.kick_ticks.saturating_sub(1);
        if !pressed || self.kick_ticks > 0 {
            return;
        }
        let dir = if self.facing_right { 1 } else { -1 };
        self.kick_ticks = KICK_TICKS;

        let side = dir as f32;
        let edge = self.pos.x + side * HALF_WIDTH;
        let nearest = (edge + side * EPS).floor() as i32;
        let farthest = (edge + side * KICK_REACH).floor() as i32;
        let (y0, y1) = span(self.pos.y, self.pos.y + self.height + KICK_HIGH, EPS);
        let mut col = nearest;
        loop {
            let solid: Vec<(i32, i32)> = (y0..=y1)
                .map(|y| (col, y))
                .filter(|&(x, y)| world_solid(game, x, y))
                .collect();
            if !solid.is_empty() {
                // One thing takes the kick; the ground beside the pit just stops it.
                let target = kick_target(game, &solid);
                if !target.is_empty() {
                    game.kick(&target, dir, KICK_COLUMNS);
                }
                return;
            }
            if col == farthest {
                return;
            }
            col += dir;
        }
    }

    /// Forces the falling piece a quarter turn when a turn button goes down,
    /// if he is touching it.
    fn force_turn(&mut self, input: DudeInput, game: &mut Game) {
        let left = input.turn_left && !self.turns_held.0;
        let right = input.turn_right && !self.turns_held.1;
        self.turns_held = (input.turn_left, input.turn_right);
        self.force_ticks = self.force_ticks.saturating_sub(1);
        let clockwise = match (left, right) {
            (true, false) => false,
            (false, true) => true,
            _ => return,
        };
        if let Some(serial) = self.touched_piece(game)
            && game.force_turn(serial, clockwise)
        {
            self.force_ticks = FORCE_TICKS;
        }
    }

    /// True if his body would fit at `(x, y)` standing `height` tall.
    fn fits(&self, game: &Game, x: f32, y: f32, height: f32) -> bool {
        let (x0, x1) = span(x - HALF_WIDTH, x + HALF_WIDTH, EPS);
        let (y0, y1) = span(y, y + height, EPS);
        (y0..=y1).all(|row| (x0..=x1).all(|col| !world_solid(game, col, row)))
    }

    /// Straightens up after a squashing, as far as the room above allows.
    fn stand_up(&mut self, dt: f32, game: &Game) {
        if self.is_squashed() {
            let taller = (self.height + STAND_RATE * dt).min(DUDE_HEIGHT);
            if self.fits(game, self.pos.x, self.pos.y, taller) {
                self.height = taller;
            }
        }
    }

    /// Speeds up, slows down or skids towards the speed the buttons ask for.
    fn run(&mut self, dir: i32, run: bool, dt: f32) {
        let top = if self.is_squashed() {
            CROUCH_SPEED
        } else if run {
            RUN_SPEED
        } else {
            WALK_SPEED
        };
        let target = dir as f32 * top;
        let reversing = dir != 0 && self.vel.x * (dir as f32) < 0.0;
        let speed_share = (self.vel.x.abs() / top).min(1.0);
        let build_up = LAUNCH_ACCEL + (TOP_END_ACCEL - LAUNCH_ACCEL) * speed_share;
        let rate = match (self.on_ground, dir) {
            (true, 0) => COAST_DECEL,
            (false, 0) => 0.0, // momentum carries through the air
            (true, _) if reversing => SKID_DECEL,
            (false, _) if reversing => AIR_TURN,
            (true, _) if self.vel.x.abs() > top => COAST_DECEL,
            (true, _) => build_up,
            (false, _) if self.vel.x.abs() > top => 0.0,
            (false, _) => AIR_ACCEL.min(build_up),
        };
        self.vel.x = approach(self.vel.x, target, rate * dt);
        self.skidding = self.on_ground && reversing && self.vel.x.abs() > 6.0;
    }

    /// Starts a jump if one was pressed. Jumps forgive a slightly early press
    /// and a slightly late one, and go higher the faster he is running.
    fn jump(&mut self, held: bool) {
        if held && !self.jump_held {
            self.jump_buffer = JUMP_BUFFER_TICKS;
        }
        self.jump_held = held;
        if self.on_ground {
            self.coyote = COYOTE_TICKS;
        }
        if self.jump_buffer > 0 && self.coyote > 0 && !self.is_squashed() {
            let speed_share = (self.vel.x.abs() / RUN_SPEED).min(1.0);
            self.vel.y = JUMP_SPEED + RUN_JUMP_BONUS * speed_share;
            self.jump_buffer = 0;
            self.coyote = 0;
            self.on_ground = false;
        }
        self.jump_buffer = self.jump_buffer.saturating_sub(1);
        self.coyote = self.coyote.saturating_sub(1);
    }

    /// Moves sideways, stopping at anything solid. Returns the solid cells hit
    /// and the side (±1) they were on.
    fn move_x(&mut self, dx: f32, game: &Game) -> Option<(Vec<(i32, i32)>, i32)> {
        if dx == 0.0 {
            return None;
        }
        let (y0, y1) = span(self.pos.y, self.pos.y + self.height, EPS);
        let new_x = self.pos.x + dx;
        let (col, side) = if dx > 0.0 {
            ((new_x + HALF_WIDTH - EPS).floor() as i32, 1)
        } else {
            ((new_x - HALF_WIDTH + EPS).floor() as i32, -1)
        };
        let hit: Vec<(i32, i32)> = (y0..=y1)
            .map(|y| (col, y))
            .filter(|&(x, y)| world_solid(game, x, y))
            .collect();
        if hit.is_empty() {
            self.pos.x = new_x;
            return None;
        }
        self.pos.x = if side > 0 {
            col as f32 - HALF_WIDTH
        } else {
            (col + 1) as f32 + HALF_WIDTH
        };
        self.vel.x = 0.0;
        Some((hit, side))
    }

    /// Moves up or down, landing on or bumping into anything solid.
    /// Returns whether something stopped him.
    fn move_y(&mut self, dy: f32, game: &Game) -> bool {
        let (x0, x1) = span(self.pos.x - HALF_WIDTH, self.pos.x + HALF_WIDTH, EPS);
        let new_y = self.pos.y + dy;
        let row = if dy < 0.0 {
            new_y.floor() as i32
        } else {
            (new_y + self.height - EPS).floor() as i32
        };
        let blocked = dy != 0.0 && (x0..=x1).any(|x| world_solid(game, x, row));

        if !blocked {
            self.pos.y = new_y;
        } else if dy < 0.0 {
            self.pos.y = (row + 1) as f32;
            self.vel.y = 0.0;
            self.on_ground = true;
        } else {
            self.pos.y = row as f32 - self.height;
            self.vel.y = 0.0;
        }
        blocked
    }
}

/// The one thing a kick into `cells` (a column, bottom up) hits, as its
/// cells among them: the lowest falling piece there, or failing that the
/// lowest settled piece. Empty if only the ground is there.
fn kick_target(game: &Game, cells: &[(i32, i32)]) -> Vec<(i32, i32)> {
    let piece_at = |&(x, y): &(i32, i32)| game.falling_at(x, y);
    if let Some(serial) = cells.iter().find_map(piece_at) {
        return cells.iter().copied().filter(|c| piece_at(c) == Some(serial)).collect();
    }
    let group_at = |&(x, y): &(i32, i32)| game.board().block(x, y).map(|block| block.id);
    if let Some(id) = cells.iter().find_map(group_at) {
        return cells.iter().copied().filter(|c| group_at(c) == Some(id)).collect();
    }
    Vec::new()
}

/// The whole cells from `lo` to `hi`, shrunk by `margin` at each end.
fn span(lo: f32, hi: f32, margin: f32) -> (i32, i32) {
    ((lo + margin).floor() as i32, (hi - margin).floor() as i32)
}

fn approach(value: f32, target: f32, step: f32) -> f32 {
    if value < target {
        (value + step).min(target)
    } else {
        (value - step).max(target)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::Block;
    use crate::piece::PieceKind;

    /// A game with no falling piece, so only the given blocks matter.
    fn empty_game() -> Game {
        let mut game = Game::new(1);
        game.clear_falling_for_tests();
        game
    }

    fn run(dude: &mut Dude, game: &mut Game, input: DudeInput, ticks: u32) {
        for _ in 0..ticks {
            dude.step(input, game);
        }
    }

    fn input(left: bool, right: bool, jump: bool, run: bool) -> DudeInput {
        DudeInput {
            left,
            right,
            jump,
            run,
            ..DudeInput::default()
        }
    }

    const RIGHT: DudeInput = DudeInput {
        left: false,
        right: true,
        jump: false,
        run: false,
        kick: false,
        turn_left: false,
        turn_right: false,
    };

    const KICK: DudeInput = DudeInput {
        kick: true,
        right: false,
        ..RIGHT
    };

    fn set_blocks(game: &mut Game, id: u32, cells: &[(i32, i32)]) {
        let block = Some(Block {
            kind: PieceKind::O,
            id,
        });
        for &(x, y) in cells {
            game.board_mut_for_tests().set(x, y, block);
        }
    }

    /// Highest the feet get when jumping with the button held for `hold` ticks,
    /// starting from `speed` along the ground.
    fn jump_peak(hold: u32, speed: f32) -> f32 {
        let mut game = empty_game();
        let mut dude = Dude::new(2.0, 0.0);
        run(&mut dude, &mut game, DudeInput::default(), 2);
        dude.vel.x = speed;
        let mut peak: f32 = 0.0;
        for tick in 0..90 {
            let moving = speed > 0.0;
            dude.step(input(false, moving, tick < hold, moving), &mut game);
            peak = peak.max(dude.pos.y);
        }
        peak
    }

    #[test]
    fn falls_to_the_floor_and_stands() {
        let mut game = empty_game();
        let mut dude = Dude::new(5.0, 3.0);
        run(&mut dude, &mut game, DudeInput::default(), 60);
        assert!(dude.on_ground);
        assert_eq!(dude.pos.y, 0.0);
    }

    #[test]
    fn jumps_are_higher_held_and_higher_still_running() {
        let hop = jump_peak(1, 0.0);
        let full = jump_peak(90, 0.0);
        let running = jump_peak(90, RUN_SPEED);
        assert!((2.0..3.6).contains(&hop), "hop {hop}");
        assert!((7.0..8.3).contains(&full), "full {full}");
        assert!((9.2..10.8).contains(&running), "running {running}");
    }

    #[test]
    fn running_is_faster_than_walking() {
        let mut game = empty_game();
        let mut walker = Dude::new(1.0, 0.0);
        let mut runner = Dude::new(1.0, 0.0);
        run(&mut walker, &mut game, RIGHT, 30);
        run(&mut runner, &mut game, input(false, true, false, true), 30);
        assert_eq!(walker.vel.x, WALK_SPEED);
        assert_eq!(runner.vel.x, RUN_SPEED);
        assert!(runner.pos.x < BOARD_WIDTH as f32 - 1.0, "hit the wall: {:?}", runner.pos);
    }

    #[test]
    fn turning_at_speed_skids() {
        let mut game = empty_game();
        let mut dude = Dude::new(2.0, 0.0);
        run(&mut dude, &mut game, input(false, true, false, true), 25);
        dude.step(input(true, false, false, true), &mut game);
        assert!(dude.skidding);
        assert!(dude.vel.x > 0.0, "still sliding the old way");
        run(&mut dude, &mut game, input(true, false, false, true), 30);
        assert!(!dude.skidding);
        assert!(dude.vel.x < 0.0);
    }

    #[test]
    fn walls_stop_him() {
        let mut game = empty_game();
        let mut dude = Dude::new(5.0, 0.0);
        run(&mut dude, &mut game, RIGHT, 240);
        assert_eq!(dude.pos.x, BOARD_WIDTH as f32 - HALF_WIDTH);
    }

    #[test]
    fn leaning_on_a_piece_shoves_it() {
        let mut game = empty_game();
        set_blocks(&mut game, 7, &[(6, 0), (7, 0), (6, 1), (7, 1)]);
        let mut dude = Dude::new(5.0, 0.0);
        run(&mut dude, &mut game, DudeInput::default(), 2);
        // Walk up gently, so it takes leaning rather than ramming.
        while dude.pos.x + HALF_WIDTH < 6.0 - 0.01 {
            dude.step(RIGHT, &mut game);
            dude.vel.x = dude.vel.x.min(1.0);
        }
        assert!(game.board().get(6, 0).is_some(), "not moved yet");
        run(&mut dude, &mut game, RIGHT, PUSH_TICKS + 1);
        assert!(game.board().get(6, 0).is_none(), "the O should have moved");
        assert!(game.board().get(8, 0).is_some());
    }

    #[test]
    fn ramming_a_piece_shoves_it_at_once() {
        let mut game = empty_game();
        set_blocks(&mut game, 7, &[(12, 0), (13, 0), (12, 1), (13, 1)]);
        let mut dude = Dude::new(2.0, 0.0);
        let sprint = input(false, true, false, true);
        while game.board().get(12, 0).is_some() {
            let before = dude.vel.x;
            dude.step(sprint, &mut game);
            if game.board().get(12, 0).is_none() {
                assert!(before >= RAM_SPEED);
            }
            assert!(dude.pos.x < 12.0, "ran through it");
        }
    }

    #[test]
    fn a_piece_landing_over_his_middle_crushes_him() {
        let mut game = Game::new(1);
        let piece = game.current().unwrap();
        // Under the piece's lowest block, which lands on the floor.
        let (x, _) = *piece.cells().iter().min_by_key(|c| c.1).unwrap();
        let mut dude = Dude::new(x as f32 + 0.5, 0.0);
        run(&mut dude, &mut game, DudeInput::default(), 5);
        assert!(!dude.is_crushed(&game));
        game.tick_oldest(Some(crate::game::Action::HardDrop));
        dude.make_room(&game);
        assert!(dude.is_crushed(&game));
    }

    #[test]
    fn a_block_catching_his_side_nudges_him_aside() {
        let mut game = empty_game();
        let mut dude = Dude::new(4.85, 0.0);
        run(&mut dude, &mut game, DudeInput::default(), 2);
        set_blocks(&mut game, 3, &[(5, 0), (5, 1)]);
        dude.make_room(&game);
        assert!(!dude.is_crushed(&game));
        assert!((dude.pos.x - (5.0 - HALF_WIDTH)).abs() < 1e-4, "at {:?}", dude.pos);
        assert!(!dude.is_squashed());
    }

    #[test]
    fn a_block_on_his_head_squashes_him_and_he_crawls_out() {
        let mut game = empty_game();
        let mut dude = Dude::new(5.5, 0.0);
        run(&mut dude, &mut game, DudeInput::default(), 2);
        set_blocks(&mut game, 3, &[(4, 1), (5, 1), (6, 1)]);
        dude.make_room(&game);
        assert!(!dude.is_crushed(&game));
        assert!(dude.is_squashed());
        assert_eq!(dude.height, 1.0);

        // No jumping out of it.
        run(&mut dude, &mut game, input(false, false, true, false), 10);
        assert_eq!(dude.pos.y, 0.0);

        // He scuttles out, slowly, and stands up once clear.
        let sprint = input(false, true, false, true);
        while dude.pos.x - HALF_WIDTH < 7.0 {
            dude.step(sprint, &mut game);
            assert!(dude.vel.x <= CROUCH_SPEED);
            assert!(!dude.is_crushed(&game));
        }
        run(&mut dude, &mut game, sprint, 10);
        assert!(!dude.is_squashed());
    }

    #[test]
    fn a_block_hitting_him_in_the_air_knocks_him_down() {
        let mut game = empty_game();
        let mut dude = Dude::new(5.5, 3.0);
        dude.vel.y = 5.0;
        set_blocks(&mut game, 3, &[(5, 4)]);
        dude.make_room(&game);
        assert!(!dude.is_crushed(&game));
        assert_eq!(dude.pos.y, 4.0 - DUDE_HEIGHT);
        assert!(dude.vel.y <= -KNOCK_SPEED);
        assert!(!dude.is_squashed());
    }

    #[test]
    fn a_block_knocking_him_onto_the_floor_squashes_him() {
        let mut game = empty_game();
        let mut dude = Dude::new(5.5, 0.4);
        set_blocks(&mut game, 3, &[(5, 1)]);
        dude.make_room(&game);
        assert!(!dude.is_crushed(&game));
        assert_eq!(dude.pos.y, 0.0);
        assert!(dude.on_ground);
        assert_eq!(dude.height, 1.0);
    }

    /// Steps the dude and the game together.
    fn play(dude: &mut Dude, game: &mut Game, input: DudeInput, ticks: u32) {
        for _ in 0..ticks {
            dude.step(input, game);
            game.tick(&[]);
        }
    }

    #[test]
    fn a_kick_sends_a_settled_piece_sliding_to_the_wall() {
        let mut game = empty_game();
        set_blocks(&mut game, 7, &[(6, 0), (7, 0), (6, 1), (7, 1)]);
        let mut dude = Dude::new(5.0, 0.0);
        run(&mut dude, &mut game, DudeInput::default(), 2);
        dude.step(KICK, &mut game);
        assert!(dude.kick_progress().is_some());
        assert!(game.board().get(6, 0).is_none(), "moves at once");
        play(&mut dude, &mut game, DudeInput::default(), 60);
        let right = BOARD_WIDTH as i32 - 1;
        assert!(game.board().get(right - 1, 0).is_some() && game.board().get(right, 1).is_some());
    }

    #[test]
    fn a_kick_reaches_a_piece_more_than_a_cell_away() {
        let mut game = empty_game();
        set_blocks(&mut game, 7, &[(6, 0), (7, 0), (6, 1), (7, 1)]);
        // His side is at 4.9, so the piece is 1.1 cells off.
        let mut dude = Dude::new(4.5, 0.0);
        run(&mut dude, &mut game, DudeInput::default(), 2);
        dude.step(KICK, &mut game);
        assert!(game.board().get(6, 0).is_none());
    }

    #[test]
    fn a_kick_goes_only_as_far_as_there_is_room() {
        let mut game = empty_game();
        set_blocks(&mut game, 7, &[(6, 0), (7, 0), (6, 1), (7, 1)]);
        set_blocks(&mut game, 8, &[(10, 0)]);
        let mut dude = Dude::new(5.0, 0.0);
        run(&mut dude, &mut game, DudeInput::default(), 2);
        play(&mut dude, &mut game, KICK, 3 * KICK_TICKS);
        assert!(game.board().get(6, 0).is_none() && game.board().get(7, 0).is_none());
        assert!(game.board().get(8, 0).is_some() && game.board().get(9, 0).is_some());
    }

    #[test]
    fn a_kick_reaches_a_piece_two_cells_away() {
        let mut game = empty_game();
        set_blocks(&mut game, 7, &[(6, 0), (7, 0), (6, 1), (7, 1)]);
        // His side is at 4.0, so the piece is 2 cells off.
        let mut dude = Dude::new(3.6, 0.0);
        run(&mut dude, &mut game, DudeInput::default(), 2);
        dude.step(KICK, &mut game);
        assert!(game.board().get(6, 0).is_none());
    }

    #[test]
    fn a_kick_catches_a_falling_piece_two_rows_over_his_head() {
        let mut game = Game::new(1);
        // Its lowest blocks in row 3: his head is at 1.5.
        while game.current().unwrap().cells().iter().map(|c| c.1).min() > Some(3) {
            game.tick_oldest(Some(crate::game::Action::SoftDrop));
        }
        let piece = game.current().unwrap();
        let low_left = piece.cells().iter().filter(|c| c.1 == 3).map(|c| c.0).min().unwrap();
        let mut dude = Dude::new(low_left as f32 - HALF_WIDTH - 0.5, 0.0);
        dude.on_ground = true;
        dude.step(KICK, &mut game);
        assert_eq!(game.current().unwrap().x, piece.x + 1);
        assert!(game.lull_ticks() > 0);
    }

    #[test]
    fn a_kick_takes_the_lowest_settled_piece_and_what_was_on_it_drops() {
        let mut game = empty_game();
        set_blocks(&mut game, 7, &[(6, 0), (7, 0), (6, 1), (7, 1)]);
        set_blocks(&mut game, 8, &[(6, 2), (7, 2), (6, 3), (7, 3)]);
        let mut dude = Dude::new(5.0, 0.0);
        run(&mut dude, &mut game, DudeInput::default(), 2);
        dude.step(KICK, &mut game);
        play(&mut dude, &mut game, DudeInput::default(), 60);
        let id = |x, y| game.board().block(x, y).map(|block| block.id);
        let right = BOARD_WIDTH as i32 - 1;
        assert_eq!((id(right - 1, 0), id(right, 1)), (Some(7), Some(7)), "kicked to the wall");
        assert_eq!((id(6, 0), id(7, 1)), (Some(8), Some(8)), "dropped into its place");
    }

    #[test]
    fn holding_the_kick_button_kicks_once() {
        let mut game = empty_game();
        let mut dude = Dude::new(5.0, 0.0);
        run(&mut dude, &mut game, KICK, 1);
        let first = dude.kick_progress();
        run(&mut dude, &mut game, KICK, KICK_TICKS + 5);
        assert!(first.is_some());
        assert!(dude.kick_progress().is_none(), "no second kick while held");
    }

    #[test]
    fn a_kicked_falling_piece_flies_off_during_the_lull() {
        let mut game = Game::new(1);
        while game.current().unwrap().cells().iter().map(|c| c.1).min() > Some(1) {
            game.tick_oldest(Some(crate::game::Action::SoftDrop));
        }
        let piece = game.current().unwrap();
        let low_left = piece.cells().iter().filter(|c| c.1 == 1).map(|c| c.0).min().unwrap();
        let mut dude = Dude::new(low_left as f32 - HALF_WIDTH - 0.2, 0.0);
        dude.on_ground = true;
        let revision = game.revision();
        dude.step(KICK, &mut game);
        assert_eq!(game.current().unwrap().x, piece.x + 1, "moves at once");
        assert!(game.lull_ticks() > 0);
        assert!(game.revision() > revision, "the autopilot should notice");
        for _ in 0..24 {
            game.tick_oldest(Some(crate::game::Action::Left));
        }
        let flown = game.current().unwrap();
        assert_eq!(flown.cells().iter().map(|c| c.0).max(), Some(BOARD_WIDTH as i32 - 1));
    }

    #[test]
    fn he_kicks_the_way_he_faces() {
        let mut game = empty_game();
        set_blocks(&mut game, 7, &[(3, 0), (4, 0), (3, 1), (4, 1)]);
        set_blocks(&mut game, 8, &[(6, 0), (7, 0), (6, 1), (7, 1)]);
        let mut dude = Dude::new(5.5, 0.0);
        dude.facing_right = false;
        run(&mut dude, &mut game, DudeInput::default(), 2);
        dude.step(KICK, &mut game);
        assert!(game.board().get(4, 0).is_none(), "the left one goes");
        assert!(game.board().get(6, 0).is_some(), "the right one stays");
    }

    #[test]
    fn touching_the_falling_piece_he_turns_it_once_per_press() {
        let (mut game, mut dude) = dude_beside_a_falling_piece();
        assert!(dude.touched_piece(&game).is_some());
        let rotation = game.current().unwrap().rotation;
        let turn_right = DudeInput {
            turn_right: true,
            ..DudeInput::default()
        };
        run(&mut dude, &mut game, turn_right, 5);
        assert_eq!(game.current().unwrap().rotation, (rotation + 1) % 4);
        assert!(dude.is_forcing());
    }

    #[test]
    fn out_of_touch_he_cannot_turn_it() {
        let (mut game, mut dude) = dude_beside_a_falling_piece();
        dude.pos.x -= 1.0;
        assert!(dude.touched_piece(&game).is_none());
        let rotation = game.current().unwrap().rotation;
        let turn_left = DudeInput {
            turn_left: true,
            ..DudeInput::default()
        };
        run(&mut dude, &mut game, turn_left, 1);
        assert_eq!(game.current().unwrap().rotation, rotation);
        assert!(!dude.is_forcing());
    }

    /// A game whose falling piece (not an O) hangs with its lowest blocks one
    /// row up, and the dude standing just left of them.
    fn dude_beside_a_falling_piece() -> (Game, Dude) {
        let mut game = (0..)
            .map(Game::new)
            .find(|game| game.current().unwrap().kind != PieceKind::O)
            .unwrap();
        while game.current().unwrap().cells().iter().map(|c| c.1).min() > Some(1) {
            game.tick_oldest(Some(crate::game::Action::SoftDrop));
        }
        let piece = game.current().unwrap();
        let left = piece.cells().iter().filter(|c| c.1 == 1).map(|c| c.0).min().unwrap();
        let mut dude = Dude::new(left as f32 - HALF_WIDTH - 0.1, 0.0);
        dude.on_ground = true;
        (game, dude)
    }

    #[test]
    fn can_climb_out_from_a_stack_six_below_the_rim() {
        let mut game = empty_game();
        let height = PIT_DEPTH - 6;
        let column: Vec<_> = (0..height).map(|y| (0, y)).collect();
        set_blocks(&mut game, 1, &column);
        let mut dude = Dude::new(0.5, height as f32);
        run(&mut dude, &mut game, input(true, false, true, false), 40);
        run(&mut dude, &mut game, input(true, false, false, false), 60);
        assert!(dude.is_out(1.0), "ended at {:?}", dude.pos);
    }

    #[test]
    fn counts_as_out_on_the_ground_beside_the_pit() {
        let mut game = empty_game();
        let mut dude = Dude::new(-2.0, PIT_DEPTH as f32 + 1.0);
        run(&mut dude, &mut game, DudeInput::default(), 60);
        assert!(dude.is_out(1.0));
        assert!(!Dude::new(5.0, 0.0).is_out(1.0));
    }
}
