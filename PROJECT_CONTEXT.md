# Cozy Nook — project context

Cozy Nook is a local-first, open-source desktop house planner written in Rust. It began as a personal tool for designing a real home and a portfolio project that other people can use, study and extend. [GitHub repository](https://github.com/giodec2/Cozy-Nook)

## Why it exists

The project grew out of frustration with paywalled furniture catalogues and editors where placing the first wall or chair takes too much guesswork. Planner 5D inspired the room-by-room browsing, Homestyler the precise editing and contextual controls, and Sweet Home 3D the use of open furniture libraries. The interface and implementation are Cozy Nook’s own.

Three principles guide product decisions.

- **Make the first room easy and the tenth room precise.** Open in 2D. Let someone draw and furnish a room by dragging, then type exact dimensions when a real sofa needs to fit. A wall junction should hold, a dimension should be legible, and a mistaken drag should take one undo.
- **Keep the editor fast on everyday hardware.** Use the same plan for 2D editing and 3D inspection. Bundle enough furniture to get started, load additional meshes when needed, and run photo renders in the background. Fast startup and responsive editing are design priorities.
- **Give people control of their work.** Plans save locally as `.nook` files. People can import models, keep installed libraries offline, and change individual finishes. The application uses AGPL-3.0-or-later. Third-party assets retain their own licences and credits. [Application licence](LICENSE) · [Package credits](assets/packages/README.md)

## What we have built

| Area | Shipped |
| --- | --- |
| Projects & sharing | Local-first Projects Home gallery with visual thumbnails, search, duplicate, delete and starter plans. **Save project** (`Ctrl+S`) saves directly to local storage with an updated preview; **Export `.nookbundle`** packs plans together with any custom GLBs, SH3F libraries, Poly Haven packages and extra Scopia pieces into a self-contained portable archive. |
| Floor planning | Single-storey plans with straight walls, exact room dimensions, anchored junctions, wall resizing, whole-room moves, box selection, undo and redo. Native doors and windows attach to walls. Doors have editable hinges and swing angles. |
| 3D editing & architecture | A live Bevy viewport for the same plan, with orbit, pan, drag-and-drop placement, axis-constrained movement, elevation, three-axis rotation and mirroring. Rooms automatically generate watertight ceilings (Auto eye-level visibility, On, or Off, with per-room ceiling colour), mitered baseboards skipping doorways, optional crown molding, projecting windowsills, architectural glass, and selectable exterior grounds (Studio, seamless Lawn grass, or Courtyard stone) with foundation plinths. |
| Sky & practical lighting | Continuous 24-hour time-of-day control (Dawn, Day, Golden Hour, Dusk, Starry Night) synchronized between the live 3D viewport and Blender Cycles. Lamps emit warm light in both Bevy and Cycles using exact Sweet Home 3D light coordinates where available, with a global switch and per-lamp brightness and Kelvin warmth controls. |
| Furniture | 30 bundled Scopia models and 12 original procedural pieces. The package selector offers all 500 Scopia entries, including the bundled 30, and 167 Poly Haven models. Users can preview packages, install individual pieces, or import GLB models and OBJ-based Sweet Home 3D libraries. |
| Catalogue navigation | Build groups doors, windows and structural models. Furnish offers visual room and category paths such as **Living room → Armchairs** and **Seating → Armchairs**. The 24 illustrated covers are bundled for offline use. |
| Surface editing | The paint roller targets individual wall faces, door parts and eligible furniture surfaces. It ships with 35 finishes, material-specific palettes and custom colours. A sofa with separate frame and fabric materials can be recoloured by part. |
| Rendering | One-click **Render** button in the top bar sends the current 3D view to a locally installed Blender for a Cycles render (physical sky, moonlight/stars at night, AgX tone mapping, OIDN denoising, adaptive sampling, automatic GPU acceleration with CPU fallback) and saves timestamped PNGs straight to the local `renders/` folder. Draft, Fine, Print (default) and Ultra presets plus instant viewport PNG snapshots are available. |

## Release and verification

The first public prerelease is **v0.6.0-beta.1**, tagged at commit `1e951d9`. It includes source archives and downloadable x86-64 builds for Linux and Windows. Linux testing covered the native editor, model placement, material editing and Cycles output. The Windows executable was built and unit-tested on a native GitHub Actions runner. Interactive graphics testing on Windows is still outstanding. [Beta release](https://github.com/giodec2/Cozy-Nook/releases/tag/v0.6.0-beta.1) · [Windows build and test run](https://github.com/giodec2/Cozy-Nook/actions/runs/47638891145) · [Build and usage guide](README.md)

## Open design questions

With physical sky, 24-hour lighting, practical lamps, ceilings, trim, and textured exterior grounds now running in Cycles (Blender 4.2+ and 5.x), the next evaluation points are multi-storey support, optional LuxCore comparison if Cycles glass/caustics ever hit limits, and interactive Windows QA before the next release tag. An MCP interface also remains a future proposal.
