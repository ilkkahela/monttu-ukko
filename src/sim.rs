//! Runs the core game inside Bevy: holds it as a resource, turns key presses
//! into the dude's buttons, and ticks it in real time. Drawing lives in `graphics`.

use std::ops::RangeInclusive;
use std::time::{SystemTime, UNIX_EPOCH};

use bevy::input::keyboard::Key;
use bevy::prelude::*;
use monttu_ukko_core::{DudeInput, Escape, START_BEAT_TICKS, TICKS_PER_SECOND};

/// Cap on ticks per frame, so a stalled frame (such as a window drag) can't snowball.
const MAX_TICKS_PER_FRAME: u32 = 8;

const LEFT_KEYS: [KeyCode; 1] = [KeyCode::ArrowLeft];
const RIGHT_KEYS: [KeyCode; 1] = [KeyCode::ArrowRight];
const KICK_KEYS: [KeyCode; 2] = [KeyCode::ControlLeft, KeyCode::ControlRight];
const TURN_LEFT_KEYS: [KeyCode; 1] = [KeyCode::KeyA];
const TURN_RIGHT_KEYS: [KeyCode; 1] = [KeyCode::KeyD];
/// Whether the turn keys let him force a falling piece round. Switched off
/// for now; the core still supports it.
const TURNING_ENABLED: bool = false;
const JUMP_KEYS: [KeyCode; 4] = [KeyCode::Space, KeyCode::ArrowUp, KeyCode::KeyW, KeyCode::KeyZ];
const RUN_KEYS: [KeyCode; 4] = [
    KeyCode::ShiftLeft,
    KeyCode::ShiftRight,
    KeyCode::KeyX,
    KeyCode::KeyJ,
];

/// What the pit clock keys type, whatever the keyboard layout: plus (or the
/// unshifted equals beside it on some layouts) speeds the clock up, minus
/// slows it down, and zero puts it back. The number pad works too.
const FASTER_CHARACTERS: [&str; 2] = ["+", "="];
const SLOWER_CHARACTERS: [&str; 2] = ["-", "_"];
const RESET_CLOCK_CHARACTERS: [&str; 1] = ["0"];
/// How far the pit clock can be set, in ticks per beat: from a row every
/// tick to a row a second.
const BEAT_TICKS: RangeInclusive<u32> = 1..=TICKS_PER_SECOND;
/// Each press of a clock key changes the beat by this factor, or by a tick
/// if that is more.
const CLOCK_STEP: f32 = 1.25;

#[derive(Resource)]
pub struct Simulation {
    pub escape: Escape,
    pub paused: bool,
    /// Real time not yet turned into ticks, in seconds.
    pending: f32,
}

impl Simulation {
    pub fn new(seed: u64) -> Self {
        Simulation {
            escape: Escape::new(seed),
            paused: false,
            pending: 0.0,
        }
    }

    /// How far real time has got towards the next tick, from 0 to 1.
    /// Drawing uses it to place the dude smoothly between ticks.
    pub fn tick_fraction(&self) -> f32 {
        (self.pending * TICKS_PER_SECOND as f32).clamp(0.0, 1.0)
    }
}

/// Systems that change the game. Drawing runs after this set.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct SimulationSet;

pub struct SimulationPlugin;

impl Plugin for SimulationPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Simulation::new(seed_from_clock()))
            .add_systems(Update, (handle_keys, advance).chain().in_set(SimulationSet));
    }
}

fn seed_from_clock() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos() as u64)
}

fn handle_keys(
    keys: Res<ButtonInput<KeyCode>>,
    typed: Res<ButtonInput<Key>>,
    mut sim: ResMut<Simulation>,
) {
    if keys.just_pressed(KeyCode::KeyP) {
        sim.paused = !sim.paused;
    }
    if keys.just_pressed(KeyCode::KeyR) {
        sim.escape.new_round();
    }

    let beat = sim.escape.beat_ticks();
    let mut new_beat = beat;
    for key in typed.get_just_pressed() {
        let Key::Character(character) = key else {
            continue;
        };
        let character = character.as_str();
        if FASTER_CHARACTERS.contains(&character) {
            new_beat = faster(new_beat);
        } else if SLOWER_CHARACTERS.contains(&character) {
            new_beat = slower(new_beat);
        } else if RESET_CLOCK_CHARACTERS.contains(&character) {
            new_beat = START_BEAT_TICKS;
        }
    }
    if new_beat != beat {
        sim.escape.set_beat_ticks(new_beat);
        info!(
            "pit clock: a beat every {new_beat} ticks, {:.1} rows a second",
            TICKS_PER_SECOND as f32 / new_beat as f32
        );
    }
}

/// The next shorter beat, in ticks.
fn faster(beat: u32) -> u32 {
    let shorter = (beat as f32 / CLOCK_STEP).round() as u32;
    shorter.min(beat.saturating_sub(1)).clamp(*BEAT_TICKS.start(), *BEAT_TICKS.end())
}

/// The next longer beat, in ticks.
fn slower(beat: u32) -> u32 {
    let longer = (beat as f32 * CLOCK_STEP).round() as u32;
    longer.max(beat + 1).clamp(*BEAT_TICKS.start(), *BEAT_TICKS.end())
}

/// Turns elapsed real time into game ticks, with the buttons held right now.
fn advance(time: Res<Time>, keys: Res<ButtonInput<KeyCode>>, mut sim: ResMut<Simulation>) {
    let sim = &mut *sim;
    if sim.paused {
        return;
    }

    let input = DudeInput {
        left: keys.any_pressed(LEFT_KEYS),
        right: keys.any_pressed(RIGHT_KEYS),
        jump: keys.any_pressed(JUMP_KEYS),
        run: keys.any_pressed(RUN_KEYS),
        // A tap shorter than a frame still counts.
        kick: keys.any_pressed(KICK_KEYS) || keys.any_just_pressed(KICK_KEYS),
        turn_left: TURNING_ENABLED
            && (keys.any_pressed(TURN_LEFT_KEYS) || keys.any_just_pressed(TURN_LEFT_KEYS)),
        turn_right: TURNING_ENABLED
            && (keys.any_pressed(TURN_RIGHT_KEYS) || keys.any_just_pressed(TURN_RIGHT_KEYS)),
    };
    let tick = 1.0 / TICKS_PER_SECOND as f32;
    sim.pending += time.delta_secs();
    let mut ticks = 0;
    while sim.pending >= tick {
        if ticks == MAX_TICKS_PER_FRAME {
            sim.pending = 0.0;
            break;
        }
        sim.escape.tick(input);
        sim.pending -= tick;
        ticks += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_keys_step_through_the_range_and_stop_at_its_ends() {
        let mut beat = 6;
        let mut longer = vec![beat];
        while beat < *BEAT_TICKS.end() {
            beat = slower(beat);
            longer.push(beat);
        }
        assert_eq!(longer, [6, 8, 10, 13, 16, 20, 25, 31, 39, 49, 60]);
        assert_eq!(slower(60), 60);
        let mut beat = 6;
        let mut shorter = vec![beat];
        while beat > *BEAT_TICKS.start() {
            beat = faster(beat);
            shorter.push(beat);
        }
        assert_eq!(shorter, [6, 5, 4, 3, 2, 1]);
        assert_eq!(faster(1), 1);
    }
}
