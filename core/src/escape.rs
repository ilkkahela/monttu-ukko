//! The escape game: the autopilot keeps filling and clearing the pit while
//! the player's dude tries to climb out of it.

use crate::ai::Autopilot;
use crate::board::BOARD_WIDTH;
use crate::dude::{Dude, DudeInput};
use crate::game::{Game, Rules};

/// How long the end of a round is shown before the next one starts.
pub const AFTERMATH_TICKS: u32 = 150;
/// How far from the pit's edge the dude must walk to count as escaped, in cells.
const ESCAPE_DISTANCE: f32 = 1.5;
/// Ticks per beat of the pit clock at start-up, 6 rows a second.
/// On each beat every piece in the air drops one row; see
/// [`Escape::set_beat_ticks`].
pub const START_BEAT_TICKS: u32 = 10;

/// The autopilot's pace, in beats of the pit clock, so the pit plays the
/// same way however fast the clock runs: a moment's thought before moving a
/// new piece, slower to steer than the piece is to fall (well over a row per
/// move), and twice as fast as the clock once a piece is lined up.
const THINK_BEATS: f32 = 2.0;
const MOVE_BEATS: f32 = 1.7;
const TURN_BEATS: f32 = 3.2;
const DROP_BEATS: f32 = 0.5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoundState {
    Running,
    /// He made it out.
    Escaped { ticks_left: u32 },
    /// Something landed on him.
    Crushed { ticks_left: u32 },
}

pub struct Escape {
    game: Game,
    pilot: Autopilot,
    dude: Dude,
    state: RoundState,
    escapes: u32,
    crushes: u32,
}

impl Escape {
    pub fn new(seed: u64) -> Self {
        // A full pit is not the end here: new pieces come in wherever the
        // autopilot finds room along the top, or wait for room.
        // Pieces fall to the beat of the pit clock from the moment they
        // appear, so the autopilot has to steer them on the way down. The
        // next piece comes in as soon as the last is a fifth of the way
        // down, so there are usually three or four in the air at once.
        let game = Game::with_rules(
            seed,
            Rules {
                restart_on_top_out: false,
                fall_ticks: Some(START_BEAT_TICKS),
                next_piece_at: Some(0.2),
            },
        );
        let mut pilot = Autopilot::new();
        pilot.replan_ticks = 10;
        let mut escape = Escape {
            game,
            pilot,
            dude: Self::new_dude(),
            state: RoundState::Running,
            escapes: 0,
            crushes: 0,
        };
        escape.set_beat_ticks(START_BEAT_TICKS);
        escape
    }

    /// Ticks per beat of the pit clock.
    pub fn beat_ticks(&self) -> u32 {
        self.game.gravity_interval()
    }

    /// Sets the pit clock to beat every `ticks` ticks (at least one). The
    /// pieces in the air drop a row together on each beat, settled blocks
    /// knocked loose fall with them, and the autopilot steers at a pace in
    /// step with it. The dude keeps his own speed. Lasts across rounds.
    pub fn set_beat_ticks(&mut self, ticks: u32) {
        let ticks = ticks.max(1);
        self.game.set_fall_ticks(Some(ticks));
        let pace = |beats: f32| ((beats * ticks as f32).round() as u32).max(1);
        self.pilot.think_ticks = pace(THINK_BEATS);
        self.pilot.move_ticks = pace(MOVE_BEATS);
        self.pilot.turn_ticks = pace(TURN_BEATS);
        self.pilot.drop_ticks = pace(DROP_BEATS);
    }

    fn new_dude() -> Dude {
        Dude::new(BOARD_WIDTH as f32 / 2.0, 0.0)
    }

    pub fn game(&self) -> &Game {
        &self.game
    }

    pub fn pilot(&self) -> &Autopilot {
        &self.pilot
    }

    pub fn dude(&self) -> &Dude {
        &self.dude
    }

    pub fn state(&self) -> RoundState {
        self.state
    }

    /// Rounds won since start-up.
    pub fn escapes(&self) -> u32 {
        self.escapes
    }

    /// Rounds lost since start-up.
    pub fn crushes(&self) -> u32 {
        self.crushes
    }

    /// Empties the pit and puts the dude back at the bottom.
    pub fn new_round(&mut self) {
        self.game.restart();
        self.dude = Self::new_dude();
        self.state = RoundState::Running;
    }

    /// Advances one tick with the buttons the player is holding.
    pub fn tick(&mut self, input: DudeInput) {
        match self.state {
            RoundState::Running => {
                self.dude.step(input, &mut self.game);
                self.game.set_obstacles(self.dude.cells_covered(1e-3));
                self.advance_pit();
                self.dude.make_room(&self.game);
                if self.dude.is_crushed(&self.game) {
                    self.crushes += 1;
                    self.state = RoundState::Crushed {
                        ticks_left: AFTERMATH_TICKS,
                    };
                } else if self.dude.is_out(ESCAPE_DISTANCE) {
                    self.escapes += 1;
                    self.state = RoundState::Escaped {
                        ticks_left: AFTERMATH_TICKS,
                    };
                }
            }
            RoundState::Escaped { ticks_left } | RoundState::Crushed { ticks_left } => {
                // The dude holds still while the pit carries on.
                self.dude.prev_pos = self.dude.pos;
                self.game.set_obstacles(Vec::new());
                self.advance_pit();
                if ticks_left <= 1 {
                    self.new_round();
                } else if let RoundState::Escaped { ticks_left } | RoundState::Crushed { ticks_left } =
                    &mut self.state
                {
                    *ticks_left -= 1;
                }
            }
        }
    }

    fn advance_pit(&mut self) {
        // Once the stack fills the top of the pit in the middle, the
        // autopilot picks somewhere else along the top for the next piece
        // to come in, rather than wait for room that may never come.
        if let Some(entry) = self.pilot.choose_entry(&self.game) {
            self.game.enter_at(entry);
        }
        let moves = self.pilot.next_moves(&self.game);
        self.game.tick(&moves);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standing_still_in_the_pit_ends_badly() {
        let mut escape = Escape::new(11);
        let mut ticks = 0;
        while escape.state() == RoundState::Running {
            escape.tick(DudeInput::default());
            ticks += 1;
            assert!(ticks < 60 * 60 * 10, "never got crushed");
        }
        assert!(matches!(escape.state(), RoundState::Crushed { .. }));
        assert_eq!(escape.crushes(), 1);
        for _ in 0..AFTERMATH_TICKS {
            escape.tick(DudeInput::default());
        }
        assert_eq!(escape.state(), RoundState::Running);
        assert_eq!(escape.dude().pos.y, 0.0);
    }

    #[test]
    fn standing_still_he_only_moves_to_dodge() {
        // Left alone he stays put, except for a nudge aside when a block
        // catches his edge.
        let middle = BOARD_WIDTH as f32 / 2.0;
        for seed in 0..40 {
            let mut escape = Escape::new(seed);
            while escape.state() == RoundState::Running {
                escape.tick(DudeInput::default());
                let x = escape.dude().pos.x;
                let half_width = crate::dude::DUDE_WIDTH / 2.0;
                assert!((x - middle).abs() <= half_width + 1e-4, "seed {seed} drifted to {x}");
                assert_eq!(escape.dude().vel.x, 0.0, "seed {seed}");
            }
        }
    }

    #[test]
    fn the_pit_clock_sets_the_pace_of_the_pieces_and_the_autopilot() {
        let mut escape = Escape::new(3);
        assert_eq!(escape.beat_ticks(), START_BEAT_TICKS);
        let pilot = escape.pilot();
        assert_eq!(
            (pilot.think_ticks, pilot.move_ticks, pilot.turn_ticks, pilot.drop_ticks),
            (20, 17, 32, 5)
        );
        escape.set_beat_ticks(12);
        escape.new_round();
        assert_eq!(escape.beat_ticks(), 12, "lasts across rounds");
        let pilot = escape.pilot();
        assert_eq!(
            (pilot.think_ticks, pilot.move_ticks, pilot.turn_ticks, pilot.drop_ticks),
            (24, 20, 38, 6)
        );
        escape.set_beat_ticks(0);
        assert_eq!(escape.beat_ticks(), 1);
    }

    #[test]
    fn running_back_and_forth_keeps_the_game_going() {
        // Not a skill test: just checks a long, busy round never panics.
        let mut escape = Escape::new(5);
        for tick in 0..60 * 120 {
            let phase = tick / 50 % 4;
            let input = DudeInput {
                left: phase == 0,
                right: phase == 2,
                jump: tick % 37 < 10,
                run: tick % 300 < 150,
                kick: tick % 23 == 0,
                turn_left: tick % 41 == 0,
                turn_right: tick % 53 == 0,
            };
            escape.tick(input);
        }
    }
}
