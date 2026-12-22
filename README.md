# Aether Isles

A Bevy workspace for the game described in `BRIEF.md`. Gameplay capabilities live in reusable library crates; executable games only compose plugins and add scenario-specific setup.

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
python3 -m http.server --directory dist 8080
```

Open `http://localhost:8080/`. The sandbox has the stable route:

```text
/game/sandbox/
```

The voxel ship editor has the stable route:

```text
/game/shipwright/
```

Controls: WASD to move, Space/left Shift to move vertically, and hold the left mouse button while moving the mouse to look.
The lane runner is available at `/game/runner/`.

The fabric and rope lab is available at `/game/fabric-rope-demo/`.

Fabric and rope controls: A/D moves the right anchor, W toggles wind, X cuts a rope, T tears a fabric connection, 1–3 compare tile orientation treatments, P pauses, N single-steps, and R resets the canonical scene.

Runner controls: Left/Right Arrow or A/D changes lane and Space jumps. While airborne, Space toggles the glider on or off. Jump near a glowing anchor and hold F or E to attach the rope; release to launch with your swing momentum. Mobile supports horizontal swipes, swipe-up for jump/glide toggle, and touch-and-hold for the rope. Sandbox controls remain WASD, Space/left Shift, and hold-left-mouse look.

The browser build is a single-page host. `lobby_web` contains the shared Bevy engine and all game plugins; `web/lobby-loader.js` preloads and instantiates that engine while the lobby is visible, then selects one game plugin on click without reloading the document. Game URLs are updated with the History API, and `web/games.json` declares each game's plugin dependency and assets. The generated route aliases allow direct refreshes of `/game/<name>/` to return to the same shell.

### Shipwright controls

Shipwright opens on Cloudrunner, a fully editable skyship. Press **H** for
an unobstructed view. **New** starts from a single block and resets the camera.

Click an exposed face to add the selected block. The new voxel copies the
clicked voxel’s local axis, even across materials. Hold **R** and click to
cycle that voxel through X, Y and Z. **Shift-click** removes it. Undo with
**Ctrl+Z** and redo with **Ctrl+Shift+Z**. Drag to orbit, Shift-drag to pan
and scroll to zoom.

| Key | Material | Key | Material |
| --- | --- | --- | --- |
| 1 | Wooden plank | 7 | Stone wall |
| 2 | Natural stone | 8 | Brick wall |
| 3 | Grass | 9 | Tree trunk |
| 4 | Iron | 0 | Branch |
| 5 | Glass | - | Reinforced wood |
| 6 | Dirt | = | Reinforced stone wall |
| C | Navy canvas | G | Brass |
| V | Aether crystal | L | Lantern |
| T | Rope | | |

Press **M** to compare the 2×2 and 3×3 trunk cuts, grass over dirt, iron
and the other material samples. Press **M** again to return to the ship. Press
**B** to inspect axes and borders or **H** to hide the editor panels. See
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
