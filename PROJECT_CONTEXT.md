# Cozy Nook — project context

Cozy Nook is a local-first, open-source desktop house planner written in Rust. It began as a personal tool for designing a real home and a portfolio project that other people can use, study and extend. [GitHub repository](https://github.com/giodec2/Cozy-Nook)

## Why it exists

The project grew out of frustration with paywalled furniture catalogues and editors where placing the first wall or chair takes too much guesswork. Planner 5D inspired the room-by-room browsing, Homestyler the precise editing and contextual controls, and Sweet Home 3D the use of open furniture libraries. The interface and implementation are Cozy Nook’s own.

Three principles guide product decisions.

- **Make the first room easy and the tenth room precise.** Open in 2D. Let someone draw and furnish a room by dragging, then type exact dimensions when a real sofa needs to fit. A wall junction should hold, a dimension should be legible, and a mistaken drag should take one undo.
- **Keep the editor fast on everyday hardware.** Use the same plan for 2D editing and 3D inspection. Bundle enough furniture to get started, load additional meshes when needed, and run photo renders in the background. Fast startup and responsive editing are design priorities.
- **Give people control of their work.** Plans save locally as `.nook` files. People can import models, keep installed libraries offline, and change individual finishes. The application uses AGPL-3.0-or-later. Third-party assets retain their own licences and credits. [Application licence](LICENSE) · [Package credits](assets/packages/README.md)

## Where the project stands

[Version 1.0.1](https://github.com/giodec2/Cozy-Nook/releases/tag/v1.0.1) adopts the Reading Nook icon, updates ZIP and JSON handling and checks cached furniture, local sessions, Blender discovery and gallery paths. See [evaluation notes](docs/EVALUATION.md) for the release checks and the guarded RustSec exception. The [Rustyard submission](https://github.com/rustyardorg/rustyard/pull/446) uses the desktop release archives.

[Version 1.0.0](https://github.com/giodec2/Cozy-Nook/releases/tag/v1.0.0) brings multiple floors, roofs, landscaping, print, project recovery, offline rendering and the optional MCP interface together. [The first public beta](https://github.com/giodec2/Cozy-Nook/releases/tag/v0.6.0-beta.1) introduced Rust desktop builds for Linux and Windows. The 0.7.0 work added Projects, bundle sharing, practical lamps, ceilings, trim, exterior grounds and the Cycles day and night lighting system.

Start with [the user guide](docs/GUIDE.md) and [the evaluation walkthrough](docs/EVALUATION.md). **Linden House** is a two-storey example made with bundled models. It is reproducible from [the starter scene](src/samples.rs). Open **House** to see the exterior, then **Saved views → Upstairs** to edit the bedroom at eye level.

## What we have built

| Area | Current behaviour |
| --- | --- |
| Projects | Blank plans start in the 2D room tool. Projects also offers tracing an image, two editable starters, searchable local designs, thumbnails, recovery copies and previous versions. |
| Editing | Exact inside dimensions, room moves and docking, connected walls and T-junctions, multi-select, align and space, wall clearance, snapping guides, keyboard nudges and reversible edits. |
| Building | Each floor has its own rooms, surfaces, reference image, walls and furniture. Straight stairs and independent voids cut both adjoining slabs. Gable, hip, shed and flat roofs follow enclosed rooms. |
| Site | Fences, hedges, trees, garden beds, patios, driveways, balconies, terrain changes and pools with cutouts. Ground, wall faces, glazing, trim, steps, handrails and landscaping are shared by the live scene and offline renders. |
| Catalogue | 30 bundled Scopia imports and 12 earlier procedural designs. Optional libraries cover 500 Scopia entries including the bundled set and 167 Poly Haven models. Additional self-contained GLBs and OBJ-based SH3F libraries can be imported. Build contains structural models and wall-mounted doors and windows. Furnish provides pictured room and category paths. |
| Finishes | 35 offline finishes, palettes, custom colour and sheen. Paint individual wall sides, room floors, ceilings, native door parts, eligible furniture slots and supported site surfaces. Imported single-material furniture retains its original appearance except for tables. |
| 3D | Select and drag, constrain movement by axis, adjust elevation, rotate around all three axes and mirror pieces. The active-floor view shows lower floors. House shows all floors and roofs. Named views preserve framing, lens and exposure. |
| Light and rendering | A 24-hour sky and practical lights use one project environment. The Bevy preview can idle while the camera and scene are still. Local Blender Cycles runs in the background with quality presets, progress, cancellation, GPU selection with CPU fallback and an image gallery. |
| Sharing and print | Portable bundles include model dependencies across every floor. Missing pieces can be restored. Standalone plans keep external model references. Dimensioned A4 PDFs include a scale bar and a separate sheet for each floor. |

## Assistant access

The [MCP guide](docs/MCP.md) covers the optional local assistant interface. The live connection is off until explicitly enabled in the window. Read-only inspection and full editing use the same local tools. The desktop bridge uses an authenticated local socket. The independent headless mode uses the same catalogue, editor, document validation and Cycles code without opening a window. Neither mode needs a hosted Cozy Nook service.

[Juniper House](examples/mcp_house.py) is an executable client example that starts blank, creates nine rooms on two floors, checks the layout, saves views and exports the results. It uses installed items and adapts to a base catalogue. It requests photos only when given a render option.

## Development notes

- The [model](src/model.rs) stores a ground floor and additional storeys. Unchanged floors and reference images are shared across undo states. Older single-storey files load with their original layout. New building, camera, trace and room finish data use format 6. Keep separate files when testing with earlier releases.
- [Editor](src/editor.rs) owns selection, command history and document revisions. Distinguish a changed view from an edit to the saved document. Committed unsaved edits go to [recovery](src/recovery.rs) about every ten seconds. Managed project saves keep up to eight earlier versions.
- [Building geometry](src/building.rs) supplies the stairwell and void footprints for mesh cuts and net floor areas. [Roof](src/roof.rs) and [site](src/site.rs) generate the other building and garden features. The [plan](src/plan.rs), [scene](src/scene.rs), [PDF exporter](src/print.rs) and [Cycles bridge](src/photo.rs) consume the same project.
- [MCP](src/mcp/mod.rs) binds typed schemas to editor operations. Apply edits to a detached project and commit once after validation. Keep 2D and 3D views, user gestures, uncommitted drafts, catalogue loading and undo history consistent. The live socket queues requests for the editor thread before scene synchronisation. Headless edits write a recovery copy before acknowledgement. [Protocol test](tests/mcp_stdio.rs) · [Python client checks](tests/mcp_smoke.py)
- [Packages](src/packages.rs) loads additional models as needed. [Bundles](src/bundle.rs) validates archive contents and stages dependencies before installation. Preserve the licence and attribution of any assets distributed with a plan.

## Verification and follow-up

The Linux MCP evaluation passed 117 Rust tests across the release runs, including the opt-in package and rendering tests. Formatting and strict Clippy passed. The live desktop, offline startup, catalogue placement, cross-floor search, camera control and background renders were exercised with real clients. The [evaluation notes](docs/EVALUATION.md) record the tested workflows and the limits of the measurements. Test the Windows GUI and rendering on a Windows machine before claiming parity. Gather first-time-user feedback on the room tools, upstairs navigation and exports. The app is for home planning and visualisation. It makes no structural or building-code assessment. LuxCore remains a possible future experiment.
