//! One set of typed MCP tools, shared by the live editor and a display-free session.
mod camera;
mod catalogue;
mod desktop;
mod edits;
mod inspect;
mod layout;
mod output;
mod projects;
mod render;
mod server;
pub(crate) use desktop::{Desktop, poll};
pub use server::serve;

use crate::{
    catalog::Catalog,
    editor::{Editor, Screen},
    library_browser::LibraryBrowser,
    photo::PhotoJob,
    scene::SceneViewport,
};
use rmcp::model::{CallToolResult, JsonObject, Tool, ToolAnnotations};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::LazyLock;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    name: String,
    arguments: JsonObject,
}

type Reply = Result<CallToolResult, String>;
type ToolResult = Result<output::Output, String>;

struct Session<'a> {
    editor: &'a mut Editor,
    catalog: &'a Catalog,
    view: &'a mut SceneViewport,
    photo: &'a mut PhotoJob,
    libraries: &'a LibraryBrowser,
    headless: bool,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Empty {}

fn success(data: Value) -> ToolResult {
    Ok(output::Output::Ready(CallToolResult::structured(data)))
}

// Bind the advertised schema to the exact type deserialized on the editor side.
macro_rules! tools {
    ($($name:ident($input:ty), $read:literal, $description:literal;)*) => {
        static TOOLS: LazyLock<Vec<Tool>> = LazyLock::new(|| vec![$(
            Tool::new(stringify!($name), $description, JsonObject::new())
                .with_input_schema::<$input>()
                .with_annotations(ToolAnnotations::new().read_only($read).open_world(false))
        ),*]);

        impl Session<'_> {
            fn call(&mut self, req: Request) -> ToolResult {
                match req.name.as_str() {
                    $(stringify!($name) => {
                        let input: $input = serde_json::from_value(Value::Object(req.arguments))
                            .map_err(|e| format!("Invalid {} arguments: {e}", req.name))?;
                        if !$read && self.editor.mcp.read_only {
                            return Err("This connection is read-only. Change access in AI connection to modify the plan.".into());
                        }
                        if !$read && req.name != "cancel_render" {
                            self.ensure_ready(&req.name)?;
                        }
                        self.$name(input)
                    },)*
                    _ => Err("Unknown Cozy Nook tool. Refresh the tool list.".into()),
                }
            }
        }
    };
}

tools! {
    get_state(Empty), true, "Start here. Read the connected editor, current project, levels, revision, selection, installed catalogue and render readiness.";
    list_projects(Empty), true, "List saved local projects with their managed IDs, names, times and floor areas.";
    new_project(projects::New), false, "Start a named blank house or editable template. Refuses to discard unsaved changes.";
    open_project(projects::Open), false, "Open a local design from list_projects. Refuses to discard unsaved changes.";
    save_project(projects::Save), false, "Save to Projects. Defaults to a separate copy. To update the open project pass its ID in update_id.";
    export_project(output::Export), false, "Create a standalone plan, dimensioned PDF, or portable bundle of the current plan in local exports. Returns its path.";
    capture_viewport(Empty), true, "Desktop only. Return a quick image of the current 3D scene, without overlays or starting Cycles. Use inspect_floor(image=true) for plans.";
    inspect_floor(inspect::Inspect), true, "Read room polygons, net areas, walls, openings and placed items. All targets are floor-local. Follow next_offset for large plans. Optional plan image.";
    find_items(inspect::Find), true, "Find furniture already placed anywhere in the open house. Returns floor, actual room, position, source and selectable target per instance. Use search_catalog for available models or inspect_floor for doors and windows.";
    check_layout(layout::Check), true, "Flag potential furniture overlaps, blocked doors, walls and stair openings, and rooms without a door or stairs. Approximate, advisory checks for one floor.";
    inspect_object(inspect::Object), true, "Inspect a target from inspect_floor, including available paint slots and finishes, transforms or light controls.";
    select_objects(inspect::Select), false, "Select a room by name or one or more targets in the editor. Can also switch floors.";
    set_view(camera::Camera), false, "Navigate in 2D or 3D. Enter a room, see the whole house, orbit, walk, or frame a photo. Camera points are [plan x, plan y, height] in metres.";
    save_view(camera::Save), false, "Save, replace or remove a named 3D camera in the plan. Restore via set_view(saved).";
    start_render(render::Render), false, "Only when requested, render the current 3D camera with local Blender Cycles. Returns immediately with a job ID. Poll render_status.";
    render_status(render::Status), true, "Get the current job status, samples, device, failure or completed PNG path. Set image=true for a preview.";
    cancel_render(render::Cancel), false, "Cancel a running Cycles job by ID.";
    apply_edits(edits::Batch), false, "Build and modify the house in one undoable batch. Pass expected_revision from get_state. Use preview to validate first. Operations use the active floor unless changed in the batch.";
    history(projects::History), false, "Undo or redo one editor action, including a complete batch of MCP edits.";
    refresh_catalog(Empty), true, "Rescan local libraries for newly installed packages and user imports without downloading anything. Poll get_state until catalogue_loading is false.";
    search_catalog(catalogue::Search), true, "Search all installed furniture, stairs, doors and windows. Use next_offset to page, asset as the exact placement ID. Includes bundled, downloaded packages and user imports.";
    get_asset(catalogue::Asset), true, "Inspect a catalogue entry, credits, preview and mesh status. Downloaded geometry and material slots load on placement.";
    list_finishes(catalogue::Finishes), true, "Find available finish textures and optional palettes to use in paint and roof edits.";
}

impl Session<'_> {
    fn ensure_ready(&self, name: &str) -> Result<(), String> {
        let e = &self.editor;
        if e.screen == Screen::Home && !matches!(name, "new_project" | "open_project") {
            return Err("No open plan. Call new_project or open_project first.".into());
        }
        if e.confirm.is_some()
            || e.floor_dialog.is_some()
            || e.bundle.is_some()
            || e.gallery.open
            || e.shortcuts
            || self.libraries.open
            || self.libraries.repair_open
            || e.gesture.is_some()
            || e.start.is_some()
            || e.trace.capturing()
            || (e.screen == Screen::Editor
                && (e.draft_changed() || e.name_draft.trim() != e.project.name))
        {
            return Err(
                "Finish the current editor action or dialog before making MCP changes.".into(),
            );
        }
        Ok(())
    }
    fn get_state(&self, _: Empty) -> ToolResult {
        let e = &self.editor;
        let p = &e.project;
        let project = (e.screen == Screen::Editor).then(|| {
            let floors: Vec<_> = p.levels().enumerate().map(|(i,f)| json!({
                "floor":i, "name":p.level_label(i), "elevation":p.elevation(i),
                "walls": f.walls.len(), "openings":f.openings.len(), "items":f.furniture.len(),
            })).collect();
            json!({
                "name": p.name, "id":e.local_id, "dirty":e.dirty(), "floor":p.active, "floors":floors,
                "rooms":e.rooms.iter().enumerate().map(|(i,r)|inspect::room_summary(p,r,i,e.floor_areas[i])).collect::<Vec<_>>(),
                "selection":e.selected.iter().copied().map(inspect::target).collect::<Vec<_>>(),
                "view":if e.whole_house {"house"} else if e.full_3d {"3d"} else {"plan"},
                "roof":p.roof, "environment":p.environment,
                "camera":camera::camera_state(self.view),"plan_center":[e.camera.center.x,e.camera.center.y],"plan_scale":e.camera.scale,
                "saved_views":p.views.iter().map(|v| &v.name).collect::<Vec<_>>(),
                "can_undo":e.can_undo(),"can_redo":e.can_redo()
            })
        });
        success(json!({
            "mode":if self.headless {"headless"} else {"desktop"},
            "access":if e.mcp.read_only {"read_only"} else {"edit"},
            "revision":e.revision, "project":project,
            "catalogue_size":self.catalog.items.len(),"sources":catalogue::counts(self.catalog), "catalogue_loading":e.import_busy(),
            "models_loading":self.libraries.loading(),"missing":self.libraries.unavailable,
            "render_busy":self.photo.busy(),
            "units":"metres, degrees clockwise in plan, +x right, +y down, floors start at 0"
        }))
    }
}

#[cfg(test)]
mod tests;
