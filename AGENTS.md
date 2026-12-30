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

Inside `logic/src/`: `twin.rs` second camera, `join.rs` puts both halves together, `play.rs` controllers and cameras, `ui.rs` and `paint.rs` what is drawn on top, `mouse.rs` the game's own screens by controller, `ps.rs` PlayStation controllers, `desk.rs` keyboard and mouse of player 1 (the hooks in `mouse.rs` keep them from the game while the split screen is on), `link.rs` the memory shared with `couch.py`, `body.rs` where a Sim is on the picture. `thumb.rs` reads the little pictures of things from the game's own files on the player's PC (never copy those pictures into this project). `fx.rs` lets the nearer player decide which of the game's effects (splashes, smoke) run; without it the game restarts them with every picture and they pile up by the thousand. `floor.rs` gives each half its own floor of the house by calling the game's own "show this floor" before each picture (main thread only; about 3.5 ms, only while the players are on different floors). `search.rs` and `spot.rs` are tools for finding things after a game update.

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

- **For players:** `python tools/release.py` builds both files, keeps folder names of your PC out of them, and packs the zip into `dist/`. They go into `Game\Bin` as `dxgi.dll` and `couchcoop.dll`.
- **For development:** build the loader with `cargo build --release --lib --features dev` and the working part with `cargo build --release -p logic --features dev`. This loader takes the working part from `%USERPROFILE%\SimsCouch\logic.dll` and loads it again whenever that file changes, while the game runs.

With `dev`, a file `run.py` in `%USERPROFILE%\SimsCouch` is run once inside the game's Python and its output lands in `ran`. Errors of `couch.py` land in `errors.txt`, everything else in `log.txt`.

`pads.exe` makes two simulated controllers, steered by the file `pads` in the same folder. With a file `one` there is only one controller, with a file `ds4` the second is a PlayStation 4 pad.

## Good to know

- Steam turns the buttons of PlayStation controllers into keys (Options and circle become Esc). `mouse.rs` keeps those out while such a controller is connected.
- Steam's messages make Windows rewrite the function table of the graphics channel. `tables::again()` puts our functions back.
- The game shows its picture from helper threads at times. Call the game's own functions only from the camera's place (main thread), never from there; that crashed the game.
- The clock's `UI_MODAL` requests tell which of the game's windows are open; build mode is the one with `Build Buy` in its name.

## Known gaps

- The cards `simology`, `groups`, `group` and `business` in `couch.py` were written from the game's own scripts and checked against stand-ins, not yet in the game
- Real controllers are untested; so are the EA app version, basements and several hours in a row
- The message shown after a game update breaks the mod was only tested by pretending (a file `oldcam` in the `SimsCouch` folder, `dev` build)
