use super::*;
use crate::scene::QUALITY_PRESETS;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Render {
    /// Draft (960), Fine (1600), Print (2400) or Ultra (3200). Default Draft.
    quality: Option<String>,
    expected_revision: Option<u64>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Status {
    job_id: Option<u64>,
    /// Return a preview up to 1024 pixels when complete.
    image: Option<bool>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Cancel {
    job_id: u64,
}

impl Session<'_> {
    pub(super) fn ready_for_output(&self) -> Result<(), String> {
        if self.editor.import_busy() || self.libraries.loading() {
            return Err("Models are loading. Check get_state and retry when ready.".into());
        }
        let missing: Vec<_> = self
            .editor
            .project
            .asset_ids()
            .filter(|id| {
                id.contains(':') && self.catalog.get(id).is_none_or(|a| a.model.is_empty())
            })
            .collect();
        if !missing.is_empty() {
            return Err(format!(
                "Restore the following models in the library before output: {}",
                missing.join(", ")
            ));
        }
        Ok(())
    }

    pub(super) fn start_render(&mut self, args: Render) -> ToolResult {
        self.check_revision(args.expected_revision)?;
        self.ready_for_output()?;
        if self.photo.busy() {
            return Err("A render is already running. Call render_status.".into());
        }
        let project = &self.editor.project;
        if project
            .levels()
            .all(|l| l.walls.is_empty() && l.furniture.is_empty())
        {
            return Err("Add walls or items before starting a render.".into());
        }
        let quality = args.quality.unwrap_or_else(|| "Draft".into());
        let index = QUALITY_PRESETS
            .iter()
            .position(|(name, ..)| name.eq_ignore_ascii_case(&quality))
            .ok_or("Choose Draft, Fine, Print or Ultra.")?;
        let path = self.photo.start_auto_render(&project.name)?;
        self.view.photo_quality = index;
        self.editor
            .notify("MCP · Rendering with Blender Cycles…", false);
        let (_, _, resolution, samples) = self.view.photo_camera();
        success(
            json!({"job_id":self.photo.job_id,"status":"queued","path":path,"quality":QUALITY_PRESETS[index].0,
            "resolution":resolution,"samples":samples,"revision":self.editor.revision}),
        )
    }

    pub(super) fn cancel_render(&mut self, args: Cancel) -> ToolResult {
        if args.job_id != self.photo.job_id || !self.photo.busy() {
            return Err("No matching render in progress.".into());
        }
        self.photo.cancel();
        success(json!({"job_id":args.job_id,"status":"cancelling"}))
    }

    pub(super) fn render_status(&self, args: Status) -> ToolResult {
        let photo = &self.photo;
        if args.job_id.is_some_and(|id| id != photo.job_id) {
            return Err("That job is no longer the current render.".into());
        }
        let status = if photo.busy() {
            if photo.cancelled() {
                "cancelling"
            } else {
                "rendering"
            }
        } else if photo.last_error.is_some() {
            if photo.cancelled() {
                "cancelled"
            } else {
                "failed"
            }
        } else if photo.last_render.is_some() {
            "complete"
        } else {
            "idle"
        };
        let mut data = json!({"job_id":photo.job_id,"status":status,"error":photo.last_error});
        if let Ok(progress) = photo.progress.lock() {
            data["device"] = json!(progress.device);
            data["samples"] = json!(progress.samples);
            if photo.busy() {
                data["elapsed_seconds"] = json!(progress.started.map(|s| s.elapsed().as_secs()));
            }
        }
        if status == "complete"
            && let Some(path) = &photo.last_render
        {
            data["path"] = json!(path);
            if args.image == Some(true) {
                let image = image::open(path).map_err(|e| format!("Cannot read render: {e}"))?;
                return output::preview(data, image).map(output::Output::Ready);
            }
        }
        success(data)
    }
}
