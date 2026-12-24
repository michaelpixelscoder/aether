# Multi-voxel objects in Shipwright

## Available today

A grid item owns cells in the ship or island grid. Those cells participate in normal placement, terrain collision and water blocking. The item moves in whole grid increments.

A free voxel entity owns a local collection of blocks, a parent-relative transform and a rigid mesh. It can span many cells and rotate freely. Its blocks are editable in Edit mode. Dynamic parts collide with the parent grid. They do not reserve grid cells or act as solid terrain for the water solver.

The Library stores voxel geometry and material orientation, or a flexible pattern. Rope connections and simulation state are local to the current scene.

## Constraining a custom object

1. Build any solid shape in Edit mode. Select its voxels and choose **Make dynamic** in Details. For an existing free voxel entity, choose **Dynamic**.
2. Pause simulation while rigging. Choose **+ Add → Rope** or **Connect rope** in Details. Click the two desired voxel faces in either order. The colored dot marks the attachment point.
3. Start simulation in the Dynamic menu. A static support stays fixed. The same tension accelerates a lighter object more. An off-center pull also spins the load. Add more ropes by repeating the face picks.
4. Select a rope and use **Pick face** to move either endpoint or **Release** to let that end fall free. Reattaching preserves rope length.

Either end can be on the ship, the island, or any free voxel object on either body. The rope appears under the active body in the hierarchy. Pins stay at their local coordinates as blocks are edited. In the harbor, a taut mooring can move and turn the ship while simulation runs. Release the existing bow and stern lines if the ship needs to move beyond their reach. Cross-body lines are hidden in the isolated ship workshop. Ropes support slack and swinging. They do not wrap around obstacles.

## Rigid transforms

Use **R** or the XYZ degree fields to turn a free voxel object around its center of mass. Details shows relative mass and the local center in blocks. Each voxel contributes a solid cube of material-dependent mass to the inertia tensor. Editing the shape changes the pivot. Entity groups and flexible sheets use their bounds. Grid selections still rotate in quarter turns.

Free bodies carry linear velocity and angular momentum. Corner contacts with the parent grid apply normal and friction impulses. Other free bodies and foreign grids are not collision targets. The ship is supported against gravity and moorings correct its pose directly. This approximates a floating hull without buoyancy or inertial drift.

## Proposed interactive objects

Keep one object instance per placed machine. Use a definition for its model, pivot, occupied cells, collision shapes and named connection points. Store a stable instance ID, transform, connections and mutable state separately. The visible model can have finer detail than the occupied grid.

Start with a chest. Reject placements that overlap occupied cells, index every footprint cell back to the same instance, and verify that picking or removing any cell acts on the entire chest. Save its inventory once. Test rotation, undo, removal and reload before adding machines.

| Object | Connections and state |
| --- | --- |
| Crafting table | Interaction face, recipe and input slots |
| Furnace | Fuel, input, output, heat and progress |
| Pulley | Two line guides, axle and shared rope length |
| Spool | Rope outlet, stored length, reel speed and limits |
| Pipe | Oriented ports, capacity and contents |
| Pump | Inlet, outlet, power and flow limits |

Keep moving free objects out of the static footprint index. A separate collision query can handle moving shapes. Pipe contents need a network solver with explicit exchange at river intakes and outlets.
