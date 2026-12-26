# Driving voxel constructions

## Try the harbor vehicles

Choose **Sky Harbor** in Shipwright. Select a craft in the hierarchy and press **F** to frame it. Press **Play**, click the viewport, then press **E** to drive. Use **Esc** to return to the editor. Select another craft before resuming to move to its controls.

| Construction | Where to find it | How to drive |
| --- | --- | --- |
| Cloudrunner | Beside the long pier | Boarding releases the two starter moorings. Climb with Space before turning. |
| Pier rover | On the pier under Harbor Island | W and S drive, A and D steer. Brake with X before the edge. |
| Lake launch | On the lake west of the river under Harbor Island | W and S drive the opposing propellers. Use A and D to turn away from the jetty. |

The same three craft are in Sandbox. Approach a helm or seat and press **E**. Double-tap Space for creative flight to reach the lake.

## First flight

In Shipwright, choose **+ Add → Flying skiff**, then **Play**. Click the viewport and press **E** near the helm. Hold **Space** to clear the pier before moving forward. Release the controls to hover. In Sandbox the same skiff waits beside the pier.

The skiff is an editable 19 × 13 block deck (4.75 × 3.25 m) with a helm, four gravity engines and two pairs of opposing propellers. Select the skiff in Details to inspect its mass, lift capacity, machine locations and assist settings. **Esc** returns to Shipwright with the current pose. **Reset** restores the pre-play scene.

| Input | Effect |
| --- | --- |
| E | Board the nearest helm or driving seat within 3 m, or leave it. Away from a station, open inventory. |
| W / S | Request forward or reverse thrust relative to the station |
| A / D | Turn left or right using gravity engines |
| Q / R | Strafe left or right if matching side propellers are installed |
| Space / C | Climb or descend |
| Shift | Boost speed while held |
| X | Request braking from the available engines |
| Z | Toggle gravity leveling and altitude hold |
| B | Toggle automatic propeller braking |
| V | Switch between chase and first-person cameras |

On foot, Shift runs and C crouches. In creative flight C descends.

## Build your own

1. Build a platform. Select the connected voxels and choose **Make dynamic** in Details. For an existing free voxel entity, enable **Dynamic**.
2. Select the free entity and choose **+ Add → Helm** or **Driving seat**. Set its forward direction in Details and click a clear top face. The arrow shows the direction in the construction's local grid.
3. Add gravity engines until the lift capacity exceeds the mass of the finished craft. Each engine supports 1,300 mass units at standard gravity. Equal capacity can hover but leaves no reserve for climbing.
4. Add a propeller facing forward and another facing backward. A propeller pushes along its arrow. Reverse thrust and active braking require an opposing propeller. Add a pair facing left and right for strafing.
5. Keep space behind the controls for boarding. Start Play and approach the helm. If the craft sinks, check the lift readout, the scene gravity and any broken machinery.

## How it works

The same controller runs in Sandbox and Shipwright Play. One face-connected dynamic voxel grid shares commands automatically. A rope, a parent group or contact between separate grids does not share commands. The station defines forward. There is no required root block, vehicle class, wiring or fuel supply. Aether is unlimited.

Machines use ordinary voxel materials. Their complete shapes and orientations identify them, so Library geometry can restore a machine. Selecting or deleting any part of the machine acts on its full footprint. The detailed meshes share the same mounting frame as the cells. A construction split leaves each piece with the capabilities of its remaining machines. Assist settings belong to the live construction and are outside the Library geometry.

The flight solver uses 25 cm blocks, velocities in metres per second and 120 Hz substeps. Propellers contribute thrust by direction. Gravity engines supply vertical force, yaw and banking. Engine position has no torque effect. Passive gravity compensation stays active with leveling disabled. Propeller blades rotate visually while collision and editing use the installed shape.

Flight contacts stop motion along blocked axes using voxel samples. This is an approximation for rotated surfaces and moving bodies. The controller does not solve impact impulses between aircraft. Wheels apply traction when they contact solid ground. Choose **+ Add → Motor wheel** and click a vertical side of the chassis. The mounting face determines the axle. Install wheels on both sides at the same height.

Buoyancy uses the volume of submerged solid cells with vertical damping. A light wooden hull can float. Water inside hollow spaces, flooding, suspension travel and sail propulsion are outside this prototype. The Cloudrunner sail and rigging remain flexible.
