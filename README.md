# Monttu-ukko

![Gameplay: the runner at the bottom of the pit while pieces fall in from above](docs/gameplay.webp)

**Monttu-ukko is a proof of concept: a platformer game that lives inside a Tetris pit.**
It is a small experiment to see whether running and jumping hold up when the
level itself is a falling-blocks game played by someone else.

## Synopsis

An autopilot keeps dropping tetrominoes into a deep pit, steering them and
clearing rows as it goes. It does not care about you. You are the little guy
(the *monttu-ukko*, "pit guy") stuck at the bottom, and you have to get out.

- **Climb the stack.** Settled blocks and falling pieces are your platforms.
  As the autopilot clears rows, the floor under you keeps shifting.
- **Don't get crushed.** A piece landing squarely on top of you ends the
  round. A block that only clips your side just nudges you aside, and one
  that comes down low squashes you into a crouch until there's room to stand.
- **Fight back.** Kick a piece and it slides sideways until it hits
  something. The kick reaches high enough to catch a piece on its way down
  before it reaches you. Lean on a piece to shove it over a column, or run
  into it fast to shove it at once. Each kick throws the autopilot off its
  steering for a second.
- **Escape.** Climb over the rim and run clear of the edge onto the ground.
  Each escape lights a new star in the evening sky, and a new round begins.

Running builds up speed, turning around makes you skid, and the faster you go
and the longer you hold jump, the higher you jump.

## Controls

| Key | Action |
| --- | --- |
| ← / → | Move |
| Shift, X or J (hold) | Run |
| Space, ↑, W or Z | Jump (hold for a higher jump) |
| Ctrl | Kick |
| + / − | Speed up / slow down the pit clock |
| 0 | Reset the pit clock |
| P | Pause |
| R | Restart the round |
| Esc | Quit |

The pit clock sets how fast pieces fall and how quickly the autopilot moves
them. Your runner keeps the same speed whatever the clock is set to.

## Running

You need a Rust toolchain that supports edition 2024 (Rust 1.85 or newer).
On Linux, Bevy also needs a few
[system libraries](https://github.com/bevyengine/bevy/blob/main/docs/linux_dependencies.md).

```sh
cargo run --release                 # fullscreen
cargo run --release -- --windowed   # in a window
```

Run the tests with `cargo test --workspace`.

## How it's built

- `core/` is the `monttu_ukko_core` crate. It holds the board, pieces and
  rules, the autopilot, and the runner's physics, in plain Rust with no
  engine or graphics.
- `src/` is the [Bevy](https://bevy.org) front end. `sim.rs` turns key
  presses into input and runs the core in real time, and `graphics.rs`
  draws it.

Since this is a proof of concept, some parts are rough or missing. There is no
sound, and forcing a falling piece to turn (A/D) is in the core but switched
off in the front end.

## License

MIT. See [LICENSE](LICENSE).
