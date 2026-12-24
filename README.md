# Aether Isles

A Bevy workspace for the game described in `BRIEF.md`. Gameplay capabilities live in reusable library crates; executable games only compose plugins and add scenario-specific setup.

## Voxel coordinates

One block is 25 cm on each side. Shipwright and Sandbox show the local integer coordinates of block centres. Four steps along any axis cover one metre. Faces sit half a unit from the centre. The workshop grid marks every block and highlights metre intervals.

The harbour and ship generators expand each original 50 cm cell at `p` into eight cells from `2p` through `2p + (1, 1, 1)`. The starter library already contains 25 cm cells. Runner keeps route distances and physics in metres and converts its terrain to four cells per metre before meshing and water simulation.

## Prerequisites

- Current stable Rust, including the `wasm32-unknown-unknown` target
- `wasm-bindgen-cli` matching the version in `Cargo.lock` for browser packaging

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.127 --locked
```

## Native

Build every executable so the lobby can find them, then run the lobby:

```sh
cargo build --workspace
cargo lobby
```

Run the game directly with:

```sh
cargo runner
cargo sandbox
```

Run the voxel ship editor directly with:

```sh
cargo shipwright
```

Run the fabric and rope physics demo with:

```sh
cargo fabric-rope-demo
```

## Browser

For development, run the browser host with autoreload:

```sh
npm run dev:web
```

It serves `http://localhost:8080/`, watches the Rust workspace, web host files,
and copied assets, then rebuilds and refreshes connected tabs after each successful
change. Use `AETHER_WEB_PORT=3000 npm run dev:web` (or `-- --port 3000`) to choose
another port.

For a one-off production-style build:

```sh
./scripts/build-web.sh
python3 scripts/web-dev-server.py --directory dist --port 8080 --no-reload
```

Open `http://localhost:8080/`. The sandbox has the stable route:

```text
/game/sandbox/
```

The voxel ship editor has the stable route:

```text
/game/shipwright/
```

### Skyforge sandbox

Click the viewport to capture the mouse. **Esc** releases it.

- **WASD** walk, **Shift** crouch, **R** or **Ctrl** run.
- **Space** jumps. Hold it while descending to glide. Double-tap it to
  toggle flight, then use **Space** and **Shift** to ascend and descend.
- Hold **F** on a block within 36 units to grapple and swing. Release to launch.
- **E** opens the inventory. Select a hotbar slot with **1–9**, then click
  an item to assign it. Close with **E** and click the scene to resume.
  Scroll or use the number keys to change the active slot.
- Left-click removes, right-click places and middle-click picks a block.
  Building has an eight-block reach. Contact through faces connects blocks.
- Cut the wooden block in the starting pillar. The upper brick becomes an
  independent object. Aim at a face and press **G** to move its object one
  grid unit outward, or **Shift+G** to move inward. Detached pieces stay
  suspended. Placing blocks extends the targeted object. Touching a separate
  object does not weld it. Edits last until you reload the level.

On touch screens, drag the scene to look and use the on-screen movement and
action buttons. Tap a hotbar slot to select it; use **Inventory** to assign
blocks and close the inventory. Hold **Crouch / down** with **Move object** to
move an object inward.

### Skyway Runner

Skyway Runner at `/game/runner/` follows a 238 m route across six voxel islands.
The trail uses the shared terrain atlas, and the explorer’s compass cape runs on the fabric solver.
The explorer jumps automatically at each edge. Collect purple crystals, and
dodge or jump over the swinging boulders. A hit returns you to the start of
that island. Finishing the course starts another run and refills the crystals.

The fabric and rope lab is available at `/game/fabric-rope-demo/`.

Fabric and rope controls: A/D moves the right anchor, W toggles wind, X cuts a rope, T tears a fabric connection, 1–3 compare tile orientation treatments, P pauses, N single-steps, and R resets the canonical scene.

Runner controls: Left/Right Arrow or A/D changes lane and Space jumps. While airborne, Space toggles the glider on or off. Jump near a glowing anchor and hold F or E to attach the rope; release to launch with your swing momentum. Mobile offers on-screen steering, jump/glide, and swing buttons. It also supports horizontal swipes, swipe-up for jump/glide toggle, and touch-and-hold on the scene for the rope.

The browser build is a single-page host. `lobby_web` contains the shared Bevy engine and all game plugins; `web/lobby-loader.js` preloads and instantiates that engine while the lobby is visible, then selects one game plugin on click without reloading the document. Game URLs are updated with the History API, and `web/games.json` declares each game's plugin dependency and assets. The generated route aliases allow direct refreshes of `/game/<name>/` to return to the same shell.

### Shared skybox

Shipwright, Skyway Runner and Skyforge use a world-aligned Bevy skybox. The cloud
deck is baked offline into six 1024 × 1024 faces, stacked in WebGPU order
(+X, −X, +Y, −Y, +Z, −Z). Shipwright adjusts brightness with the day cycle.

To regenerate `assets/textures/sky/aether-sky.png` from the workspace root,
run `cargo run --release -p aether_voxel_render_tests --example sky`.
Run `cargo test -p aether_voxel_render_tests --test skybox` to check the
dimensions and continuity of all twelve edges.

### Shipwright controls

Shipwright opens in **Sky Harbor** with the island and Cloudrunner in
Object Mode. Use **I** or the level menu to switch to the Workshop and
back. Both levels share the ship. The [harbor concept](design/skyship-building-tool/harbor-island.png)
inspired the island.

- **Hierarchy** — Click a group or entity in the tree, or click a visible
  voxel in Object Mode to select its owner. Click the breadcrumb to move
  up a level. Double-click a tree row or press **F** to frame the selection.
  Drag the edges of the sidebar, Details or Library to resize them.
- **Details** — Rename the selection or choose another parent in the
  same hierarchy. **+ Add → Voxel group** organizes cells sharing the same grid.
  **Entity group** contains independently positioned and rotated objects.
  Right-click a voxel Library card and choose **Add as free entity** for
  an independent copy. Use the parent dropdown to organize objects.
- In Edit Mode use **G** to translate or **R** to rotate. Drag an axis handle
  for a live preview. Drag away from the handles to orbit. Grid edits snap to whole cells and quarter turns.
  Free objects use continuous transforms. Press **Esc** to leave the gizmo.
  **F** also updates camera clipping. **Shading → Reset shading** clears debug views.
- For cloth or rope, choose the active ship or island, then **+ Add**.
  Set tile columns and rows (rope uses the first number for node count).
  Choose **Fabric** or **Rope** and click two distinct voxel faces on that body.
  The clicks pin the top corners or the two ends. Select the fabric and open
  **Fabric Editor**, choose a color and drag across the grid. The top row
  corresponds to the pinned edge. Use **Dynamic** beside Shading to start or stop
  simulation and change wind speed or gravity. Wind also bends foliage and
  grass in the harbor, including while rigid and fabric simulation is stopped. **Details** sets collision,
  Static or Dynamic motion, thickness, gap ratio, damping and individual
  wind and gravity scales. A gap of 0.1 leaves 10% of each span open.
  Flexible assets retain these five numeric settings in the Library.
  Cloudrunner’s sail, lines and free iron anvil start in Dynamic mode.
  New objects start Static with collision enabled.
- **Tab** toggles Edit Mode for the current selection. Choose the root to
  work across a whole ship or island. Select a smaller branch to restrict
  picks to its members. **Drag** to orbit, **middle-drag** or **Shift-drag**
  to pan and **scroll** to zoom. **H** hides the workspace.
- **A** activates Build. Choose a material from the bottom strip. Click a
  face to add a block with the source voxel’s local axis. **Alt + left-click** cycles
  that axis through X, Y and Z. **Shift-click** in Build or hold the right
  mouse button on a voxel for one second in either edit tool to remove it.
  In the harbor, placed water and foam act as sources: water flows downward
  first, then spreads over support. Flow loses one tenth of a block per step;
  falling flow appears as foam and stops when its level reaches zero.
- **S** activates Select. Click the first voxel, then **Shift-click** a
  second voxel to select a line, or **Shift+Space-click** to select the
  occupied cells in the box between them. **Ctrl-click** toggles membership.
  Details can paint, rotate, delete or move selected voxels into a new entity.
  **Esc** clears the voxel selection or cancels placement.
- **Ctrl+S** or **Save selection** captures the selected voxels, or the
  focused hierarchy branch when no individual voxels are selected. Click
  a Library card and then a surface in a compatible body to stamp a new
  entity. Placement replaces overlapping cells. **Ctrl+Z** and
  **Ctrl+Shift+Z** undo and redo voxel edits per body, including a whole
  stamp in one step.
- **Shading** controls wireframe (**W**), surface diagnostics (**B**),
  ambient occlusion and ship texture maps. **Light** sets the time of day
  or runs the cycle. The harbor uses baked terrain shading with time-of-day
  tinting. **M** in the Workshop toggles the material samples.

### Self-hosted Library

Run `pnpm run dev:web` for development. To serve an existing web build,
run `python3 scripts/web-dev-server.py --directory dist --port 8080 --no-reload`.
The web editor uses the same origin at `/api/library`. The desktop client uses
`AETHER_SERVER` (default `http://127.0.0.1:8080`). A static file server alone
cannot save or list assets.

Keep `library/` outside the web root on a persistent volume. Override its path
with `AETHER_LIBRARY`. The `code/` subdirectory holds shared JSON prefabs,
including the seven checked-in starters. The `user/` subdirectory holds
private assets by account. **Copy** on a user card writes a separate shared
file without removing the private original. Commit shared files through the
normal Git workflow. The server never pushes changes.

The default development identity is shared by loopback clients only.
For network use, set `AETHER_AUTH_PROXY=1` and place the loopback server
behind a local authenticated HTTPS reverse proxy. Preserve Host, remove
client-supplied X-Authenticated-User and set it to the verified account ID.
Set `AETHER_PUBLISHERS` to comma-separated IDs allowed to copy into code.
Route both the web build and API through the proxy. Use a request body limit
of 32 MiB. The native client defaults to local development and does not
implement an interactive proxy sign-in flow.

Save individual assets with **Ctrl+S**. Voxel branches flatten into cells
with materials and grain axes. Cloth and rope templates retain their tile
materials and node counts and ask for fresh pins on placement. Level layout,
group transforms and live simulation state last for the session. Native VOX
import and export remain separate.

| Key | Ship material | Key | Ship material |
| --- | --- | --- | --- |
| 1 | Wooden plank | 7 | Stone wall |
| 2 | Natural stone | 8 | Brick wall |
| 3 | Grass | 9 | Tree trunk |
| 4 | Iron | 0 | Branch |
| 5 | Glass | - | Reinforced wood |
| 6 | Dirt | = | Reinforced stone wall |
| C | Navy canvas | Shift+G | Brass |
| V | Aether crystal | L | Lantern |
| T | Rope | | |

The Workshop samples include 2×2 and 3×3 trunk cuts, grass over dirt and iron. See
[Connected voxel surfaces](design/voxel-shading/connected-surfaces.md) for
the legend, material rules and authoring workflow.

Generate the deterministic voxel-shading review gallery with:

```sh
./scripts/render-voxel-gallery.sh
```

The command renders every predefined construction and writes labeled PNGs, a contact sheet, metrics, and a browsable index to `target/voxel-render-gallery/`. Open `target/voxel-render-gallery/index.html` to review the result.

## PBR texture authoring

Rebuild the current walnut maps from the checked-in albedo with
`cargo run -p aether_voxel_render_tests --example wood_maps`. Run from
the workspace root, then rebuild the web bundle. The gallery and Shipwright
both use the files in `assets/voxel_materials/wooden_plank/textures/walnut/`.

The optional project-local ComfyUI toolchain is pinned and documented in
[`tools/comfyui`](tools/comfyui/README.md). Install it, start its API, and rebuild
the legacy decorated atlas and shared end grain with:

```sh
tools/comfyui/setup.sh
tools/comfyui/start.sh
# In another terminal:
scripts/generate_tech_maps assets/voxel_materials/wooden_plank
```

Reviewed maps live beside their prompt, source candidate, workflow, generation
manifest, tiled preview, and validation report under
`assets/voxel_materials/wooden_plank/`. ComfyUI itself, model weights, caches,
and scratch output remain ignored.

With the web server running, execute the browser smoke test with:

```sh
npm install
npm run test:browser
```

For GitHub Pages under a repository path, pass the deployment prefix explicitly:

```sh
./scripts/build-web.sh --prefix /aether-public
```

## Web deployment

Every push to `main` builds the single-page web distribution and publishes it to [`michaelpixelscoder/aether-public`](https://github.com/michaelpixelscoder/aether-public). The workflow is [`.github/workflows/deploy-pages.yml`](.github/workflows/deploy-pages.yml).

One-time repository setup:

1. Create a fine-grained GitHub token with access to `michaelpixelscoder/aether-public` and `Contents: Read and write` repository permission.
2. In this repository, open **Settings** > **Secrets and variables** > **Actions**, select **New repository secret**, name it `AETHER_PUBLIC_REPO_TOKEN`, paste the token, and select **Add secret**.
3. In `aether-public`, enable GitHub Pages with the `main` branch as the source and the repository root as the folder.

After setup, pushes to `main` replace the public repository contents with the newest `dist` output. Until the secret is configured, the workflow still verifies the web build but skips publication. The public Pages URL is normally `https://michaelpixelscoder.github.io/aether-public/`.

## Adding a game

1. Add its game crate under `games/` and register it in the workspace.
2. Expose a public `configure(&mut App)` function from its library and keep its binary wrapper for desktop use.
3. Add its plugin and required assets to `web/games.json`.
4. The shared browser host will include the plugin and select it from the manifest at runtime.

The duplicated lobby catalog is deliberately tiny for now. Once several games exist it should move to a shared data file consumed during both builds.


## Repository structure

This repository is also the working knowledge base for the business:

```text
aether/
├── initiatives/  Active directions, specifications, and delivery tracking
├── stories/     Factual observations and experiences from the field
└── thoughts/    Explorations, hypotheses, and possible solutions
```

Each area has its own guide and template. Use lowercase kebab-case names so folders and files remain easy to search and automate.

- A **story** records what happened or what was observed. It should distinguish evidence from interpretation.
- A **thought** explores what something could mean, how a problem might be solved, or what might happen next.
- An **initiative** is a direction chosen for active work. It defines a measurable outcome and follows the work through implementation and iteration.
- An **actor** records what is known about a real person or organization and the relationship with them.

A story can inspire one or more thoughts. A validated thought can become an initiative, and an initiative's releases can produce new stories and corrections. Any of these may identify actors to interview or serve. Link related records rather than duplicating their contents.
