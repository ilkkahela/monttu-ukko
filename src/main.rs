//! Monttu-ukko: an autopilot keeps dropping tetrominoes into a pit, and you
//! play the runner at the bottom who has to kick, shove and climb his way out.
//!
//! The rules, the autopilot and the runner's physics live in the
//! `monttu_ukko_core` crate, which has no Bevy dependency. This crate only runs
//! it (`sim`) and draws it (`graphics`).
//!
//! Runs fullscreen; pass `--windowed` for a window instead.
//! Keys: arrows to move, Ctrl to kick, Space/Up/W/Z to jump, hold Shift/X/J
//! to run, P pause, R restart, Esc quit. + and - speed up and slow down the
//! pit clock the pieces fall to, and 0 puts it back. (A/D, to force a falling
//! piece to turn, are switched off for now: see `sim::TURNING_ENABLED`.)

mod graphics;
mod sim;

use bevy::prelude::*;
use bevy::window::{CursorOptions, MonitorSelection, WindowMode};

fn main() {
    let windowed = std::env::args().any(|arg| arg == "--windowed");
    let mode = if windowed {
        WindowMode::Windowed
    } else {
        WindowMode::BorderlessFullscreen(MonitorSelection::Current)
    };

    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Monttu-ukko".into(),
                mode,
                resolution: (1280, 720).into(),
                ..default()
            }),
            primary_cursor_options: Some(CursorOptions {
                visible: windowed,
                ..default()
            }),
            ..default()
        }))
        .add_plugins((sim::SimulationPlugin, graphics::GraphicsPlugin))
        .add_systems(Update, quit_on_escape)
        .run();
}

fn quit_on_escape(keys: Res<ButtonInput<KeyCode>>, mut exit: MessageWriter<AppExit>) {
    if keys.just_pressed(KeyCode::Escape) {
        exit.write(AppExit::Success);
    }
}
