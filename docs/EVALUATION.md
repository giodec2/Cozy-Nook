# Trying Cozy Nook 1.0.1

Keep an untouched copy of any existing plan you want to open in an earlier release. The starter scenes use bundled models and need no downloads. Blender is optional for editing.

## A five-minute tour

1. Open **Linden House**. Drag a chair into alignment with the sofa. Hold Shift to move freely. Move the partition and watch the dimensions, then undo.
2. Click **UP** on the stairs to go to **Floor 1**. Click **DN** to return and select the stairs. Change the width and click **UP** again. The opening and the landing area follow the flight.
3. Choose **House**. Left-drag to orbit and right-drag to pan. Change the roof type under **Build → Roof**. Choose **Saved views → Upstairs** to go straight to the bedroom. Select the bed and use **Paint surface** on the fabric.
4. Save the project. Make a change and save again. Return to **Projects** and use **… → Previous versions → Open copy**. Both the latest plan and the prior design should remain available.
5. Export the **Floor plans** PDF and a **Shareable bundle** from **File**. Import the bundle as a new project. For a photo, choose **Draft** under **Quality** and render a named view. Open **Gallery** when it finishes.

The original Linden House covers about 43.0 m² downstairs and 39.4 m² upstairs. The difference is the stair opening. Dimensions are measured inside the room. Outer dimension lines show the outside wall footprint. Print the PDF at 100% and check the scale bar on each sheet.

[Grounds and roof in House view](images/linden-house.webp) · [Upstairs landing and measured area](images/linden-floor.webp)

## 1.0.1 regression checks

The Linux release passed 119 standard tests and three opt-in tests across separate runs. The latter downloaded and reopened both packages and generated six Cycles stills. The headless MCP client placed all 681 catalogue entries. A separate live desktop session checked the icon, read-only access, editing, a GPU render, file exports and disconnect.

The [RustSec workflow](https://github.com/giodec2/Cozy-Nook/blob/main/.github/workflows/security.yml) runs on dependency changes and weekly. Run `bash scripts/audit.sh` from the source checkout with cargo-audit installed. An unfiltered audit still reports RUSTSEC-2026-0344 because bevy_egui enables the optional Rust decoder. Bevy 0.18.1 compiles out its call when the C backend is enabled. The script checks this dependency path on Linux and Windows before applying the exception. Revisit it on engine updates.

## MCP checks on 16 December 2026

All 117 Rust tests passed across the release runs, including the three opt-in download and Cycles checks. Formatting and strict Clippy passed.

[Connect a client](MCP.md) and ask for the active plan and `search_catalog` count. In **Read only**, confirm a request to change the plan is refused. Switch to **Edit, save & render** and try the [Juniper House example](../examples/mcp_house.py). Use a dedicated test profile for automation.

- The official Python client and an isolated Codex app-server profile connected to the native Linux build over stdio. Both discovered 23 tools. The desktop refused requests when disabled and after disconnect. Both the initialization handshake and versioned discovery requests were exercised.
- An installed profile exposed 681 distinct IDs. The client placed all 44 bundled entries and all 637 additional package entries in batches, including wall-hosted doors and windows. It verified that mesh assets loaded. A separate profile checked 31 imported GLB and SH3F entries alongside the bundled set.
- The client checked that `find_items` returned the matching source for each placed piece. Tests distinguished repeated item IDs on different floors, renamed furniture and pieces outside a room.
- The example built two floors and nine rooms from scratch. Replaying the same scripted tool calls through Codex produced a byte-identical plan and two-page A4 PDF. This tested the clients and tool interface. It did not grade a model's ability to design a house from a single prompt. Two 1600 × 1067 Fine renders showed the lounge and exterior. An empty profile reopened the portable bundle with 21 extra models and a byte-identical plan.
- The client selected and entered all nine rooms and captured their live 3D views. A guest bedroom exposed a camera position inside a wardrobe. Automatic room views now check wall and furniture clearance, and the regression test also verifies manual lens and position overrides.
- Smoke tests covered a bad edit midway through a batch, stale revisions, undo and redo, view restoration, cancelling renders, a missing Blender executable and recovery after forcibly ending a headless client. Layout warnings use bounding boxes and do not certify accessibility or building safety.

## Results on 15 December 2026

All 105 release tests passed, including the three opt-in integration checks. Formatting and strict Clippy passed. The package check exercised all 500 Scopia and 167 Poly Haven entries and transferred a two-floor design through two empty libraries. The render run produced six 960 × 640 images. The exported Linden House PDF was opened as two A4 sheets and checked against the plan.

The native Linux editor ran on an isolated X11 display with temporary project storage. At 1440 × 920 on a Radeon RX 6750 XT with both catalogues installed, the Linden House session used about 314 MiB of resident memory on the ground floor plan and 364 MiB in House view. Two short idle samples measured about 1% and 3.4% of one CPU core respectively. These are observations from one session. They exclude Blender and dedicated GPU memory. Larger designs, different drivers and simultaneous renders will change them.

The editor recovered an interrupted edit, kept the earlier save when opening a previous version, restored a missing package model and prompted before closing a modified plan. Saving from that prompt wrote the night setting and preserved the daytime revision. A separate clean profile imported the sample bundle with four rooms across both floors.

## Acceptance checks

The target for this review is a personal 9/10 across the main workflows. These are the checks behind that judgment. First-time-user feedback, production workloads and other operating systems still need independent evaluation.

| Priority | What to check | Expected result |
| --- | --- | --- |
| 1. Lighting history | Drag Time or Sun, save, undo and redo. | One drag makes one change. Reopening restores the saved value. |
| 2. Import failure | Simulate a failed local save after a valid import. | The document remains open, marked unsaved, and protected by the save prompt. |
| 3. Sharing | Transfer a multi-floor bundle through two clean libraries. Try missing, corrupt and oversized dependencies. | Re-export includes all required models. A failed transfer preserves the existing export or installation. |
| 4. Model recovery | Open a plan without its extra models. | The layout stays editable. **Fix models** offers package restoration or a way to locate the source file. |
| 5. Projects | Filter to a single result, clear search and save a new thumbnail. | The search remains accessible. Saving refreshes the card, including after the viewport idles. |
| 6. Responsiveness | Move a chair, a lit lamp and its brightness control. | The light follows the fixture. The app reuses unchanged geometry and stops redrawing the static 3D view. |
| 7. Recovery and history | Interrupt an isolated session after a backup, then recover a copy. Make more than eight saves. | Recovery leaves the explicit save intact. The newest eight previous versions remain available. |
| 8. Hosted models | Attach a library window to a wall and move the wall. | The opening and fitted mesh stay together. The inspector can mirror, flip or convert it. |
| 9. Precision | Align three objects, equalise gaps, use a wall offset and Shift-drag. | Guides correspond to the final placement. Shift bypasses snapping. Arrow keys move by 1 cm. |
| 10. Cameras and renders | Restore a named shot after resizing the window. Start, cancel and finish a Cycles render. | Framing and exposure survive reopening. The footer shows progress. Finished images appear in the gallery. |
| 11. Editor layout | Try the minimum 960 × 620 window and a full catalogue. | Floor navigation, structure tools, library cards and imports remain reachable. Search and text fields accept typing without editing the plan. |
| 12. Floors | Add, copy and remove floors, change heights, draw stairs and overlap two voids. | Geometry stays on its own level. Openings cut the floor and ceiling. Areas subtract intersecting voids once. Undo restores the layout. |
| 13. Roof | Test gable, hip, shed and flat designs with a partial upper floor. | The roof covers exposed lower areas, avoids the upper floor and has no ridge along an internal partition. |
| 14. Tracing and print | Import an image, mark a known length, trace, reopen and print. | The image, scale and orientation persist. The A4 PDF has one dimensioned page per floor, including room areas and stair directions. |
| 15. Outdoors | Add a fence, balcony, terrain and pool. Switch between plan, house and a render. | Linear tools follow their endpoints. Terrain and pools alter the ground. Balcony controls work on upper floors. |

## Repeat the automated checks

Run from the repository root with a Rust toolchain and the [desktop build prerequisites](../README.md#run-locally).

```sh
cargo fmt --check
cargo clippy --locked --release --all-targets -- -D warnings
cargo test --locked --release
cargo build --locked --release
```

Three opt-in tests add live downloads and actual photo renders. The package check fetches about 400 MB in a temporary directory. The photo checks require a local Blender executable and produce six PNGs plus sample project files. Use an empty evaluation directory if you want to preserve earlier samples. Set `COZY_NOOK_BLENDER` to an executable path if Blender is outside `PATH`.

```sh
mkdir -p target/evaluation
COZY_NOOK_QA_DIR="$PWD/target/evaluation" cargo test --locked --release -- --include-ignored --test-threads=1 --nocapture
```

## Current boundaries

The live editor was exercised on Linux using Vulkan on a Radeon RX 6750 XT and with software rendering. Blender 5.3.1 was used for the photo checks. Interactive Windows graphics and Cycles rendering still need independent testing.

Walls and stairs are straight. The automatic roof has one style for the building. A visible plan can include imported models whose originals are absent. Amber placeholders indicate unavailable furniture, and a complete bundle requires its source files. A reference image travels inside the plan, so check it for personal information before sharing. Recovery writes committed edits at intervals. Keep regular saves and backups for important designs.
