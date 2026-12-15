# Cozy Nook

Cozy Nook is a local-first home planner for drawing a floor plan to scale, arranging furniture, customizing materials and lighting, and rendering photorealistic stills locally. It opens to your **Projects** gallery with visual previews of every saved plan, plus a starter sample apartment (**The Elm Apartment**) and a blank plan option.

![The Elm Apartment rendered in Blender Cycles from the editor](docs/images/elm-apartment.jpg)

[Eye-level Cycles render](docs/images/elm-interior.jpg) · [See the floor plan and door inspector](docs/images/door-inspector.webp) · [Furniture credits](assets/scopia/ATTRIBUTION.md)

## Public beta

Cozy Nook 0.7.0 supports single-storey plans with straight walls, room ceilings, architectural trim, working practical lamps, time-of-day sky lighting, and local Blender Cycles rendering. To try it, open the sample apartment from the Home gallery, drag a wall in 2D, then switch to 3D to try **Inside room**, adjust the time of day to **Night**, and click **Render**. For bug reports, include your operating system, app version and the steps that reproduce the problem.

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

You can also open a saved plan or shareable bundle directly with `cargo run --locked --release -- path/to/apartment.nook` (or `.nookbundle`). Run the tests with `cargo test --locked`.

## Projects, saving and sharing

- **Local library & Home gallery**: Clicking **Save project** (`Ctrl+S`) saves immediately to Cozy Nook's local projects folder along with an updated visual preview thumbnail—no file dialog required. Click **← Projects** (or the Cozy Nook logo) to return to the gallery and switch between saved plans.
- **Shareable bundles (`.nookbundle`)**: Choose **Export shareable bundle (.nookbundle)…** from the project menu or card menu to pack your floor plan together with any custom imported GLB/SH3F models and downloaded package pieces into a single portable archive. Importing a `.nookbundle` automatically installs its bundled furniture locally and opens the plan ready to edit.
- **Standalone plans (`.nook`)**: Choose **Export plan (.nook)…** (`Ctrl+Shift+S`) to write a lightweight JSON plan file.

## Edit a plan

Click a floor to select its room. Drag a selected room to move its walls and furniture together. Adjacent rooms keep their shape. A shared door or window stays with the stationary room when the two separate. With Snap on, moving room corners can dock to other corners or wall spans. Drag an object to move it. Drag empty canvas or unselected floor to draw a box around multiple objects. A box enclosing a whole room selects the room. A partial selection of connected walls slides along its supporting walls. Shift-click toggles an object and Shift-drag adds a box selection.

Drag a wall sideways to resize its rooms. Connected walls extend along their original directions, and partitions stay anchored at T-junctions. Select a wall and drag an endpoint to change its length or angle. Doors and windows slide along their host walls. Select a door to flip its hinge, reverse its swing, or set its opening angle in the inspector. Use Enter or **Apply properties** to commit a typed value. Completed drags and the door flip buttons apply immediately.

The inner dimension lines show clear room spans, and the outer lines show the wall footprint. Select a wall to read its centreline length.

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

On macOS, use Command for the Ctrl shortcuts. Plan clipboard operations work inside the running editor.

## Furniture, lighting and rendering

The opening apartment uses imported geometry from the Scopia collection. The 30 selected models, their material files, textures and previews ship with the executable. The catalog retains the 12 original procedural pieces for earlier plans. Imported furniture gets a top view rendered from its mesh. [Scopia asset credits](assets/scopia/ATTRIBUTION.md)

In **Furnish**, browse by room (for example **Living room → Armchairs**) or by category (**Seating → Armchairs**). Search from the first page to find a model across your installed furniture, or search within an open category. The room and category covers are original generated illustrations. The model cards show the individual assets. [Navigation artwork and generation prompts](assets/catalog/ARTWORK.md)

Open **Build → Windows** or **Build → Doors** for the wall-opening tool and installed library models. **Add window** and **Add door** create openings in walls. Click or drag a library model to place its geometry. Stairs, lifts and other structural pieces appear in **Build → Structure** when installed.

Open **Furnish → Add packages…** to browse the Scopia collection or Poly Haven Home & garden. Each package shows its furnished preview, item dimensions, licence, download size and number of new pieces. Use **Add package** for the whole library, **Add piece** for one item, or **Place** for an installed item. **Show in Furnish** filters the catalogue to that collection.

Scopia uses one 69.5 MB source archive for all 500 pieces. A first installation downloads that archive once. Individual selections control which entries appear in Build and Furnish. Poly Haven offers 167 CC0 pieces, including seating, storage, lighting, plants, appliances and kitchenware. The full collection is 333 MB. Each piece can be downloaded independently. Installed packages work offline, and their meshes load when used in a plan. Use **Export shareable bundle (.nookbundle)…** to move a plan with its custom or package models to another computer. [Package credits and contribution format](assets/packages/README.md)

**Furnish → Import…** accepts Sweet Home 3D libraries containing OBJ models and self-contained static GLB files with triangulated meshes. GLB import uses the active scene, node transforms, metre scale, embedded PNG/JPEG base-colour textures, and metallic/roughness materials. Imported files are cached locally. Keep each asset's original license and attribution.

In **3D**, left-drag to orbit, right-drag or middle-drag to pan, and scroll to zoom. Click a piece to select it, then drag it to move. The floating controls let you move on a single world axis, drag vertically to raise or lower the piece, mirror it left/right or top/bottom in its own frame, and delete it. Drag the circular arrow to turn freely on the floor plane, or click it and drag a coloured ring to rotate about X, Y or Z. **Reset** restores the original orientation and **Done** returns to the object toolbar. Alt + left-drag orbits even over the selection.

The 3D inspector includes **Sky & Lighting** (Dawn, Day, Golden, Dusk and Night presets, a continuous 24-hour time slider, compass orientation, and a master interior lights switch) and **Ground & Architecture** (Studio, Lawn grass, or Courtyard stone exterior ground; Auto/On/Off room ceilings that appear automatically at eye level; toggleable walls, baseboards, and crown trim). Placed lamps emit real light in both the live 3D viewport and offline Cycles renders, with per-lamp on/off, brightness, and Kelvin warmth controls.

Click **Render** in the top bar to path-trace what you are looking at using your local Blender installation (Blender 4.2 or newer, with automatic GPU acceleration when available, physical atmospheric sky, starry night sky with moonlight, architectural window glass, working lamp lights, and AgX tone mapping). Renders default to **Print (2400 px)** and automatically save into Cozy Nook's local `renders/` folder with a timestamped filename; use the **▾** menu beside **Render** to pick Draft (960 px), Fine (1600 px), Print (2400 px), or Ultra (3200 px), export a quick viewport PNG, or open the renders folder. The editor stays responsive during rendering. Make Blender available on `PATH` as `blender`, or set `COZY_NOOK_BLENDER` to its absolute path.

The editor supports single-storey plans with straight walls and reads all previous `.nook` file versions (`1` through `5`).

## Painting surfaces

Select a wall, door or piece of furniture and choose **Paint surface** in the inspector. In 3D you can click the face or fabric you want, then use its floating roller. While the studio is open, clicking another visible surface targets it. The surface selector also reaches parts behind another object. Each wall face, door panel, frame and handle can be finished independently.

Choose a texture family and click a sample to see it on your object. **Natural** uses the photographed colour. Choose a palette swatch for a dyed version, or open **Custom colour** and press **Apply**. The finish menu offers natural roughness, matte, satin and polished. **Restore original** removes the override for the selected part. Finished surfaces are saved per instance and included in 3D exports. Undo reverses each change.

The offline library contains smooth paint and 34 photographed textures. Imported furniture exposes its source material assignments. Meshes sharing a base-colour image are grouped into one surface. Single-surface tables can be painted as a whole. Other single-surface imports keep their original finish. [Texture sources and artists](assets/finishes/CREDITS.md)

## License

Cozy Nook is licensed under [AGPL-3.0-or-later](LICENSE). The bundled Scopia assets retain their [CC BY 3.0 license](assets/scopia/LICENSE.txt). DM Sans and Instrument Serif are bundled under the SIL Open Font License 1.1. [DM Sans license](assets/fonts/DM-Sans-OFL.txt) · [Instrument Serif license](assets/fonts/Instrument-Serif-OFL.txt)
