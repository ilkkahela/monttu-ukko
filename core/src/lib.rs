//! Game logic for Monttu-ukko: board, pieces, rules, the autopilot, and
//! the escape game where a player-controlled dude climbs out of the pit.
//!
//! Nothing here knows about Bevy, windows or drawing. The front end calls
//! [`Escape::tick`] at [`TICKS_PER_SECOND`] with the buttons held, and reads
//! the state back to draw it.

pub mod ai;
pub mod board;
pub mod dude;
pub mod escape;
pub mod game;
pub mod piece;
pub mod rng;

pub use ai::Autopilot;
pub use board::{BOARD_HEIGHT, BOARD_WIDTH, Block, Board};
pub use dude::{
    DUDE_HEIGHT, DUDE_WIDTH, Dude, DudeInput, PIT_DEPTH, Point, RUN_SPEED, WALK_SPEED,
};
pub use escape::{AFTERMATH_TICKS, Escape, RoundState, START_BEAT_TICKS};
pub use game::{
    Action, CLEAR_TICKS, Falling, GAME_OVER_TICKS, Game, LULL_TICKS, Move, PREVIEW_COUNT, Phase,
    Rules, Stats, TICKS_PER_SECOND,
};
pub use piece::{Piece, PieceKind};
