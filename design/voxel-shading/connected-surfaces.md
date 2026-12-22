# Connected voxel surfaces

## Inspect in Shipwright

Press **B** or choose **Surface**. Red, green and blue indicate the material's
local X, Y and Z axes. White traces an outside edge, black an inside step,
and gold a change of material or orientation. An uninterrupted color field
means adjacent cells share the same exposed plane and material. Use
**Wireframe** separately to see the triangles' parent rectangles. Press
**H** to hide or restore the editor panels.

The starter ship is Cloudrunner, a 72 × 47 × 39 voxel build based on
the [share concept](../skyship-building-tool/cloudrunner-share-target.png).
Its bow points down X. Deck boards span X, yards span Z and the mast runs
along Y. The cabin, sail emblem, propellers and lights are editable cells. Hold **R** and click a voxel to cycle X → Y → Z → X.
The hover readout shows the source axis. Click to build with that axis,
including when switching between materials. **M** toggles the read-only
sample wall and preserves the ship and camera. Its rows show natural
stone, dirt, grass over dirt and iron, then stone wall, brick wall,
reinforced stone and reinforced wood. The bottom row compares 2×2 and
3×3 trunk cuts, upright bark and a horizontal branch.

Native VOX storage preserves existing palette entries 1–7. The additional
axis/material pairs use a three-slot range per material starting at index
8, in palette order. Imported external models using these slots as colors
will be interpreted as Shipwright materials.

## Which data belongs where?

- Store the material and axis in each cell. Equal kinds with different axes
  have different merge keys. Preserve both fields in edit history.
- Recompute the four edge relationships from the body at mesh time. A
  neighbor on the same plane can continue the surface, change material or
  turn into a raised step. Missing support produces an outside edge.
- Apply material rules after connectivity. Wood divides a solid run into
  timbers up to five cells long. Each timber owns a grain interval and a
  tint. A partial exposure clips that interval. Fasteners occur at actual
  timber ends, including deliberate butt joints. A covered section creates
  no new fasteners. Neighboring timber cuts each retain a square UV domain.
- A change to the beginning or length of a solid run can rearrange boards
  in that run. Other rows and changes in visibility do not repack it.
  Independent chunks will need access to adjoining run and neighbor data.

## Terrain and construction rules

The terrain atlas uses three rows of three swatches. Each 384-pixel slot
has 16 pixels of filtering margin per edge. Run
`cargo run -p aether_voxel_render_tests --example terrain_maps` from the
workspace root to regenerate its color, height, normal, AO and ORM maps
from `assets/voxel_materials/terrain/source.png`. Shipwright loads color,
normal and ORM. The wood and terrain compilers share channel generation.

- Stone, dirt and grass tops project over three cells in both directions.
  Grass sides use a root profile only when the top is uncovered. A covered
  grass voxel shows soil on its sides. The bottom always shows soil.
  Leaves and roots fade over a continuous dirt layer at bare soil edges.
- Natural stone, soil, grass, trunks and branches use a shared body-local
  lattice with six subdivisions per edge (72 triangles per exposed face).
  The CPU displaces and rounds the surface, then recomputes smooth normals.
  Vertices touching construction blocks stay fixed. Picking and placement
  still use the original voxel grid.
- Stone and brick courses stay level. Bark follows the inherited axis and
  each connected, filled square of aligned trunk blocks shares one cut.
  The grouping uses the solid slice perpendicular to the axis, so a branch
  covering part of a cut does not shift the rings. Irregular groups and
  branches keep individual cuts.
- Iron projects a forged sheet across three cells with mirrored repeats.
  Raised trim and rivets follow exposed borders. Regenerate its maps with
  `cargo run -p aether_voxel_render_tests --example iron_maps` using
  `assets/voxel_materials/iron/source.png` as the master.
- Reinforced wood uses the same planks as ordinary wood. Both reinforced
  materials add iron straps at the ends of runs and at three-cell intervals
  inside long runs. Only exposed long faces receive straps and rivets.
- All blocks keep an axis so any block can pass it on, even when its own
  material has no directional pattern.

## Cloudrunner fittings

Canvas and brass use per-cell color variation, corner occlusion and narrow
trim on exposed edges. A procedural weave repeats across the cloth. Lanterns
use a separate dark frame so their emissive panes stay distinct. Crystal
facets share smoothed corners, with vertices against the socket held fixed.
Unlit vertex colors give each triangle a different violet tint. Lanterns
and crystals use depth-tested additive halos on exposed faces. They do
not emit scene lights or require a full-screen bloom pass.

For rope, choose the axis along which the line advances one cell per step.
The other two coordinates can each change by at most one. A rope cell joins
the nearest rope in each adjacent slice. Keep parallel runs separated to
avoid ambiguous joins. Selection uses the full cell, including the empty
space around the visible strand.

The sky is an AI-generated backdrop attached to the camera. All ship parts
are in the blueprint. The sky and lighting belong to the editor.

## AI-assisted authoring for the next material

1. Decide the scale, direction, edge behavior and review fixtures first.
   Record these with the prompt, model, seed, workflow and source license.
2. Generate several orthographic, evenly lit albedo candidates. For wood,
   request long uninterrupted fibers, varied knots, warm walnut and honey
   tones, and a separate square cut sample. Exclude borders, nails, text,
   perspective and directional shadows. The active walnut master has no
   hardware. A separate cut texture supplies the end grain.
3. Review the albedo on a five-cell strip and a large wall. Reject repeated
   landmark knots, highlights that stay fixed under relighting and grain
   that runs across the declared axis. Save the selected source unchanged.
4. Pack selected variations deterministically. Keep UV bounds and gutters
   with the recipe. Apply identical transforms to all channels. Derive
   normals and AO from one height field. Author roughness and metal masks
   by substance. Wood remains dielectric and brass uses its own material.
   Follow the existing generative PBR workflow in the research folder.
5. Check dimensions, linear data channels, normal orientation and channel
   alignment. Review the gallery's mixed axes, window, wall, rotated body
   and starter boat, then inspect the browser build under camera motion.
   Compare the same camera and light before promoting runtime assets.
   Keep the candidate and rejected renders outside the deployed assets.

## Walnut recipe

The saved AI-generated source is `assets/voxel_materials/wooden_plank/source/walnut.png`.
The generation brief specified one square orthographic field of aged walnut,
long horizontal fibers, six scattered almond-shaped knots, restrained honey
highlights and hairline splits. It excluded plank divisions, frames, bevels,
fasteners, perspective, shadows and gradients. The image tool provided no
replayable seed, so the checked-in master is the reproducible starting point.

Run `cargo run -p aether_voxel_render_tests --example wood_maps` from the
workspace root. This produces the registered 1280 × 1280 base color, height,
OpenGL normal, AO and ORM maps in `textures/walnut`. ORM red is AO, green
is roughness and blue is zero. Hardware is a separate brass mesh. The old
decorated atlas can still be regenerated independently.

A five-cell timber spans 90% of the image width. Each face samples a
deterministic window with the same texel density for every timber length.
The outer 5% remains unused as a filter margin. The engine shades border
strips along physical edges and intentional board joints. The diagnostic
view shows underlying connectivity before those decorative joints.

## Repeat the browser review

Start the local web build with `scripts/dev-web.sh`. In another terminal run
`node scripts/review-wood.cjs`. The script saves wood, surface diagnostics and
an orbit view under `target/wood-review`. It accepts an output directory as
its first argument and uses the same `AETHER_WEB_PORT` as the web server.
Set `CHROME` to an installed Chromium executable if Playwright's own browser
is unavailable. These captures are for visual review. The Rust tests check
connectivity, orientation, occlusion, mapping and edit persistence.
