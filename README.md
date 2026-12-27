# The Sims 4 Couch Co-op

Split-screen for two players on one PC, each with their own controller. Work in progress and currently paused: not released yet.

- `couch.py`: the part that runs inside the game's own script system
- `src/`, `logic/`: the part that draws the second view and reads the controllers (Rust, Windows)
- `pads/`: simulated controllers for testing
- `words.py`: builds a word table from the player's own installed game; that table must never be added here

Tested so far on one PC only, with the Steam version.

This is a fan project, not connected to EA or Maxis. No game files are included.

There is no installer yet, so there are no setup steps for players either. Both come with the first release.

## Helping

Improvements are welcome, see [CONTRIBUTING.md](CONTRIBUTING.md). If you work with an AI agent, let it read [AGENTS.md](AGENTS.md) first.

---

From the maker of [PortalOwl](https://portalowl.com), a remote play app for Android.
