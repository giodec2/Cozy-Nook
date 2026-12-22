# Cozy Nook user guide

[Downloads and first steps](../README.md) · [Keyboard shortcuts](#edit-a-plan) · [Floors and roofs](#floors-roof-and-garden) · [3D and renders](#furniture-lighting-and-rendering) · [Finishes](#painting-surfaces) · [MCP](MCP.md)

## Start a design

Choose **New project** to draw a room with two opposite corners. Click an empty part of the room with **Select** to set the exact inside width and depth. For a furnished example, open **The Elm Apartment** or **Linden House**. Both work offline.

To draw over an existing plan, choose **Trace a floor plan** and import a PNG or JPEG. Mark the endpoints of a known length and enter its distance in metres. Apply the scale, then trace walls over the image. Each floor has its own reference. The image is embedded in the plan and goes with a shared bundle.

## Projects, saving and sharing

**Save project** (`Ctrl+S`) writes to the Projects gallery. Opening an external `.nook` directly from the command line makes Save write back to that file. **Import project** or dropping a plan onto the app makes a local copy. You can also drop a reference image, GLB or SH3F file onto the window.

- The editor writes a recovery copy in the background about every 10 seconds when there are committed, unsaved edits. After an interruption choose **Recover copy** in Projects. An in-progress gesture or the last few seconds of work may be absent.
- Local projects keep up to eight previous saves. Choose **… → Previous versions → Open copy** on a project card to preserve both versions. Deleting the project also deletes its local history.
- **File → Shareable bundle** embeds the plan, retained image references, custom GLBs, imported SH3F libraries and any additional Scopia and Poly Haven models used on any floor. Plans can reference whole third-party libraries, so check the contents and redistribution rights before sharing. The app checks model files in a background task. You can cancel before the final write. Missing dependencies stop the export. **Fix models** helps you download a package piece or locate an original import. Amber placeholders mark unavailable furniture.
- **File → Standalone plan** (`Ctrl+Shift+S`) writes a JSON `.nook` file with external model references. **File → Floor plans** (`Ctrl+P`) exports dimensioned A4 PDF sheets, one per floor. Print at 100% and check each sheet’s scale bar. The scale can differ by floor.

On Linux the default data directory is `~/.local/share/cozy-nook/`, or `$XDG_DATA_HOME/cozy-nook/`. Back up `projects/`, `libraries/`, `recovery/`, `renders/` and `exports/` together. The editor reads formats 1–6. Plans using the new building, image, room texture, camera or hosted model data require format 6.

## Edit a plan

Click a floor to select its room. Drag a selected room to move its walls and furniture together. Adjacent rooms keep their shape. A shared door or window stays with the stationary room when the two separate. With Snap on, moving room corners can dock to other corners or wall spans. Drag an object to move it. Drag empty canvas or unselected floor to draw a box around multiple objects. A box enclosing a whole room selects the room. A partial selection of connected walls slides along its supporting walls. Shift-click toggles an object and Shift-drag adds a box selection.

Drag a wall sideways to resize its rooms. Connected walls extend along their original directions, and partitions stay anchored at T-junctions. Select a wall and drag an endpoint to change its length or angle. Doors and windows slide along their host walls. Select a door to flip its hinge, reverse its swing, or set its opening angle in the inspector. Use Enter or **Apply properties** to commit a typed value. Completed drags and the door flip buttons apply immediately.

The inner dimension lines show clear room spans, and the outer lines show the wall footprint. Floor areas exclude stairwells and floor openings. Select a room to compare its floor area with the full inside dimensions. Select a wall to read its centreline length. Snap shows alignment, equal gaps and wall clearance. Set **Snap options → Wall gap** for a precise offset. Hold Shift during a drag to move freely. Select multiple pieces for **Align & space**.

Furniture has corner size handles and a round rotation handle. The inspector accepts exact dimensions, position, elevation and angle. Lamp fixtures also expose **Lighting** controls (on/off, brightness, and Kelvin warmth). Eligible furniture has a surface material picker. Selected rooms have editable names, floor colours and ceiling colours. Rectangular rooms also accept exact inside width and depth. Each finished drag is one undo step. Escape cancels an active gesture.

| Action | Shortcut |
| --- | --- |
| Select / draw room / draw wall | S / B / W |
| Door / window / measure | D / N / M |
| Move 1 cm / 10 cm | Arrows / Shift + arrows |
| Select all / duplicate | Ctrl+A / Ctrl+D |
| Copy / cut / paste selection | Ctrl+C / Ctrl+X / Ctrl+V |
| Rotate furniture / delete | R / Delete |
| Pan the plan / zoom / fit | Middle drag or Space + drag / scroll / F |
| Undo / redo | Ctrl+Z / Ctrl+Shift+Z |
| New / import / save / export .nook | Ctrl+N / Ctrl+O / Ctrl+S / Ctrl+Shift+S |
| Export PDF | Ctrl+P |

On macOS, use Command for the Ctrl shortcuts. Plan clipboard operations work inside the running editor.

## Floors, roof and garden

1. Use **+** beside the floor name to add an empty storey, copy the active shell or duplicate its interior. The new floor goes on top. The selector also opens **Floor settings** for names, wall heights and removal. Switch on **Show floor below** to snap drawing tools to the previous level.
2. In **Build → Stairs & structure**, place a straight flight on the lower floor. The opening above and the ceiling cut follow it. Adjust width, run, step count and handrails in the inspector. In 2D with **Select** active, click **UP** to go upstairs or **DN** to return and select the flight. Use a separate **Floor opening** for a void.
3. **Build → Roof** follows enclosed rooms with gable, hip, shed or flat shapes. Adjust pitch, overhang, finish and direction where available. **House** shows the building and roof together. Choose **3D** to edit the active floor or **2D** to redraw its outline.
4. **Build → Outdoors** draws fences and hedges between endpoints. Drag rectangles to place trees, beds, drives, patios, pools and terrain patches. Ground landscaping belongs on the ground floor. Balconies can sit upstairs.

Cozy Nook uses straight walls, a building-wide automatic roof style and straight stairs. It does not check structural feasibility or building regulations.

## Furniture, lighting and rendering

The Elm Apartment uses imported geometry from the Scopia collection. The 30 selected models, their material files, textures and previews ship with the executable. The catalog retains the 12 original procedural pieces for earlier plans. Imported furniture gets a top view rendered from its mesh. [Scopia asset credits](../assets/scopia/ATTRIBUTION.md)

In **Furnish**, browse by room (for example **Living room → Armchairs**) or by category (**Seating → Armchairs**). Search from the first page to find a model across your installed furniture, or search within an open category. The room and category covers are original generated illustrations. The model cards show the individual assets. [Navigation artwork and generation prompts](../assets/catalog/ARTWORK.md)

Open **Build → Windows** or **Build → Doors** for the wall-opening tool and installed library models. **Add window** and **Add door** create openings in walls. Drop a library opening on a wall to cut a matching hole. It follows the wall. Mirror it, flip its side or switch to an adjustable frame for a movable door leaf. Installed lifts and other structural pieces appear in **Build → Stairs & structure → Library**. The **Connect floors** tools create stairs and floor openings independently of the installed libraries.

Open **Furnish → Add packages…** to browse the Scopia collection or Poly Haven Home & garden. Each package shows its furnished preview, item dimensions, licence, download size and number of new pieces. Use **Add package** for the whole library, **Add piece** for one item, or **Place** for an installed item. **Show in Furnish** filters the catalogue to that collection.

Scopia uses one 69.5 MB source archive for all 500 pieces. A first installation downloads that archive once. Individual selections control which entries appear in Build and Furnish. Poly Haven offers 167 CC0 pieces, including seating, storage, lighting, plants, appliances and kitchenware. The full collection is 333 MB. Each piece can be downloaded independently. Installed packages work offline, and their meshes load when used in a plan. Use **File → Shareable bundle (.nookbundle)…** to move a plan with its custom or package models to another computer. [Package credits and contribution format](../assets/packages/README.md)

**Furnish → Import…** accepts Sweet Home 3D libraries containing OBJ models and self-contained static GLB files with triangulated meshes. GLB import uses the active scene, node transforms, metre scale, embedded PNG/JPEG base-colour textures, and metallic/roughness materials. Imported files are cached locally. Keep each asset's original license and attribution.

In **3D**, left-drag to orbit, right-drag or middle-drag to pan, and scroll to zoom. Click a piece to select it, then drag it to move. Hold Shift while dragging the selection to bypass snapping. The floating controls let you move on a single world axis, drag vertically to raise or lower the piece, mirror it left/right or top/bottom in its own frame, and delete it. Drag the circular arrow to turn freely on the floor plane, or click it and drag a coloured ring to rotate about X, Y or Z. **Reset** restores the original orientation and **Done** returns to the object toolbar. Alt + left-drag orbits even over the selection.

The 3D inspector includes **Sky & lighting** with Dawn, Day, Golden, Dusk and Night presets, a continuous 24-hour time slider, compass orientation and a master interior lights switch. **Ground & architecture** lets you choose Studio, Lawn grass or Courtyard stone and control the visibility of walls, baseboards, crown trim and ceilings. Auto shows ceilings at eye level. Placed lamps emit real light in both the live 3D viewport and offline Cycles renders, with per-lamp on/off, brightness, and Kelvin warmth controls.

In **3D** or **House**, pick a frame ratio, adjust the lens and exposure, then add a named camera under **Saved views**. Each camera keeps its floor, framing and visibility choices. Choose **Inside room** for an eye-level view.

**Render** sends the current view to local Blender Cycles and saves a PNG in the renders gallery. The quality control beside it offers Draft (960 px), Fine (1600 px), Print (2400 px, default) and Ultra (3200 px). It also includes **Render & save as…** and a quick viewport PNG. Follow the sample count and estimated time when Blender reports them, or cancel the job. The app can browse renders while offline.

Use Blender 4.2 or newer. Put its installation directory on `PATH` or set `COZY_NOOK_BLENDER` to the absolute path of a trusted executable. An invalid override stops the render. Discovery skips relative directories. Cozy Nook launches Blender directly with factory settings, automatic script execution disabled and its own bundled render script. You control which Blender installation runs.

Blender chooses a supported GPU when available and otherwise uses the CPU. Daylight, sky, lamp sources, glass, water and materials come from the project. Real-time shading and the path-traced result can look different.

**Open full size** opens PNG files directly inside the renders folder. Keep the renders and MCP exports folders as ordinary directories. To put a render elsewhere, use **Render & save as…**.

## Painting surfaces

Select a room, wall, door or piece of furniture and choose **Paint surface** in the inspector. In 3D you can click the face or fabric you want, then use its floating roller. While the studio is open, clicking another visible surface targets it. Drag to pan the plan or orbit in 3D without moving the furniture. Press Esc or choose **Done** to return to editing. The surface selector also reaches parts behind another object. Each room floor and ceiling, wall face, native door panel, frame and handle can be finished independently. The **Materials** panel also has one-click flooring choices for selected rooms or the active floor.

Choose a texture family and click a sample to see it on your object. **Natural** uses the photographed colour. Choose a palette swatch for a dyed version, or open **Custom colour** and press **Apply**. The finish menu offers natural roughness, matte, satin and polished. **Restore original** removes the override for the selected part. Finished surfaces are saved per instance and included in 3D exports. Undo reverses each change.

The offline library contains smooth paint and 34 photographed textures. Imported furniture exposes its source material assignments. Meshes sharing a base-colour image are grouped into one surface. Single-surface tables can be painted as a whole. Other single-surface imports keep their original finish. [Texture sources and artists](../assets/finishes/CREDITS.md)
