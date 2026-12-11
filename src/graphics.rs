//! Draws the escape game as a silhouette: black ground with a pit dug into
//! it, black blocks and a black runner, all against a sunset. Reads the
//! simulation every frame and never changes it.

use std::f32::consts::PI;

use bevy::asset::RenderAssetUsages;
use bevy::camera::ScalingMode;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::sprite::Anchor;
use monttu_ukko_core::{
    AFTERMATH_TICKS, BOARD_HEIGHT, BOARD_WIDTH, CLEAR_TICKS, DUDE_HEIGHT, Dude, LULL_TICKS,
    PIT_DEPTH, Phase, Piece, Point, RUN_SPEED, RoundState, WALK_SPEED,
};

use crate::sim::{Simulation, SimulationSet};

/// World units per cell.
const CELL: f32 = 32.0;
const PIT_WIDTH: f32 = BOARD_WIDTH as f32;
const RIM: f32 = PIT_DEPTH as f32;
/// The rows always in view: from just under the pit floor up to the top row
/// of the board, where new pieces appear, so they come in at the very top
/// of the screen.
const VIEW_BOTTOM: f32 = -1.0;
const VIEW_TOP: f32 = BOARD_HEIGHT as f32;
/// Ground always in view on each side of the pit, in cells.
const VIEW_SIDE: f32 = 10.0;
/// How far the scenery reaches sideways, for wide screens.
const FAR: f32 = 160.0;

const SILHOUETTE: Srgba = Srgba::rgb(0.015, 0.015, 0.025);
const SKY_HIGH: Srgba = Srgba::rgb(0.30, 0.36, 0.64);
const HORIZON: Srgba = Srgba::rgb(0.99, 0.72, 0.45);
const PIT_FLOOR: Srgba = Srgba::rgb(0.78, 0.44, 0.38);
const SUN: Srgba = Srgba::rgb(1.0, 0.90, 0.68);
const GLOW: Srgba = Srgba::rgb(1.0, 0.95, 0.82);
/// Where the autopilot will drop the falling pieces.
const TARGET: Srgba = Srgba::new(0.015, 0.015, 0.025, 0.35);
/// Where it will drop the one that lands soonest: darker still, but still
/// lighter than the settled blocks.
const NEXT_TARGET: Srgba = Srgba::new(0.015, 0.015, 0.025, 0.7);
/// The lines where two settled pieces meet, so each one stands out.
const SEAM: Srgba = Srgba::new(0.99, 0.72, 0.45, 0.5);
/// How thick a seam is, in cells.
const SEAM_WIDTH: f32 = 0.12;

/// One star appears in the sky for each escape, at these spots
/// (in cells above the rim, and across from the pit's left wall).
const STARS: [(f32, f32); 12] = [
    (-22.0, 9.2),
    (44.0, 7.2),
    (-7.0, 10.0),
    (52.0, 9.6),
    (4.0, 10.2),
    (33.0, 10.4),
    (-18.0, 10.4),
    (48.0, 5.2),
    (21.0, 9.2),
    (-3.0, 6.8),
    (56.0, 7.8),
    (13.0, 8.0),
];

/// The runner's proportions, in cells. Places are measured up from his hip
/// and forward from his middle; sizes of round parts are half-widths and
/// half-heights. He is `DUDE_HEIGHT` tall and mostly belly.
const HIP: f32 = 0.5;
const LEG: Vec2 = Vec2::new(0.21, 0.5);
const LEG_SPREAD: f32 = 0.09;
const ARM: Vec2 = Vec2::new(0.14, 0.38);
const SHOULDER: Vec2 = Vec2::new(0.02, 0.62);
const BELLY: Vec2 = Vec2::new(0.06, 0.33);
const BELLY_SIZE: Vec2 = Vec2::new(0.43, 0.40);
const HEAD: Vec2 = Vec2::new(0.03, 0.78);
const HEAD_RADIUS: f32 = 0.19;
/// The cap's crown sits a little wider than his head; the brim juts forward.
const CAP: Vec2 = Vec2::new(0.01, 0.865);
const CAP_SIZE: Vec2 = Vec2::new(0.21, 0.12);
const BRIM: Vec2 = Vec2::new(0.24, 0.85);
const BRIM_SIZE: Vec2 = Vec2::new(0.24, 0.06);
const EYE: Vec2 = Vec2::new(0.13, 0.77);
/// How long a falling piece takes to catch up with where it really is
/// (seconds): sideways, downwards and turning.
/// The adversary's moves are drawn slow and deliberate; the knocks and
/// turns the player gives it in a lull snap.
const EASE_ACROSS: f32 = 0.11;
const EASE_TURN: f32 = 0.16;
const EASE_ACROSS_KNOCKED: f32 = 0.045;
const EASE_TURN_KNOCKED: f32 = 0.07;
const EASE_DOWN: f32 = 0.015;
/// Most falling pieces drawn at once.
const MAX_SHOWN_PIECES: usize = 10;

#[derive(Component)]
struct BoardCell {
    x: usize,
    y: usize,
}

#[derive(Component, Clone, Copy, PartialEq, Eq)]
enum Limb {
    BackLeg,
    FrontLeg,
    BackArm,
    FrontArm,
    Belly,
    Head,
    Cap,
    Brim,
    Eye,
}

/// A line along one side of a board cell: its left side if `vertical`,
/// otherwise its bottom. Lit where two different settled pieces meet there.
#[derive(Component)]
struct Seam {
    x: usize,
    y: usize,
    vertical: bool,
}

#[derive(Component)]
struct Star(usize);

/// One of the four blocks of a falling piece, drawn apart from the grid so
/// it can glide and turn smoothly: block `index` of the piece in `slot`
/// among those falling.
#[derive(Component)]
struct PieceBlock {
    slot: usize,
    index: usize,
}

/// How a falling piece is drawn right now. Its drawn place and angle trail
/// its true ones a little and ease towards them.
#[derive(Clone, Copy)]
struct ShownPiece {
    serial: u64,
    piece: Piece,
    /// Drawn minus true position of the rotation centre, in cells.
    offset: Vec2,
    /// Drawn minus true angle, in radians.
    angle: f32,
}

/// The falling pieces as drawn, in the order they came in.
#[derive(Resource, Default)]
struct ShownPieces(Vec<ShownPiece>);

/// A sheet over the whole view, for flashes and fades.
#[derive(Component)]
struct Veil;

pub struct GraphicsPlugin;

impl Plugin for GraphicsPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(ClearColor(SILHOUETTE.into()))
            .init_resource::<ShownPieces>()
            .add_systems(Startup, setup)
            .add_systems(
                Update,
                (
                    draw_board,
                    draw_seams,
                    draw_pieces,
                    draw_dude,
                    draw_stars,
                    draw_veil,
                )
                    .after(SimulationSet),
            );
    }
}

/// World position of a point given in cells.
fn at(x: f32, y: f32) -> Vec2 {
    Vec2::new(x, y) * CELL
}

/// Where a moving thing is drawn: between its last two ticks, `t` of the way.
fn between(prev: Point, now: Point, t: f32) -> Vec2 {
    Vec2::new(
        prev.x + (now.x - prev.x) * t,
        prev.y + (now.y - prev.y) * t,
    )
}

/// A flat sprite covering the cells from `min` to `max`.
fn panel(min: Vec2, max: Vec2, color: Srgba, z: f32) -> impl Bundle {
    (
        Sprite::from_color(color, (max - min) * CELL),
        Transform::from_translation(((min + max) / 2.0 * CELL).extend(z)),
    )
}

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<ColorMaterial>>,
) {
    commands.spawn((
        Camera2d,
        Projection::Orthographic(OrthographicProjection {
            scaling_mode: ScalingMode::AutoMin {
                min_width: (PIT_WIDTH + 2.0 * VIEW_SIDE) * CELL,
                min_height: (VIEW_TOP - VIEW_BOTTOM) * CELL,
            },
            ..OrthographicProjection::default_2d()
        }),
        Transform::from_translation(at(PIT_WIDTH / 2.0, (VIEW_BOTTOM + VIEW_TOP) / 2.0).extend(0.0)),
    ));

    let plain = materials.add(ColorMaterial::from_color(Color::WHITE));
    let sky = gradient_quad(
        Vec2::new(-FAR, RIM),
        Vec2::new(PIT_WIDTH + FAR, VIEW_TOP + 2.0),
        SKY_HIGH,
        HORIZON,
    );
    let pit = gradient_quad(Vec2::ZERO, Vec2::new(PIT_WIDTH, RIM), HORIZON, PIT_FLOOR);
    commands.spawn((Mesh2d(meshes.add(sky)), MeshMaterial2d(plain.clone())));
    commands.spawn((
        Mesh2d(meshes.add(pit)),
        MeshMaterial2d(plain),
        Transform::from_xyz(0.0, 0.0, 0.5),
    ));

    // A sun half set behind the ground, left of the pit.
    let sun_at = at(-15.0, RIM + 1.0);
    for (radius, color, z) in [(10.6, SUN.with_alpha(0.16), 0.1), (6.6, SUN, 0.2)] {
        commands.spawn((
            Mesh2d(meshes.add(Circle::new(radius * CELL))),
            MeshMaterial2d(materials.add(ColorMaterial::from_color(color))),
            Transform::from_translation(sun_at.extend(z)),
        ));
    }

    for (index, &(x, y)) in STARS.iter().enumerate() {
        commands.spawn((
            Star(index),
            Sprite::from_color(Srgba::NONE, Vec2::splat(0.44 * CELL)),
            Transform::from_translation(at(x, RIM + y).extend(0.3))
                .with_rotation(Quat::from_rotation_z(PI / 4.0)),
        ));
    }

    // The ground: either side of the pit, and under it.
    let deep = -20.0;
    commands.spawn(panel(Vec2::new(-FAR, deep), Vec2::new(0.0, RIM), SILHOUETTE, 0.8));
    commands.spawn(panel(
        Vec2::new(PIT_WIDTH, deep),
        Vec2::new(PIT_WIDTH + FAR, RIM),
        SILHOUETTE,
        0.8,
    ));
    commands.spawn(panel(Vec2::new(0.0, deep), Vec2::new(PIT_WIDTH, 0.0), SILHOUETTE, 0.8));

    // One square per cell, exactly cell-sized, so neighbours merge into one shape.
    for y in 0..BOARD_HEIGHT {
        for x in 0..BOARD_WIDTH {
            commands.spawn((
                BoardCell { x, y },
                Sprite::from_color(Srgba::NONE, Vec2::splat(CELL)),
                Transform::from_translation(at(x as f32 + 0.5, y as f32 + 0.5).extend(1.0)),
            ));
        }
    }

    // Seams between neighbouring cells: one on the left and one along the
    // bottom of every cell that has a neighbour there.
    for y in 0..BOARD_HEIGHT {
        for x in 0..BOARD_WIDTH {
            for vertical in [true, false] {
                if (vertical && x == 0) || (!vertical && y == 0) {
                    continue;
                }
                let (place, size) = if vertical {
                    (at(x as f32, y as f32 + 0.5), Vec2::new(SEAM_WIDTH, 1.0))
                } else {
                    (at(x as f32 + 0.5, y as f32), Vec2::new(1.0, SEAM_WIDTH))
                };
                commands.spawn((
                    Seam { x, y, vertical },
                    Sprite::from_color(Srgba::NONE, size * CELL),
                    Transform::from_translation(place.extend(1.02)),
                ));
            }
        }
    }

    for slot in 0..MAX_SHOWN_PIECES {
        for index in 0..4 {
            commands.spawn((
                PieceBlock { slot, index },
                Sprite::from_color(SILHOUETTE, Vec2::splat(CELL)),
                Transform::default(),
                Visibility::Hidden,
            ));
        }
    }

    // The runner: a round belly on short legs, and a cap.
    let dark = materials.add(ColorMaterial::from_color(SILHOUETTE));
    let limb = |size: Vec2, anchor: Anchor| (Sprite::from_color(SILHOUETTE, size * CELL), anchor);
    commands.spawn((Limb::BackLeg, limb(LEG, Anchor::TOP_CENTER)));
    commands.spawn((Limb::BackArm, limb(ARM, Anchor::TOP_CENTER)));
    commands.spawn((Limb::FrontLeg, limb(LEG, Anchor::TOP_CENTER)));
    commands.spawn((Limb::FrontArm, limb(ARM, Anchor::TOP_CENTER)));
    commands.spawn((Limb::Brim, Sprite::from_color(SILHOUETTE, BRIM_SIZE * CELL)));
    for (part, half_size) in [
        (Limb::Belly, BELLY_SIZE),
        (Limb::Head, Vec2::splat(HEAD_RADIUS)),
        (Limb::Cap, CAP_SIZE),
    ] {
        let shape = Ellipse::new(half_size.x * CELL, half_size.y * CELL);
        commands.spawn((part, Mesh2d(meshes.add(shape)), MeshMaterial2d(dark.clone())));
    }
    // One bright eye, so he stays easy to find against the black stack.
    commands.spawn((
        Limb::Eye,
        Mesh2d(meshes.add(Circle::new(0.07 * CELL))),
        MeshMaterial2d(materials.add(ColorMaterial::from_color(GLOW))),
    ));

    commands.spawn((
        Veil,
        Sprite::from_color(Srgba::NONE, Vec2::splat(2.0 * FAR * CELL)),
        Transform::from_xyz(0.0, 0.0, 10.0),
    ));
}

/// A rectangle from `min` to `max` (in cells), shaded from `top` to `bottom`.
fn gradient_quad(min: Vec2, max: Vec2, top: Srgba, bottom: Srgba) -> Mesh {
    let (min, max) = (min * CELL, max * CELL);
    let top = LinearRgba::from(top).to_f32_array();
    let bottom = LinearRgba::from(bottom).to_f32_array();
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
        .with_inserted_attribute(
            Mesh::ATTRIBUTE_POSITION,
            vec![
                [min.x, max.y, 0.0],
                [max.x, max.y, 0.0],
                [max.x, min.y, 0.0],
                [min.x, min.y, 0.0],
            ],
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 0.0, 1.0]; 4])
        .with_inserted_attribute(
            Mesh::ATTRIBUTE_UV_0,
            vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, vec![top, top, bottom, bottom])
        .with_inserted_indices(Indices::U32(vec![0, 2, 1, 0, 3, 2]))
}

fn draw_board(sim: Res<Simulation>, mut cells: Query<(&BoardCell, &mut Sprite)>) {
    let game = sim.escape.game();
    let mut colors = [[Srgba::NONE; BOARD_WIDTH]; BOARD_HEIGHT];
    let mut paint = |x: i32, y: i32, color: Srgba| {
        if let Some(cell) = colors
            .get_mut(y as usize)
            .and_then(|row| row.get_mut(x as usize))
        {
            *cell = color;
        }
    };

    // Where each falling piece will land, the one with the fewest rows left
    // to fall painted last and darkest.
    let mut targets = sim.escape.pilot().targets(game);
    targets.sort_by_key(|(falling, target)| std::cmp::Reverse(falling.piece.y - target.y));
    let soonest = targets.len().saturating_sub(1);
    for (index, (_, target)) in targets.iter().enumerate() {
        let color = if index == soonest { NEXT_TARGET } else { TARGET };
        for (x, y) in target.cells() {
            paint(x, y, color);
        }
    }
    for (x, y, _) in game.board().blocks() {
        paint(x, y, SILHOUETTE);
    }
    // Completed rows light up, then fade to reveal what is behind them.
    if let Phase::Clearing { rows, ticks_left } = game.phase() {
        let glow = GLOW.with_alpha(*ticks_left as f32 / CLEAR_TICKS as f32);
        for &y in rows {
            for x in 0..BOARD_WIDTH as i32 {
                paint(x, y as i32, glow);
            }
        }
    }
    for (cell, mut sprite) in &mut cells {
        let color = colors[cell.y][cell.x].into();
        if sprite.color != color {
            sprite.color = color;
        }
    }
}

/// Limb angles in radians. Legs and arms hang straight down at 0 and swing
/// forward as the angle grows; a negative lean tips the body forward.
struct Pose {
    lean: f32,
    back_leg: f32,
    front_leg: f32,
    back_arm: f32,
    front_arm: f32,
}

fn pose(dude: &Dude) -> Pose {
    let mut pose = body_pose(dude);
    // Forcing the falling piece round: one hand thrust up at it.
    if dude.is_forcing() {
        pose.front_arm = 2.3;
        pose.back_arm = -0.4;
    }
    pose
}

fn body_pose(dude: &Dude) -> Pose {
    let pace = (dude.vel.x.abs() / WALK_SPEED).min(1.0);
    let sprint = (dude.vel.x.abs() / RUN_SPEED).min(1.0);
    if let Some(progress) = dude.kick_progress() {
        // Leg snaps out, then comes back more slowly; he rocks back on his heel.
        let out = if progress < 0.25 {
            progress / 0.25
        } else {
            1.0 - (progress - 0.25) / 0.75
        };
        Pose {
            lean: 0.35 * out,
            back_leg: -0.15 * out,
            front_leg: 1.75 * out,
            back_arm: -1.2 * out,
            front_arm: 0.9 * out,
        }
    } else if dude.is_pushing() {
        // Braced against the block: arms out front, one leg driving back.
        let heave = (dude.gait * 2.0 * PI).sin() * 0.1;
        Pose {
            lean: -0.45,
            back_leg: -0.55 + heave,
            front_leg: 0.25 - heave,
            back_arm: 1.25,
            front_arm: 1.4,
        }
    } else if dude.skidding {
        // Turned to face the new way, feet planted against the slide.
        Pose {
            lean: 0.3,
            back_leg: -0.2,
            front_leg: 0.75,
            back_arm: -0.9,
            front_arm: 0.6,
        }
    } else if !dude.on_ground {
        if dude.vel.y > 0.0 {
            // Going up: one fist thrown high, knees tucked.
            Pose {
                lean: -0.15 * sprint,
                back_leg: -0.45,
                front_leg: 0.95,
                back_arm: -0.8,
                front_arm: 2.9,
            }
        } else {
            // Coming down: arms out for balance.
            Pose {
                lean: -0.1 * sprint,
                back_leg: -0.3,
                front_leg: 0.55,
                back_arm: -1.1,
                front_arm: 1.3,
            }
        }
    } else if pace > 0.02 {
        let swing = (dude.gait * 2.0 * PI).sin() * (0.55 + 0.4 * sprint) * pace;
        Pose {
            lean: -0.12 * pace - 0.2 * sprint,
            back_leg: -swing,
            front_leg: swing,
            back_arm: swing * 0.9,
            front_arm: -swing * 0.9,
        }
    } else {
        Pose {
            lean: 0.0,
            back_leg: -0.08,
            front_leg: 0.08,
            back_arm: -0.05,
            front_arm: 0.05,
        }
    }
}

fn draw_dude(
    sim: Res<Simulation>,
    mut limbs: Query<(&Limb, &mut Transform, &mut Visibility)>,
) {
    let dude = sim.escape.dude();
    let crushed = matches!(sim.escape.state(), RoundState::Crushed { .. });
    let shown = if crushed {
        Visibility::Hidden
    } else {
        Visibility::Inherited
    };

    let feet = between(dude.prev_pos, dude.pos, sim.tick_fraction());
    // Facing left mirrors every sideways offset and every angle.
    let facing = if dude.facing_right { 1.0 } else { -1.0 };
    let pose = pose(dude);
    let lean = pose.lean * facing;
    // Squashed under a block, the whole figure is pressed flatter and wider.
    let squash = dude.height / DUDE_HEIGHT;
    let size = Vec3::new(1.0 + (1.0 - squash) * 0.6, squash, 1.0);
    // A point in his own frame (up from the hip, forward from his middle),
    // tipped with his lean.
    let tip = Mat2::from_angle(lean);
    let place = |offset: Vec2| {
        let tipped = tip * Vec2::new(offset.x * facing, offset.y);
        feet + Vec2::new(tipped.x, (HIP + tipped.y) * squash)
    };
    let elbow_room = Vec2::X * 0.05;

    for (limb, mut transform, mut visibility) in &mut limbs {
        visibility.set_if_neq(shown);
        let (offset, angle, z) = match limb {
            Limb::BackLeg => (-Vec2::X * LEG_SPREAD, pose.back_leg * facing, 2.0),
            Limb::BackArm => (SHOULDER - elbow_room, pose.back_arm * facing, 2.0),
            Limb::Belly => (BELLY, lean, 2.1),
            Limb::Head => (HEAD, lean, 2.1),
            Limb::Cap => (CAP, lean, 2.12),
            Limb::Brim => (BRIM, lean - 0.12 * facing, 2.12),
            Limb::FrontLeg => (Vec2::X * LEG_SPREAD, pose.front_leg * facing, 2.2),
            Limb::FrontArm => (SHOULDER + elbow_room, pose.front_arm * facing, 2.2),
            Limb::Eye => (EYE, 0.0, 2.3),
        };
        *transform = Transform::from_translation((place(offset) * CELL).extend(z))
            .with_rotation(Quat::from_rotation_z(angle))
            .with_scale(size);
    }
}

fn draw_seams(sim: Res<Simulation>, mut seams: Query<(&Seam, &mut Sprite)>) {
    let game = sim.escape.game();
    let board = game.board();
    let clearing: &[usize] = match game.phase() {
        Phase::Clearing { rows, .. } => rows,
        _ => &[],
    };
    for (seam, mut sprite) in &mut seams {
        let (x, y) = (seam.x as i32, seam.y as i32);
        let (nx, ny) = if seam.vertical { (x - 1, y) } else { (x, y - 1) };
        let lit = match (board.block(x, y), board.block(nx, ny)) {
            (Some(a), Some(b)) => {
                a.id != b.id && !clearing.contains(&seam.y) && !clearing.contains(&(ny as usize))
            }
            _ => false,
        };
        let color = if lit { SEAM } else { Srgba::NONE }.into();
        if sprite.color != color {
            sprite.color = color;
        }
    }
}

fn draw_pieces(
    sim: Res<Simulation>,
    time: Res<Time>,
    mut shown: ResMut<ShownPieces>,
    mut blocks: Query<(&PieceBlock, &mut Transform, &mut Visibility)>,
) {
    let game = sim.escape.game();
    let center = |p: &Piece| Vec2::from(p.rotation_center());
    let lull = game.lull_ticks() as f32 / LULL_TICKS as f32;
    let (ease_across, ease_turn) = if lull > 0.0 {
        (EASE_ACROSS_KNOCKED, EASE_TURN_KNOCKED)
    } else {
        (EASE_ACROSS, EASE_TURN)
    };
    let dt = time.delta_secs();

    let now: Vec<ShownPiece> = game
        .falling()
        .iter()
        .map(|falling| {
            let piece = falling.piece;
            let mut drawn = ShownPiece {
                serial: falling.serial,
                piece,
                offset: Vec2::ZERO,
                angle: 0.0,
            };
            if let Some(old) = shown.0.iter().find(|old| old.serial == falling.serial) {
                // Keep drawing it where it was, then ease to where it is now.
                drawn.offset = old.offset + center(&old.piece) - center(&piece);
                drawn.angle = old.angle
                    + match (piece.rotation + 4 - old.piece.rotation) % 4 {
                        1 => PI / 2.0,
                        2 => PI,
                        3 => -PI / 2.0,
                        _ => 0.0,
                    };
            }
            drawn.offset.x *= (-dt / ease_across).exp();
            drawn.offset.y *= (-dt / EASE_DOWN).exp();
            drawn.angle *= (-dt / ease_turn).exp();
            drawn
        })
        .collect();
    shown.0 = now;

    for (block, mut transform, mut visibility) in &mut blocks {
        let Some(drawn) = shown.0.get(block.slot) else {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        };
        let true_center = center(&drawn.piece);
        let drawn_center = true_center + drawn.offset;
        // In a lull the pieces wobble, nobody steering them, settling down
        // as the lull runs out.
        let wobble = (time.elapsed_secs() * 18.0 + block.slot as f32 * 2.1).sin() * 0.1 * lull;
        let angle = drawn.angle + wobble;
        let turn = Mat2::from_angle(angle);
        let (x, y) = drawn.piece.cells()[block.index];
        let at_rest = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
        let place = drawn_center + turn * (at_rest - true_center);
        visibility.set_if_neq(Visibility::Inherited);
        *transform = Transform::from_translation((place * CELL).extend(1.05))
            .with_rotation(Quat::from_rotation_z(angle));
    }
}

fn draw_stars(sim: Res<Simulation>, time: Res<Time>, mut stars: Query<(&Star, &mut Sprite)>) {
    let lit = sim.escape.escapes() as usize;
    let now = time.elapsed_secs();
    for (star, mut sprite) in &mut stars {
        let alpha = if star.0 < lit {
            0.75 + 0.25 * (now * 1.7 + star.0 as f32 * 2.3).sin()
        } else {
            0.0
        };
        sprite.color = GLOW.with_alpha(alpha).into();
    }
}

fn draw_veil(sim: Res<Simulation>, mut veil: Query<&mut Sprite, With<Veil>>) {
    // Share of the after-round pause that has passed.
    let progress = |ticks_left: u32| 1.0 - ticks_left as f32 / AFTERMATH_TICKS as f32;
    // Fade to black over the last fifth, so the new round starts from dark.
    let fade_out = |p: f32| ((p - 0.8) / 0.2).clamp(0.0, 1.0);

    let color = match sim.escape.state() {
        // A warm flash on getting out.
        RoundState::Escaped { ticks_left } => {
            let p = progress(ticks_left);
            let flash = (1.0 - p / 0.4).max(0.0).powi(2) * 0.55;
            if p > 0.8 {
                SILHOUETTE.with_alpha(fade_out(p))
            } else {
                GLOW.with_alpha(flash)
            }
        }
        // Darkness falls quickly when he is crushed.
        RoundState::Crushed { ticks_left } => {
            let p = progress(ticks_left);
            let dusk = (p * 5.0).min(1.0) * 0.6;
            SILHOUETTE.with_alpha(dusk.max(fade_out(p)))
        }
        RoundState::Running if sim.paused => SILHOUETTE.with_alpha(0.45),
        RoundState::Running => Srgba::NONE,
    };
    let color = color.into();
    for mut sprite in &mut veil {
        if sprite.color != color {
            sprite.color = color;
        }
    }
}
