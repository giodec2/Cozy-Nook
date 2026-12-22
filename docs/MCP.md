# Connect an assistant to Cozy Nook

Use a local Model Context Protocol (MCP) client to work on the plan in front of you. The server is part of the Cozy Nook executable. Normal use needs no Python installation, separate server, account or model key in Cozy Nook. Your assistant supplies the model.

## Connect to a window

1. Run the new build and choose **AI connection** on Projects or **File → AI connection** in the editor.
2. Select **Edit, save & render** to allow design work. Choose **Read only** to limit the client to inspection. Click **Enable MCP**. One window can share a session at a time.
3. For Codex, click **Copy Codex config** and add the section to `~/.codex/config.toml`. Replace an earlier section with the same name if you have one. For another stdio client, select **Other clients** and merge the copied JSON into its MCP settings. The panel includes the correct absolute executable path.
4. Restart your client after a configuration change. Ask it to call `get_state`. Look for `"mode":"desktop"`, the current project name (or `null` on Projects) and your installed catalogue count.

The registration is a one-time step per installation. **Enable MCP** lasts for the current desktop session. Click **MCP on** or **MCP · Read only** to see the last request, change access or disconnect. A client can discover tools while the app is closed and retry after you enable the connection. Move the executable and you will need to update the path in your client.

With the Codex CLI, you can instead run these commands from the repository root after building. Use just one registration method.

```sh
codex mcp add cozy-nook -- "$PWD/target/release/cozy-nook" --mcp
codex mcp get cozy-nook
```

A generic client configuration looks like this. On Windows choose the full path to `cozy-nook.exe`. Put only the executable path in `command`, even when the path contains spaces.

```json
{
  "mcpServers": {
    "cozy-nook": {
      "command": "/absolute/path/to/cozy-nook",
      "args": ["--mcp"]
    }
  }
}
```

### Try it

> Read the current project. Find every sofa, including downloaded ones, and tell me which room and floor each one is in. Leave the design untouched.

> Start a new two-storey home called Maple. Make a kitchen and living space with a stair hall downstairs and bedrooms and a bathroom upstairs. Use installed furniture. Check both floors for clashes, show me the floor plan and a 3D preview, then save a new copy. Wait for me to request a photo.

> Enter the living room and move the camera toward the sofa. Save the view as Reading corner. Render a Draft photo, wait for it to finish and show me the image.

### Access and privacy

- The desktop connection starts off. Enabling it allows processes running under your account to use a private session file and a local socket. Cozy Nook opens no HTTP endpoint. No token belongs in the client configuration.
- Each session uses a fresh 32-byte secret. On Linux the editor and bridge check each other's effective user ID, and the bridge rejects shared or linked session files. Windows uses a local named pipe with remote clients disabled. Keep your OS profile private. Any process with access to the session under your account can act with the access you grant.
- Choose a trusted client. It may send information it reads to its model provider. Read-only access includes project names and metadata, the open design, installed assets, previews and the latest render. It blocks project changes, navigation, saving, exports and render controls. Switching access does not cancel a job already started.
- Full access can open other saved designs, modify the active project, undo earlier work and use local CPU and GPU time. Use client approval prompts where available. Tools accept managed project IDs and installed asset IDs. They have no general file reader, shell, URL fetcher or project deletion command. Import plans and models and install packages in the desktop app.
- A saved copy or portable bundle can contain reference images, and a bundle can include entire third-party libraries. Review the [package credits](../assets/packages/README.md) before sharing.

## Run without a display

Replace `--mcp` with `--mcp-headless` in the client settings. This starts an independent editor for that client process. It never silently takes over a desktop window. It uses the same local Projects, library and renders directories as the desktop under the same OS profile. The desktop toggle controls only the live connection.

Start with `new_project` or `open_project`. Save before closing. Acknowledged, unsaved document edits get a recovery copy visible on Projects. If the recovery write fails, the response warns you to save. Keep the process alive while a render runs. A headless client can request a floor image and Cycles previews. Quick GPU viewport captures need a live window.

## Working with the tools

| Task | Tools and conventions |
| --- | --- |
| Understand the session | `get_state` reports mode, access, revision, selection, active rooms, floor summaries, camera, environment, missing assets and loading flags. |
| Start or resume | `list_projects`, `open_project` by managed ID or `new_project` with a name. Optional templates are `elm` and `linden`. These actions never discard unsaved changes. |
| Find a piece | `search_catalog` by words, room, category, maximum width or depth and source (`bundled`, `downloaded`, `imported`). Follow `next_offset` until null. `get_asset` with `image: true` returns the thumbnail where available. |
| Locate placed furniture | `find_items` searches every floor by default. Filter by words, exact asset ID, source or floor. Each result includes a floor number, target ID and the room containing the piece's centre, if any. Pass both floor and target to `select_objects`. Use `inspect_floor` for doors and windows. |
| Refresh models | Newly installed items in the window appear automatically. `refresh_catalog` also scans the local cache for additions made by another process. Wait until `catalogue_loading` is false. Downloaded meshes load on placement. Wait for `models_loading` to clear and review `missing` before painting or rendering. |
| Inspect geometry | `inspect_floor` accepts a floor number, optional room filter and optional `image: true`. Each list has a page size of 50. Use `next_offset` for the next page. `inspect_object` returns finishes, editable slots, transforms and fixture settings. |
| Select and navigate | `select_objects` accepts one or more targets or a unique room name. An empty list clears selection. `set_view` supports `plan`, `floor`, `room` and `house`. `save_view` saves, replaces or removes a named 3D view. Restore with `set_view` and `saved`. |
| Build and edit | `apply_edits` accepts 1–100 ordered operations. Set `preview: true` to validate without changing the document. An invalid operation rejects the whole batch. A document change is one Undo step. `history` accepts `undo` or `redo`. |
| Finish and check | `list_finishes` returns texture IDs and optional palettes. `check_layout` flags approximate overlaps, blocked doorway approaches and cutouts, and rooms with no door or stairs. Check each floor. Bounding boxes can flag intentional overlaps. This tool cannot assess structural safety, code compliance or complete walking routes. |
| See the result | `capture_viewport` returns just the live 3D scene, without UI overlays. `start_render` runs local Blender Cycles only on request. `render_status` takes the returned `job_id` and optionally `image: true`. `cancel_render` requires the current job ID. |
| Keep the design | `save_project` creates a new local copy by default. Pass the current managed ID as `update_id` to update it with version history. `export_project` writes a new `nook`, `pdf` or `bundle` in the local `exports/` directory and returns its path. |

### Coordinates and editing

Plan coordinates are `[x,y]` in metres. Right is positive X and down the plan is positive Y. Piece positions are centres, heading is clockwise in degrees, and elevation is clearance underneath. Camera coordinates are `[x,y,height]` relative to the active floor. Floor 0 is ground. Object IDs are local to a floor. A catalogue ID like `scopia:75` identifies the model. A target like `item:6` identifies one placed instance.

For example, call `find_items` with `{"query":"chair","source":"downloaded"}` to locate every downloaded chair in the house. Follow `next_offset` by passing it as `offset` until it is null. For a result on floor 1 with target `item:6`, call `select_objects` with `{"floor":1,"targets":["item:6"]}`. Check the returned revision before moving it.

Use the revision from `get_state` or the previous edit as `expected_revision` to avoid applying changes to stale geometry. Read the floor again after an opening, wall, room or storey change. Room numbers can change when a partition moves. Use a unique name where possible. If a gesture, draft or confirmation is active, finish it in the window first.

For a new blank project, this is a complete `apply_edits` argument object. The first room creates walls 1–4 in clockwise order from the top left. The second room reuses wall 2. Opening offsets measure from the wall's first endpoint to the opening centre.

```json
{
  "operations": [
    {"op":"add_room","name":"Lounge","a":[0,0],"b":[6,4]},
    {"op":"add_room","name":"Entry","a":[6,0],"b":[9,4]},
    {"op":"add_opening","kind":"Door","wall":2,"offset":2.5},
    {"op":"add_opening","kind":"Window","wall":1,"offset":3,"width":2.2},
    {"op":"place","asset":"sofa","position":[2.8,0.8]},
    {"op":"paint","target":"Lounge","slot":"floor","finish":{"texture":"oak_wood_planks"}},
    {"op":"environment","preset":"Day","ground":"Grass"}
  ]
}
```

- **Structure** uses `add_room` with wall centreline corners, or `inside: true` for interior dimensions. Use `add_wall`, `set_wall`, `set_room`, `add_opening` and `set_opening` for partitions, resizing, door swings and windows. Use the catalogue's `kind` to route doors and windows to their host walls.
- **Storeys** use `add_floor` with `Empty`, `Shell` or `Duplicate`, then `use_floor`, `set_floor` and `remove_floor` as needed. Place `stairs` on the lower floor after adding the upper one. A `floor-void` goes on the upper floor. `stairs` as an edit operation adjusts rails and step count for an existing flight.
- **Furniture** uses `place`, `set_item`, `move`, `arrange`, `duplicate` and `delete`. Select explicit targets for group edits. `arrange` accepts `x` or `y` with `Start`, `Middle`, `End` or `Space`. Moving a room carries its contents. Deleting a room also removes its contents.
- **Surfaces and surroundings** use `paint`, `lamp`, `environment`, `add_site` and `roof`. `rename_project` changes the plan name. For imported furniture, place first, wait for geometry and then use the exact slot keys from `inspect_object`. Omit `finish` to clear a paint override.
- **Inside a room**, `set_view` with `{"mode":"room","room":"Lounge"}` chooses an eye-level position based on the walls and furniture. Use `capture_viewport` to check the composition. Set `eye` and `look_at` together for an exact shot, or use `move_by`, `orbit`, `zoom` and `fov` to adjust the camera.
- **Photos** use the 3D camera even when the main editor shows the plan. Choose Draft (default for MCP), Fine, Print or Ultra. Install Blender and set `COZY_NOOK_BLENDER` on the process doing the rendering if Blender is outside the search path. Poll until `complete`, `failed` or `cancelled`. The app retains the most recent job status. A new job supersedes it.

### Reproduce a full house

[The Juniper House example](../examples/mcp_house.py) uses the official Python MCP client to create two levels and nine rooms, furnish them, set materials, inspect clearances, frame two views and save and export the project. Installed Scopia and Poly Haven models add kitchen and bathroom fixtures and decorative items. With just the bundled set the example substitutes available pieces and leaves out optional models. It never downloads model packages.

From a source checkout with [uv](https://docs.astral.sh/uv/) installed, run the following. The first run may download Python dependencies. Add `--live` to use your enabled desktop and `--render Fine` to make both photographs. Each run creates a separate project and exports.

```sh
cargo build --release --locked
uv run --script examples/mcp_house.py target/release/cozy-nook
```

[Integration checks](../tests/mcp_smoke.py) use disposable Linux data by default. To exercise your installed models, the second command copies the local library into the temporary profile. Use `--live` only with a dedicated test window. It saves designs and exports in that window's profile.

```sh
uv run --script tests/mcp_smoke.py target/release/cozy-nook
uv run --script tests/mcp_smoke.py target/release/cozy-nook --libraries "${XDG_DATA_HOME:-$HOME/.local/share}/cozy-nook/libraries" --all-assets --render
```

The server uses the [official Rust MCP SDK](https://github.com/modelcontextprotocol/rust-sdk) over [stdio](https://modelcontextprotocol.io/specification/latest/basic/transports). A client must launch a local process. Pointing a web-only client at a URL will not connect to this build.
