# Cozy Nook

Cozy Nook is a local-first home planner for drawing a floor plan to scale, arranging furniture, and checking the result in 3D. It opens in 2D with an editable sample apartment. Choose **New project** from the project-name menu to start with a blank plan.

![The Elm Apartment rendered in Blender Cycles from the editor](docs/images/elm-apartment.jpg)

[Eye-level Cycles render](docs/images/elm-interior.jpg) · [See the floor plan and door inspector](docs/images/door-inspector.webp) · [Furniture credits](assets/scopia/ATTRIBUTION.md)

## Public beta

Cozy Nook 0.6.0 supports single-storey plans with straight walls. To try it, open the sample apartment, drag a wall in 2D, then switch to 3D and place a piece from the catalogue. For bug reports, include your operating system, app version and the steps that reproduce the problem.

## Run locally

Cozy Nook uses Rust 1.89 or newer, Bevy 0.18, and `bevy_egui` 0.39. On Linux, install a C toolchain, CMake, `pkg-config`, the Wayland and X11 development libraries, and an up-to-date Vulkan driver. File dialogs use your desktop's XDG portal.

**Fedora**

```sh
sudo dnf install gcc cmake pkgconf-pkg-config wayland-devel libxkbcommon-devel libX11-devel libXi-devel mesa-vulkan-drivers
```

**Debian or Ubuntu**

```sh
sudo apt install build-essential cmake pkg-config libwayland-dev libxkbcommon-dev libx11-dev libxi-dev mesa-vulkan-drivers
```

Run this command from the project directory.

```sh
cargo run --locked --release
```

You can also open a saved project directly with `cargo run --locked --release -- path/to/apartment.nook`. Run the tests with `cargo test --locked`.

## Edit a plan

Click a floor to select its room. Drag a selected room to move its walls and furniture together. Adjacent rooms keep their shape. A shared door or window stays with the stationary room when the two separate. With Snap on, moving room corners can dock to other corners or wall spans. Drag an object to move it. Drag empty canvas or unselected floor to draw a box around multiple objects. A box enclosing a whole room selects the room. A partial selection of connected walls slides along its supporting walls. Shift-click toggles an object and Shift-drag adds a box selection.

Drag a wall sideways to resize its rooms. Connected walls extend along their original directions, and partitions stay anchored at T-junctions. Select a wall and drag an endpoint to change its length or angle. Doors and windows slide along their host walls. Select a door to flip its hinge, reverse its swing, or set its opening angle in the inspector. Use Enter or **Apply properties** to commit a typed value. Completed drags and the door flip buttons apply immediately.

The inner dimension lines show clear room spans, and the outer lines show the wall footprint. Select a wall to read its centreline length.

Furniture has corner size handles and a round rotation handle. The inspector accepts exact dimensions, position, elevation and angle. Eligible furniture also has a surface material picker. Selected rooms have editable names and floor colours. Rectangular rooms also accept exact inside width and depth. Each finished drag is one undo step. Escape cancels an active gesture.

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
| New / open / save / save as | Ctrl+N / Ctrl+O / Ctrl+S / Ctrl+Shift+S |

On macOS, use Command for the Ctrl shortcuts. Plan clipboard operations work inside the running editor.

## Furniture and rendering

The opening apartment uses imported geometry from the Scopia collection. The 30 selected models, their material files, textures and previews ship with the executable. The catalog retains the 12 original procedural pieces for earlier plans. Imported furniture gets a top view rendered from its mesh. [Scopia asset credits](assets/scopia/ATTRIBUTION.md)

In **Furnish**, browse by room (for example **Living room → Armchairs**) or by category (**Seating → Armchairs**). Search from the first page to find a model across your installed furniture, or search within an open category. The room and category covers are original generated illustrations. The model cards show the individual assets. [Navigation artwork and generation prompts](assets/catalog/ARTWORK.md)

Open **Build → Windows** or **Build → Doors** for the wall-opening tool and installed library models. **Add window** and **Add door** create openings in walls. Click or drag a library model to place its geometry. Stairs, lifts and other structural pieces appear in **Build → Structure** when installed.

Open **Furnish → Add packages…** to browse the Scopia collection or Poly Haven Home & garden. Each package shows its furnished preview, item dimensions, licence, download size and number of new pieces. Use **Add package** for the whole library, **Add piece** for one item, or **Place** for an installed item. **Show in Furnish** filters the catalogue to that collection.

Scopia uses one 69.5 MB source archive for all 500 pieces. A first installation downloads that archive once. Individual selections control which entries appear in Build and Furnish. Poly Haven offers 167 CC0 pieces, including seating, storage, lighting, plants, appliances and kitchenware. The full collection is 333 MB. Each piece can be downloaded independently. Installed packages work offline, and their meshes load when used in a plan. Reinstall the same packages to open the plan on another computer. [Package credits and contribution format](assets/packages/README.md)

**Furnish → Import…** accepts Sweet Home 3D libraries containing OBJ models and self-contained static GLB files with triangulated meshes. GLB import uses the active scene, node transforms, metre scale, embedded PNG/JPEG base-colour textures, and metallic/roughness materials. Imported files are cached locally. When transferring a plan that references an external asset, import the same source file on the destination machine. Keep each asset's original license and attribution.

In **3D**, left-drag to orbit, right-drag or middle-drag to pan, and scroll to zoom. Click a piece to select it, then drag it to move. The floating controls let you move on a single world axis, drag vertically to raise or lower the piece, mirror it left/right or top/bottom in its own frame, and delete it. Drag the circular arrow to turn freely on the floor plane, or click it and drag a coloured ring to rotate about X, Y or Z. **Reset** restores the original orientation and **Done** returns to the object toolbar. Alt + left-drag orbits even over the selection. You can hide walls for access to an interior, adjust the sun direction, and use **Inside room** for an eye-level camera. **Export PNG** saves the live viewport.

**Render photo** takes a snapshot of the visible meshes, materials, sun direction and camera for a local Blender Cycles render. Choose Draft (800 px), Fine (1600 px) or Print (2400 px). The editor stays available during rendering. Install Blender 4.2 or newer and make its executable available as `blender`, or set `COZY_NOOK_BLENDER` to its absolute path.

The editor supports single-storey plans with straight walls. Version 0.2 reads previous `.nook` files and saves the added room, opening and furniture properties in version 2 of the file format.

## Painting surfaces

Select a wall, door or piece of furniture and choose **Paint surface** in the inspector. In 3D you can click the face or fabric you want, then use its floating roller. While the studio is open, clicking another visible surface targets it. The surface selector also reaches parts behind another object. Each wall face, door panel, frame and handle can be finished independently.

Choose a texture family and click a sample to see it on your object. **Natural** uses the photographed colour. Choose a palette swatch for a dyed version, or open **Custom colour** and press **Apply**. The finish menu offers natural roughness, matte, satin and polished. **Restore original** removes the override for the selected part. Finished surfaces are saved per instance and included in 3D exports. Undo reverses each change.

The offline library contains smooth paint and 34 photographed textures. Imported furniture exposes its source material assignments. Meshes sharing a base-colour image are grouped into one surface. Single-surface tables can be painted as a whole. Other single-surface imports keep their original finish. [Texture sources and artists](assets/finishes/CREDITS.md)

## License

Cozy Nook is licensed under [AGPL-3.0-or-later](LICENSE). The bundled Scopia assets retain their [CC BY 3.0 license](assets/scopia/LICENSE.txt). DM Sans and Instrument Serif are bundled under the SIL Open Font License 1.1. [DM Sans license](assets/fonts/DM-Sans-OFL.txt) · [Instrument Serif license](assets/fonts/Instrument-Serif-OFL.txt)
