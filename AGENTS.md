# Start here (for AI agents and new contributors)

Split-screen couch co-op for The Sims 4 in a single running game. Two parts work together: a Rust library that draws the second view, and a Python script inside the game that knows the Sims.

## Layout

| Path | Role |
|---|---|
| `src/` | The loader: sits beside `TS4_x64.exe` as `dxgi.dll` and passes everything on to Windows' own |
| `logic/src/` | The working part (`logic.dll`), can be replaced while the game runs |
| `couch.py` | Runs in the game's own Python: Sims, menus, actions, needs |
| `words.py` | Builds a word table from the player's own installed game |
| `pads/` | Two simulated controllers for testing |

Inside `logic/src/`: `twin.rs` second camera, `join.rs` puts both halves together, `play.rs` controllers and cameras, `ui.rs` and `paint.rs` what is drawn on top, `mouse.rs` the game's own screens by controller, `ps.rs` PlayStation controllers, `link.rs` the memory shared with `couch.py`, `body.rs` where a Sim is on the picture. `search.rs` and `spot.rs` are tools for finding things after a game update.

## How it fits together

1. The game draws player 1 and player 2 in turn, one whole picture each.
2. `twin.rs` hands the renderer a second camera on every other picture. It finds the place in the game by a byte pattern, and the game's code is not changed.
3. `join.rs` keeps the middle of both pictures and shows them side by side.
4. `couch.py` writes positions, needs and menus into shared memory, and reads the players' choices from it.

## Rules

1. **One legally owned game, started normally.** Nothing here may touch the launcher, the licence check or `Activation64.dll`. Changes that try to will be refused.
2. **No EA files in this project.** The word table is made on each player's own PC.
3. Two players never control the same Sim. A Sim who is away stays selected; the player can plan actions or switch to a free Sim.
4. The game's Python is version 3.7.
5. The camera pattern can change with any game update. If it isn't found, the mod must stay out of the way and say so.

## Building

`cargo build --release` on Windows gives the loader, `cargo build --release -p logic` the working part. At run time everything lives in `%USERPROFILE%\SimsCouch`.

## Known gaps

- No installer
- Real controllers and the PlayStation button signs are untested in the game
- Long sessions, leaving and rejoining, and two floors need more testing
- The message shown after a game update breaks the mod is written but untested
