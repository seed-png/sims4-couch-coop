# The Sims 4 Couch Co-op

![The Sims 4 Couch Co-op: split screen for two players on one PC](docs/cover.jpg)

Split-screen for two players on one PC, in one running game, each with their own Sim. Player 1 uses a controller or keyboard and mouse, player 2 uses a controller.

**Tested on** one PC (Ryzen 7 7800X3D, Radeon RX 7900 GRE, 32 GB RAM) with the Steam version of The Sims 4, 1.130.87.1020, at 2560x1440. It has been played with real controllers on a TV; the menus from 0.2.0 and keyboard and mouse from 0.3.0 were tested in the game with simulated input. Tell us how it goes for you.

![Two players in one house](docs/split.jpg)

| | |
|---|---|
| ![The wheel menu](docs/wheel.jpg) | ![Skills](docs/skills.jpg) |
| ![Inventory and relationships while the game runs](docs/cards.jpg) | ![The pause menu](docs/pause.jpg) |
| ![One player downstairs, one upstairs](docs/floors.jpg) | ![Time, speed and money in one bar, with the goals of the story mod](docs/bar.jpg) |

## What it does

- Left half for player 1, right half for player 2. Each half has its own camera, follows its own Sim and shows the floor that Sim is on.
- Time, game speed and money stand in one bar at the top middle, for both players.
- Point and click with the left stick, as you would with a mouse.
- Player 1 can swap between controller and keyboard and mouse at any time. What you touch is what counts, and the button hints change with it.
- Each player sees their Sim's needs, mood and action queue, and gets their own menus and questions from the game.
- Inventory, skills, career, relationships, aspiration, Simology, social groups, owned businesses and phone open in your own half while the game keeps running. Use an item, call or invite somebody, start a gathering, or open and close your business right from there.
- Social groups (needs Get Together) and owned business (needs Get to Work, Dine Out, Cats & Dogs, For Rent or Businesses & Hobbies) are only in the wheel if you have a pack for them.
- Build and buy, the travel map and the game's full pages use the whole screen. Only the controller of the player who asked works in them, and the game waits meanwhile.
- Look at another floor or change the walls without pausing.
- Two players can never have the same Sim. If your Sim leaves for work, they stay yours: plan what they do when they are back, or switch to a Sim who is free.
- Plays the story mod [Get A Life!](https://github.com/seed-png/sims4-get-a-life) for two: each player's goals stay in their corner of the screen.
- Alone? With one controller the mod gives you the whole screen.

## What you need

- The Sims 4 on Windows, bought and installed normally, and up to date
- One controller, Xbox or PlayStation, if player 1 uses keyboard and mouse; two if you both want one
- A household with at least two Sims

## Setup

1. **Back up your saves.** Copy the folder `Documents\Electronic Arts\The Sims 4\saves` somewhere safe. If your Documents folder is in OneDrive, look there.
2. Close the game. Download the newest zip from the [Releases](https://github.com/seed-png/sims4-couch-coop/releases) page and unpack it.
3. Open the game's folder. In Steam: right-click The Sims 4 > Manage > Browse local files. Then go to `Game\Bin`, where `TS4_x64.exe` is.
4. Copy the two files `dxgi.dll` and `couchcoop.dll` into that folder. If there already is a `dxgi.dll`, stop: another add-on uses that name. If it's ReShade, see [With ReShade](#with-reshade).
5. Start the game as usual. In Game Options > Graphics, set Display Type to **Windowed Fullscreen**.
6. Connect the controllers and load your household. **Player 1 presses Menu (≡)**, then **player 2 presses Menu (≡)**. On PlayStation controllers that is Options.
   With only one controller: press Menu (≡) on it. The game asks who has this controller. Choose **Player 2**, and player 1 plays with keyboard and mouse.

You don't have to turn on script mods, and nothing goes into the Mods folder.

### With ReShade

ReShade is a `dxgi.dll` too, so our mod comes with a second file that ReShade loads for you.

1. If our `dxgi.dll` is in `Game\Bin`, delete it. Then install ReShade for `TS4_x64.exe`, with DirectX 10/11/12.
2. Copy the two files from the folder `Only with ReShade` into `Game\Bin`.
3. Open `ReShade.ini` in `Game\Bin` with Notepad. Find the lines below and change them, or add them at the end if they aren't there:

```ini
[PROXY]
EnableProxyLibrary=1
ProxyLibrary=couchcoop-reshade.dll
```

Color effects work on both halves, and our menus stay clear of them. Leave out effects that mix several frames, such as motion blur or temporal smoothing (TAA): they blend the two players' views into each other. Effects that use depth, such as background blur, are not tested. We tested with ReShade 6.9.1 on Steam.

**Sitting on the couch?** Make the game's own menus larger: Game Options > Accessibility > UI Scale. That also makes the build and buy catalog much easier to use with a controller.

**To remove it:** close the game and delete the two files from `Game\Bin`. The folder `SimsCouch` in your user folder holds a log and a list of texts from your game; you can delete that too.

**To update it:** close the game and replace the two files.

## Controls

The signs on the screen change to the PlayStation ones by themselves.

### In your half

| Xbox | PlayStation | What it does |
|---|---|---|
| Left stick | Left stick | Move the pointer |
| D-pad up / down | D-pad up / down | Look at the floor above or below, only in your half |
| D-pad left / right | D-pad left / right | Walls down or up, for both players |
| A | ✕ | Use what you point at, or walk there. Hold it on the floor for the menu of that spot |
| B | ○ | Take back the last order. Hold it to stop everything |
| X | □ | Needs wheel: pick one and your Sim takes care of it |
| Y | △ | Main wheel: inventory, skills, career, relationships, aspiration, Simology, social groups, owned business, phone, map, build and buy |
| LB / RB | L1 / R1 | Change to another free Sim |
| Right stick | Right stick | Turn and tilt the view |
| LT / RT | L2 / R2 | Zoom |
| Right stick press | Right stick press | Back to your Sim and their floor |
| Left stick press | Left stick press | Next game speed (or point at a speed button at the top and press A / ✕) |
| Menu | Options | Join, pause |
| View | Share | Pause menu: resume, build and buy, map, full game screen, save, options and exit |

In a wheel, point with the left stick or step with the D-pad. A picks, B closes.

Player 2 leaves with the last entry of the main wheel. A player whose controller is gone for 25 seconds leaves too, and the other one gets the whole screen.

### Keyboard and mouse (player 1)

![Player 1 with the mouse on the left, player 2 with a controller on the right](docs/keyboard.jpg)

| Key or button | What it does |
|---|---|
| Mouse | Pointer, in your half |
| Left click | Do something with what you point at, or walk there |
| Right click | Cancel the last thing in the queue, or go back in a menu. Held: stop everything |
| Hold right or middle button and move | Turn the view |
| Wheel | Zoom, or scroll in a list |
| W A S D or arrow keys | Move the view |
| Enter | View back to your Sim |
| E | Main wheel |
| Q | Needs |
| Space | Change Sim |
| Page Up, Page Down | Look at another floor |
| Home, End | Walls up, walls down |
| P | Pause |
| 1, 2, 3 | Speed |
| Tab or Esc | Pause menu |

In build and buy, on the map and in the game's full pages, keyboard and mouse work as always. Tab goes back to the split screen; on the map and in full pages Esc does too.

### In the game's own screens (build and buy, map, and so on)

| Xbox | PlayStation | What it does |
|---|---|---|
| Left stick | Left stick | Mouse pointer |
| A | ✕ | Click. Hold to drag |
| X | □ | Right click |
| B | ○ | Close the window, or let go of what you carry |
| D-pad left / right | D-pad left / right | Turn the view |
| D-pad up / down | D-pad up / down | Floor up or down |
| LB / RB | L1 / R1 | Turn what you carry, or the view |
| Right stick | Right stick | Move the view |
| LT / RT | L2 / R2 | Zoom |
| View | Share | Back to the split screen |

## Known limits

- Both players are always on the same lot, because the game only runs one at a time. When one travels, choose who comes along.
- Build and buy, the map and the game's other pages use the whole screen, one player at a time.
- After an update of The Sims 4 the split may not work until the mod is updated. The game then runs as usual and says so once.
- While the players are on different floors the game runs slower: about 108 instead of 185 pictures a second on the test PC, shared by both halves.
- The lists for Simology, social groups and owned businesses are new in 0.4.0 and were not yet tried inside the game. Making or changing a group or a business still needs the game's own page (Pause menu > Full game screen).
- Untested: expansion and other packs (their items may show a plain box instead of a picture), the EA app and Epic versions, other game versions, basements, long evenings, laptops and slower PCs.
- The older DirectX 9 version of the game doesn't work with it.

## If something goes wrong

Please [open an issue](https://github.com/seed-png/sims4-couch-coop/issues) and tell us your game version, your controllers and what you did just before. The file `log.txt` in the folder `SimsCouch` in your user folder helps. Look through it before you post it: it can contain folder names from your PC.

If the game doesn't start at all, delete the two files from `Game\Bin` and everything is as before.

## Helping

Improvements are welcome, see [CONTRIBUTING.md](CONTRIBUTING.md). Every change is reviewed before it goes in. If you work with an AI agent, let it read [AGENTS.md](AGENTS.md) first.

This is a fan project, not connected to EA or Maxis. No game files are included.

---

From the maker of [PortalOwl](https://portalowl.com), a remote play app for Android.
