//! Some results arrive later, from the existing GPU readback or bundle worker.
use super::*;
use crate::{
    bundle::{Completed, Job},
    storage,
};
use std::path::PathBuf;
use tokio::sync::oneshot::Sender;

pub(super) enum Output {
    Ready(CallToolResult),
    Viewport,
    Bundle(PathBuf, Job),
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Export {
    format: Format,
    expected_revision: Option<u64>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum Format {
    Nook,
    Pdf,
    Bundle,
}

pub(super) struct ExportReply {
    path: PathBuf,
    result: Sender<Reply>,
}

pub(crate) struct Capture(Sender<Reply>, std::time::Instant);

impl Capture {
    pub fn expired(&self) -> bool {
        self.0.is_closed() || self.1.elapsed().as_secs() >= 12
    }
    pub fn unavailable(self) {
        let _ = self.0.send(Err(
            "The 3D view is not ready. Show it and retry after loading finishes.".into(),
        ));
    }

    pub fn send(self, image: &bevy::prelude::Image, revision: u64) {
        let image = image.clone();
        std::thread::spawn(move || {
            let reply = image
                .try_into_dynamic()
                .map_err(|e| e.to_string())
                .and_then(|image| preview(json!({"revision":revision,"source":"viewport"}), image));
            let _ = self.0.send(reply);
        });
    }
}

fn image_reply(data: Value, bytes: &[u8], mime: &str) -> CallToolResult {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let mut reply = CallToolResult::structured(data);
    reply.content.push(rmcp::model::ContentBlock::image(
        STANDARD.encode(bytes),
        mime,
    ));
    reply
}

pub(super) fn image_result(data: Value, bytes: &[u8], mime: &str) -> ToolResult {
    Ok(Output::Ready(image_reply(data, bytes, mime)))
}

pub(super) fn preview(data: Value, image: image::DynamicImage) -> Reply {
    let mut jpeg = vec![];
    let small = if image.width().max(image.height()) > 1024 {
        image.resize(1024, 1024, image::imageops::FilterType::Triangle)
    } else {
        image
    }
    .into_rgb8();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 88)
        .encode_image(&small)
        .map_err(|e| e.to_string())?;
    Ok(image_reply(data, &jpeg, "image/jpeg"))
}

impl Desktop {
    pub fn complete_export(&mut self, outcome: &Result<Completed, String>) {
        if let Some(ExportReply { path, result }) = self.export.take() {
            let _ = result.send(match outcome {
                Ok(Completed::Exported(message)) => Ok(CallToolResult::structured(
                    json!({"path":path,"message":message}),
                )),
                _ => Err(outcome
                    .as_ref()
                    .err()
                    .cloned()
                    .unwrap_or_else(|| "Export did not finish.".into())),
            });
        }
    }
}

impl Session<'_> {
    pub(super) fn respond(&mut self, pending: server::Pending) {
        let server::Pending { request, result } = pending;
        let name = request.name.clone();
        let revision = self.editor.revision;
        let mut reply = self.call(request);
        if self.headless
            && revision != self.editor.revision
            && let Err(error) = self.editor.checkpoint()
            && let Ok(Output::Ready(value)) = &mut reply
            && let Some(data) = &mut value.structured_content
        {
            data["warning"] = json!(format!(
                "Edit applied in memory. Recovery failed: {error}. Use save_project."
            ));
            *value = CallToolResult::structured(data.take());
        }
        if !self.headless {
            let status = if reply.is_err() {
                "Request failed"
            } else {
                "Last request"
            };
            self.editor.mcp.message = Some((
                format!("{status} · {}", name.replace('_', " ")),
                reply.is_err(),
            ));
        }
        let _ = match reply {
            Ok(Output::Ready(value)) => result.send(Ok(value)),
            Err(e) => result.send(Err(e)),
            Ok(Output::Viewport) => {
                self.editor.mcp.capture = Some(Capture(result, std::time::Instant::now()));
                return;
            }
            Ok(Output::Bundle(path, job)) => {
                self.editor.mcp.export = Some(ExportReply { path, result });
                if self.headless {
                    self.editor.mcp.complete_export(&job.finish());
                } else {
                    self.editor.bundle = Some(job);
                }
                return;
            }
        };
    }

    pub(super) fn capture_viewport(&self, _: Empty) -> ToolResult {
        if self.headless {
            return Err(
                "Use inspect_floor(image=true) or request a Cycles render in headless mode.".into(),
            );
        }
        if self.editor.screen != Screen::Editor || !(self.editor.full_3d || self.editor.preview) {
            return Err("Show a 3D view first.".into());
        }
        self.ready_for_output()?;
        Ok(Output::Viewport)
    }

    pub(super) fn export_project(&self, args: Export) -> ToolResult {
        self.check_revision(args.expected_revision)?;
        let p = &self.editor.project;
        let folder = storage::app_data_dir()?.join("exports");
        std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
        let ext = match args.format {
            Format::Nook => "nook",
            Format::Pdf => "pdf",
            Format::Bundle => "nookbundle",
        };
        let path = folder.join(format!(
            "{}-{}.{ext}",
            storage::sanitize_filename(&p.name, "Plan"),
            storage::new_project_id(&p.name)
        ));
        match args.format {
            Format::Nook => p.save(&path)?,
            Format::Pdf => {
                self.ready_for_output()?;
                crate::print::save(p, self.catalog, &path)?;
            }
            Format::Bundle => {
                let job = Job::save(p.clone(), None, path.clone(), storage::libraries_dir()?);
                return Ok(Output::Bundle(path, job));
            }
        }
        success(json!({"path":path}))
    }
}
