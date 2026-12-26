# Harbor performance guide

## Read a live frame

Press **F3** in Shipwright or Sandbox. In the editor, **Shading → CPU profile & currents** also opens the panel and draws sampled gold arrows along the island current. Arrows show local direction transformed into the scene. Their length is fixed. An enclosed lake should stay still. The flow counter includes planned cells ahead of the visible front.

The rolling window contains up to 120 frames. Toggle twice to clear it before an experiment. Mean includes zero for frames when a scope didn't run. Peak is the largest total in a single frame. Runs counts frames entering a scope, including cheap early returns. Frame interval measures elapsed real time between frames, including waits. CPU rows measure wall time spent inside named functions. Some scopes nest or overlap, so adding every row can double count work. In particular, Sandbox mesh rebuilding includes its water solve. In Shipwright, mesh.terrain and mesh.water are children of mesh.chunks or mesh.island. GPU execution, device uploads, browser overhead and presentation need a separate capture.

## How a frame works

Shipwright owns an editor hierarchy and a voxel map per root. Parts can carry independent voxel grids or a simulation graph. Play mode lends the root maps to the shared Sandbox systems for the gameplay step, then writes transforms, splits and edits back. The island field is shared by reference. Sandbox uses the same gameplay code directly on its grids.

| Trigger | CPU scopes | What happens |
| --- | --- | --- |
| Create the harbor | scene.generate, mesh.island, mesh.ship, mesh.entities | Generate terrain and objects, then bake surfaces and modeled parts. These costs can recur on edits or display mode changes. |
| Edit mode | editor.pick, editor.actions, editor.edit, ui.editor | Ray casting, commands, voxel changes and drawing the editor controls. |
| Play or reset | play.transition | Save or restore the editable state and create or remove gameplay proxies. |
| Play frame | vehicles.scan, physics.vehicles, player.move, player.edit, play.writeback | Rebuild control buses on changed grids. Compute support and current, advance vehicles in 120 Hz steps, move the player and apply edits. Unpiloted craft can still simulate. |
| Water or nearby terrain changes | water.solve | Update the source index, propagate through empty cells and derive currents. Dry edits skip this step. Only the exposed outlet lip drains. Flat source interiors have zero current. Waterfalls accelerate downward. Generated water has arrival times and stays outside editor bounds, ownership, selection, saves and undo. |
| Island edit or undo | mesh.chunks, mesh.terrain, mesh.water | Update the dense cache and rebuild affected columns. Missing edit history, skipped revisions and debug style changes use mesh.island. |
| Water animation tick | water.animate | The GPU animates the surface every displayed frame. The CPU updates falling sheets and mist up to 30 times per second. Wireframe mode keeps CPU plate geometry so the line overlay tracks it. |
| Rig and scene update | physics.rigid, physics.flexible, mesh.rig, mesh.entities, scene.lighting | Integrate free bodies and constrained ropes and cloth, update their geometry and lighting. Fixed nodes stay anchored. |
| Standalone Sandbox edits | mesh.sandbox | Rebuild changed grids and refresh their water fields. |
| Render | outside these scopes | Bevy extracts scene changes, prepares GPU resources, submits draws and presents the image. |

Water velocity is in metres per second. Player samples at three heights, with two wet samples entering swimming. Use Space to rise, C to dive and Shift to swim faster. Hull drag uses displacement-weighted current. Free parts and movable graph nodes sample local flow. This is one-way gameplay drag. Bodies do not change the water field or generate wakes.

## Repeat the route

Run from the repository root with Cargo and Python 3 available.

```sh
bash scripts/profile-harbor.sh
python3 scripts/profile-summary.py test-results/harbor.jsonl
```

The first command also runs the second. Copy both files before repeating if you want to keep a baseline. Each run overwrites its output. Run on an idle machine with the same build settings. The ignored Rust test uses a native headless Bevy app, optimized workspace code and unoptimized dependencies. It advances simulation time by 1/60 second per tick regardless of elapsed work. It generates the harbor, meshes it, idles, enters play, waits for Cloudrunner to sleep, pilots it, walks while it decelerates, waits for stable hover, walks again, flies without a vehicle, swims, drives the lake launch, returns to editing and adds, moves and removes a source. It then places and undoes a stone at a column boundary and verifies that distant terrain and water retain their entity IDs. It teleports between stations for reproducibility. Assertions check piloting, takeoff, swimming, launch movement and flow replacement.

The first JSON line records generation, grid size and simulation frequency. Later rows carry phase, tick, elapsed update milliseconds, named CPU milliseconds, player mode and position, piloting state, ship world position, launch island-local position, grid revision, planned flow count and mesh asset count. Positions use grid units of 25 cm. The summary groups by phase and reports mean, nearest-rank p95, peak and average scope costs. Inspect individual ticks before attributing spikes to a system. One-frame phases are individual observations.

The test schedules gameplay and CPU mesh work without a window or render backend. Teleports, input setup, direct edit commits, editor UI and trace writes are outside the timed update. Source phases measure the response to each edit. Use F3 in a real session to compare against full frame intervals. The trace is unsuitable for estimating browser FPS.

## What changes during an edit

Shipwright partitions the island into 32 × 32 columns of full height. A single dense material cache supplies neighbor reads across column boundaries. The editor records the positions and materials in the last revision. Only a matching successor may reuse existing columns. The dirty region covers face neighbors, ambient occlusion and the projected footprint of the 28-step sun rays. An edit near water also checks surface patch neighbors. A comparison of the old and new flow fields catches downstream changes and removed waterfalls.

Connected plank spans and modeled machinery share a separate sparse detail batch. Changes to these objects or their board contacts can regenerate that batch. Trunk changes update cap connectivity and invalidate trunk-bearing columns. Initial generation and full replacement still bake the complete island. Standalone Sandbox retains its grid-level edit path.

Normal water rendering uploads eight static vertices per plate. Each stores the pivot, local slope, corner, underside flag, seed, foam, depth and arrival time. The shared vertex shader computes the rigid rotation, vertical motion, glints and opacity. Bevy supplies time and view data. The adjacent curtain lip still evaluates the same wave on the CPU. Keep the shader and Tile::pose in sync when changing the wave.

## Diagnosing a hitch during movement

Open **F3** before reproducing a hitch. Expand **Slowest frame** to see the mode, real frame interval and five largest instrumented scopes retained since activation. The top-level physics.vehicles includes vehicles.support (wheel contacts, water displacement and current) and vehicles.step (fixed steps and collision queries). If the interval spikes without a corresponding CPU spike, investigate render uploads, GPU execution, browser scheduling and presentation. Toggle F3 off and on to start a new capture.

Compare the trace phases `walk` (the pilot just dismounted), `walk_rest` (the ship has settled) and `solo_flight` (double jump, then fly). Check `ship_asleep` and `boat_asleep` alongside `player.move`. Each active ship still samples its hull against nearby grids. The higher cost can continue for several seconds after leaving the helm.

A stable unpiloted vehicle can sleep after 0.6 seconds with speed below 1.5 cm/s, negligible turn rate and no significant current. Ground support, buoyancy or sufficient lift is required. Piloting, external motion, impulses, gravity changes, nearby moving collision grids, edits and water arrivals can wake it. Vehicle simulation suspends beyond 120 m plus the hull radius, with no accumulated catch-up time. Large terrain edits and removed grids conservatively wake extra bodies. Boats and airships keep a small visual sway while asleep. Display transforms are separate from physical pose, steering and attachment points. The lateral propellers on Cloudrunner brake sideways drift with B stabilization enabled.

Editor rigid parts also rest after 0.6 seconds of stable pose and low linear and angular motion. Changes to support, gravity, water, pose or constraint loads resume integration. Rope and cloth solvers remain active under wind.

## Remaining work

Profile actual device draw calls, uploads and transparency. Smaller batches trade more draw calls for cheaper localized edits. The headless benchmark measures mesh preparation and excludes the vertex shader. Check the editor.actions scope for hierarchy bounds refresh on large edits. For active vehicles, consider indexing terrain contacts so hull samples can skip empty space. For parked scenes, profile flexible simulation and rig mesh uploads independently.
