# Icebound

Icebound is a lightweight Rust third-person ice-skating time trial. It combines momentum, carving, an in-game grid editor, checkpoints, ghosts, replay analysis, local times and verified online leaderboards.

## Play with server-verified rankings

From the game directory, build the web client and start the Rust server:

```bash
rustup target add wasm32-unknown-unknown
python3 web/build.py
cargo run --release --locked --manifest-path server/Cargo.toml
```

Open **http://127.0.0.1:8080/**, choose a guest name and select **Skate Online**. Campaign and community finishes automatically submit only the input recording. The server uses its own maps, physics and clock, checks the gates and finish, then returns your verified time and best rank. A course card's **LEADERBOARD** button opens its **World** records: the server's top 100. Use the **Local** side tab for this browser's own times. Tick up to eight rows from either tab and select **Compare Replays** to draw them together. **R** refreshes the standings. During a run, **Online Ranks** still opens the top 100 with a **Watch** button per run. Choose **Local Only** to skip submissions in this tab.

The **Community** tab lists public courses on this server as cards, like **My Maps**. Anyone connected can skate them. Each published layout has its own verified world leaderboard. To publish, select **My Maps → New Map**, build your track, press **F5** and enter a name. Press **Tab** to skate it, collect all gates and cross the finish. Click **Publish Course → Verify & Publish**. If you finished before naming or saving the layout, return to the editor with **Tab** and save to bring up the same confirmation.

Local saves stay private until you confirm. The server checks the submitted map and replays your inputs at 120 Hz, then saves the course, creator and verified time in SQLite. A changed layout requires a new finish. Only the original guest profile can replace that course, using **Open Editor** on its Community card or the original local map. Clearing the guest cookie loses editing rights. The public version remains playable until a replacement passes verification. Publishing a changed layout starts a new leaderboard; runs on the previous layout are no longer listed.

After verification, **World Rank** shows your saved best's position out of all ranked guests on this server for the course, including those outside the top 100. A slower finish also shows where that attempt would place without replacing your best.

Each browser profile keeps a guest cookie. Renaming updates the displayed name, not the guest's times. Clearing cookies loses access to the guest. Names are not unique; this is not an account system. Best times and replay inputs are public to users of this server. Only faster times replace a best, and earlier submissions win ties. Scores are grouped by course, layout and rules version. Verification proves reproducibility, not human authorship or ownership of inputs.

The server listens only on loopback by default. Set `ICEBOUND_HOST` (for example `0.0.0.0`) to accept other machines; traffic is plain HTTP, so only do this on a trusted network. To test with two players use separate browser profiles. `ICEBOUND_PORT` changes the port; `ICEBOUND_DB` changes the SQLite path (default `icebound.sqlite3` in the working directory); `ICEBOUND_WEB` changes the web client directory (default `target/web`). Keep this file private and back it up with the server stopped. The browser's saved progression stays separate. Stop with Ctrl+C in the launching terminal. Rebuild the web client and restart the server together after physics changes.

## Play in a browser without rankings

Open `target/icebound.html` directly in a desktop browser with WebGL and WebAssembly. The file is self-contained. Press Enter to select the first course and hold W to start. Click the game for mouse capture if needed. Steering needs the mouse lock. Browsers may use the first Esc to release the pointer and pause; click to resume or press Esc again for the menu.

Campaign progress, settings, the editor's custom maps, and local records are stored in IndexedDB for this browser and origin, separately from the desktop game. Some browsers restrict storage on local files; serve the web build over HTTP for a consistent save location. **F6** downloads the latest run finished in this tab as JSON for the native verifier. Audio starts after a key or mouse gesture. Nothing is sent to a server.

To rebuild with Rust and Python 3:

```bash
rustup target add wasm32-unknown-unknown
python3 web/build.py
python3 -m http.server 8000 --bind 127.0.0.1 --directory target/web
```

Visit `http://127.0.0.1:8000/`. For static hosting extract `target/icebound-web.zip` together in one directory, with `index.html` as the entry point. Only the standalone `icebound.html` edition embeds the WebAssembly module for file-based play.

## Run on desktop

Building requires Rust (edition 2024), CMake and a C++ compiler. The bundled SoLoud backend plays synthesized sound effects and wind; the game still runs if no audio device is available.

```bash
cargo run --release
```

The game opens to the course-selection menu. Optionally choose a display name, open a specific saved map directly, or launch into the editor:

```bash
cargo run --release -- --name SKATER --map maps/custom.json
cargo run --release -- --editor
```

## Controls

| Input | Action |
| --- | --- |
| Mouse | Steer the blade and set the carve. The chase camera swings round behind you; moving the mouse up or down lowers or raises it. |
| `W` / `S` | Skate forward / brake. Only `W` without `S` starts the clock. |
| `R` | Restart the complete run |
| `B` | Respawn at the latest checkpoint |
| `V` | Replay the current or best run |
| `G` | Show or hide the best-run ghost |
| `L` | Open the local leaderboard |
| `H` | Show help |
| `F8` | Toggle sound |
| Left / Right arrows | Seek one second in replay overview or chase-cam playback |
| `F10` / `Esc` | Return to the main menu |
| `Tab` | Open or close the map editor |

## Racing

Steering is mouse-only. The A/Q and D/E ideal-rate turn keys are switched off by `KEYBOARD_TURNING` in `src/game.rs`.

Holding `W` keeps your momentum on the blade as you steer. If you let go of `W`, turn while coasting and then push off again, you only keep the speed that was already heading the new way: a 60-degree swing keeps half, and 90 degrees or more keeps none. This is rules version 5, so earlier verified times and replays are not ranked against it.

Hold `S` to lose 90% of your speed per second on ice and come to a stop without reversing. Braking takes priority over `W` and suppresses boost pads while held.

Cross **every amber gate in any order**, then cross a finish line. Skate through the opening in either direction; entering the tile or going around the posts does not count. A red finish stays locked until all gates are clear. If you cross early, come back and cross again after collecting the remaining gates. With no checkpoints, the finish is open immediately.

The minimap marks remaining gates in amber, cleared gates with mint rings, and finishes with squares. Each gate counts once per run, even if several have the same editor label. Gate notices show your split and, when available, the difference from the ghost at that gate. `B` returns you to the last newly collected gate without losing time or progress (the clock keeps running). `R` starts over. The results panel stays up until you choose another action.

The finish panel compares your time with your previous local best in seconds: green `-0.11` means you improved, red `+0.11` means you were behind, and neutral `0.00` means a tie.

After a campaign finish, click **Next Map** or press `Enter` to continue directly if this attempt earned bronze or better and the next course is unlocked. A slower finish can still unlock the next course in the menu. **View Replay** (`V`) compares your run with the fastest saved replay on this device, labeled **Local Record**, on the route map and as a ghost during chase-cam playback. If this run is the record, it appears once. **Retry** (`R`) restarts the current course.

## Main menu

- The campaign has 25 new courses in a 5-by-5 grid. Any finish unlocks the next course, subject to the row requirement. Rookie is open from the start; Sport, Pro, Elite and Master require **2, 5, 9 and 14** distinct medaled courses respectively. Bronze, silver and gold each count once per course. Progress comes from saved local bests, not custom runs.
- Use `Settings` to adjust mouse sensitivity, inverted vertical look, vertical field of view, sound volume, ghost visibility, the carve meter and fullscreen. Use the arrows or click `-` / `+`. `R` restores defaults. Changes save to `icebound-settings.json` in the working directory.
- Use `My Maps` to browse validated JSON maps saved under `maps/`.
- Each unlocked course card has a `LEADERBOARD` button, opening that exact map's local top eight (or its world records, with a `LOCAL` side tab, on a ranking server). Select up to eight rows, then use `COMPARE REPLAYS` to open them together.
- Locked cards hide the course and its animated background. Select one to see the unlock requirement. Open courses show their route and best medal. The finish panel celebrates the medal earned on that attempt and announces newly unlocked courses.
- Click `SKATE` or press `Enter` to start; `E` opens the selected map in the editor.

`W` provides starting speed up to 50 km/h. Carve at the ideal radius or use boost pads to reach up to 1,000 km/h. Holding `W` on a straight preserves that extra speed. Active movement locks immediately to the view/wish heading, so turning has no lateral drift. Changing mouse direction resets edge scrub immediately; only sustained extreme overshoot creates fast loss. Keep the white line in the green center of the carve meter. Left means too wide, right means too tight. Both ends fade through gold to red using the replay palette. Snow slows you down.

The ideal turn rate is 20% faster than the previous tuning at each skating speed, including the `Q` / `E` turn assists. Mouse sensitivity scales both axes independently of speed and window size. On desktop Linux the captured cursor is recentered before it reaches the window edge.

Most edges are open. Cutting across snow costs speed but can save distance. The minimap marks boost pads in cyan, raised ramps and decks in purple, and jumps in coral. Hit the high lip of a jump at speed to launch. You can steer in the air, but carving gains resume only on landing. Cross gates under the arch, not above it. Replays and ghosts preserve height.

Every replay stays in a pannable, zoomable top-down heatmap until chase-cam playback is requested. Drag to pan, use the wheel to zoom, and drag the timeline scrubber to move every run together. Click `CHASE CAM REPLAY` or press Space/Enter/F to start the recorded camera view from the scrubbed moment. Multiple selected runs draw together with numbered color outlines and a right-side color/time list, while the chase-cam comparison keeps non-primary runs visible as ghosts. The heatmap's left panel shows the course leaderboard: click a run to add or remove its line, up to eight. `L` hides or shows the panel. The curve is red where speed was lost and blends through amber to green where the skater created speed. `R` resets the heatmap view or returns from the chase cam to the heatmap; `Esc` returns to the main menu.

## Map editor

- Paint with the left mouse button and erase to snow with the right button.
- Click **Turns** (`4`) and pick any ice square in the 2x2, 3x3, 4x4 or 5x5 diagrams to place just that section. The **Full** buttons place whole sweeps (60, 100, 140 or 180 m radius). The single 90-degree corner is also available with `3`.
- Click **Straights** (`5`) for 1, 2, 3 or 5 cells of road, boosts, ramps, bridges and jumps. `Esc` or right click dismisses either picker.
- Individual sweep sections and multi-cell pieces preview at the pointer. Use `Q` / `E` to rotate the preview or `M` to mirror a curve, then click once to stamp it. A red preview won't fit. Empty space inside a sweep is left untouched. Erase individual cells with right click.
- **Start** and **Finish** stay on the main palette. Orange `!` markers flag missing requirements. Placing a start moves the previous start, leaving road behind. Rotate it to set the launch heading.
- `T` selects an uphill ramp, `Y` a bridge, `U` a jump. For an overpass, place a bridge between two ramps, rotate both ramp arrows toward the deck, and align the deck road with the ramps. The road underneath runs perpendicular to the deck. Jump ramps launch in the arrow direction.
- Use the visible `ROTATE LEFT` / `ROTATE RIGHT` buttons, or `Q` / `E`, to rotate the last hovered tile.
- The 90-degree corner auto-orients to neighboring road ends. Press `M` to mirror it after placement. Older bends remain playable in existing maps.
- Use `WALL MODE` in the toolbar, or press `V`, then click near a grid edge to place a barrier; right click erases it.
- Choose wall material with `F1`-`F4` or `Z`.
- Use `[` and `]` to choose the next gate label. Labels are for identification only. Rotate a gate or finish with `Q` / `E` to set the crossing line.
- Press `R` to select the next unused gate label.
- Press `F5` or `Ctrl+S`, or click `SAVE`. Enter a name (1–32 characters, including a letter or digit) and press `Enter` to save locally. `Esc` cancels.
- Press `F9` to reload it.
- Press `Tab` or `Enter` to validate and skate the map.
- Pan the large grid with middle-mouse drag or the arrow keys; use the wheel to zoom.
- Use the visible `WALL MODE`, `ROTATE LEFT`, `ROTATE RIGHT`, `FLIP`, `SAVE`, and `LOAD` toolbar buttons.

Built-in default maps are read-only. Choose `My Maps` and click `NEW MAP` or press `N` to create a blank editable custom course, or open a saved custom map.

Maps need exactly one start and at least one finish. Roads and gates are optional, but every gate you place must be crossed to finish. Make sure each opening is reachable. Each 40 m tile has a 20 m ice lane including its racing curbs. Snow outside the curbs slows you down, including on curves. Boosts, ramps, jumps, gate openings and both bridge levels follow the lane width. Solid, glass, and neon walls are independent segments on grid edges rather than full tiles.

Editor grids, menu previews, replay maps, and 3D floors share procedural textures with ice grain, striped curbs, dashed center lines, boost chevrons, gate lines, and finish checks.

## Records and ghosts

The 1,000 km/h update uses rules version 5 for ranked runs. Version 2, 3 and 4 stadium ghosts still play locally with their original physics, and medals and unlocks carry over. The eight fastest local runs per map are stored under `records/campaign-v2/` for campaign courses and `records/gates/` for custom maps. Legacy files directly under `records/` are left untouched. Press `1`-`8` in the in-race leaderboard to replay a run. Only current rules are accepted for ranking.

New runs store **inputs**, not positions. The game re-simulates them at 120 ticks per second to rebuild the ghost, gate splits, camera and heatmap. Seeking uses these rebuilt frames. In both replay views the primary skater's W and S lights show the recorded keys; LEFT and RIGHT show the combined mouse and assisted turn rate in degrees per second. Opposite turn keys cancel each other. Respawns keep elapsed ticks and gates, and do not draw a path across the teleport.

## Headless replay verification

Each finish also writes `replays/<map-id>-latest.json`, even outside the top eight. For example, finish First Light, then run:

```bash
cargo build --locked --release --no-default-features --bin icebound-verify
target/release/icebound-verify replays/summit-01-latest.json
# Or pass the same JSON on stdin:
target/release/icebound-verify < replays/summit-01-latest.json
```

This build needs no window, audio or game files. Exit code 0 returns `{"result":{"gates":1,"hz":120,"map_id":"summit-01","rules":5,"seconds":127.66666412353516,"ticks":15320},"verified":true}` for a recorded run. Rejections return `{"verified":false,"error":"..."}` and a nonzero exit code. Rank by **ticks**, not display rounding. The same verifier is available to Rust callers as `icebound::race::verify(&bytes)`. Nothing is uploaded automatically.

The JSON contains `rules`, `map_id`, a `layout` compatibility tag, pre-start `aim` and `inputs`. Each input is `[repeat_count, {"keys":[W,S,left,right],"look":[yaw,pitch],"respawn":false}]` with boolean keys. Angles are integer microradians; `aim` is relative to spawn, `look` is per tick after sensitivity but before assists. Pausing generates no ticks. Change the rules version whenever the physics or input format changes.

The verifier uses only its own built-in campaign layouts and spawn state. It checks input ranges, version and layout, simulates every tick, and requires the final tick to cross the finish after every checkpoint. Submissions are limited to 6 MiB and 72,000 ticks (10 minutes). Local playback also supports matching custom layouts and runs up to one hour. The standalone verifier has no network listener; the ranking server calls the same Rust verification module.

## Validation

```bash
cargo fmt --check
cargo test
cargo clippy --all-targets -- -D warnings
cargo check --release
```
