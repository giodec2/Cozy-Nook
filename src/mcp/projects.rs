use super::*;
use crate::{model::Project, storage};

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct New {
    name: String,
    /// Omit for a blank plan.
    template: Option<Template>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum Template {
    Elm,
    Linden,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Open {
    /// Managed ID from list_projects. File paths are not accepted.
    id: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Save {
    /// Supply the current project ID to update it with version history. Omit to save as a new project.
    update_id: Option<String>,
    expected_revision: Option<u64>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct History {
    action: Action,
    expected_revision: Option<u64>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum Action {
    Undo,
    Redo,
}

impl Session<'_> {
    pub(super) fn check_revision(&self, revision: Option<u64>) -> Result<(), String> {
        if revision.is_some_and(|r| r != self.editor.revision) {
            return Err(format!(
                "Plan changed. Read the current state (revision {}) before retrying.",
                self.editor.revision
            ));
        }
        Ok(())
    }

    fn can_replace(&self) -> Result<(), String> {
        if self.editor.screen == Screen::Editor && self.editor.dirty() {
            return Err(
                "This plan has unsaved changes. Save it before opening a different project.".into(),
            );
        }
        Ok(())
    }

    fn open(&mut self, project: Project, id: Option<String>) -> ToolResult {
        project.validate()?;
        self.editor.open_document(project, None);
        self.editor.local_id = id;
        self.editor.screen = Screen::Editor;
        self.view.reset_document();
        self.fit_scene();
        self.get_state(Empty {})
    }

    pub(super) fn fit_scene(&mut self) {
        self.editor.fit_scene = false;
        self.editor.reset_camera = false;
        self.view.reset();
        self.view.update_framing(self.editor, true);
    }

    pub(super) fn after_edit(&mut self) {
        if self.editor.fit_scene {
            self.fit_scene();
        } else {
            self.view.update_framing(self.editor, true);
        }
    }

    pub(super) fn list_projects(&self, _: Empty) -> ToolResult {
        let list = storage::list_projects_in(&storage::projects_dir()?);
        success(json!({"projects":list.iter().map(|p|&p.meta).collect::<Vec<_>>()}))
    }

    pub(super) fn new_project(&mut self, args: New) -> ToolResult {
        self.can_replace()?;
        let mut project = match args.template {
            Some(Template::Elm) => self.editor.sample.clone(),
            Some(Template::Linden) => crate::samples::linden(self.catalog),
            None => Project::default(),
        };
        project.name = args.name.trim().to_owned();
        self.open(project, None)
    }

    pub(super) fn open_project(&mut self, args: Open) -> ToolResult {
        self.can_replace()?;
        let project = storage::load_local_project_in(&storage::projects_dir()?, &args.id)?;
        self.open(project, Some(args.id))
    }

    pub(super) fn save_project(&mut self, args: Save) -> ToolResult {
        self.check_revision(args.expected_revision)?;
        if args.update_id.is_some() && self.editor.local_id != args.update_id {
            return Err(
                "Only the current local project can be updated. Omit update_id to save a new copy."
                    .into(),
            );
        }
        let id = self.editor.save_managed(args.update_id.is_none())?;
        success(json!({"id":id,"name":self.editor.project.name,"revision":self.editor.revision}))
    }

    pub(super) fn history(&mut self, args: History) -> ToolResult {
        self.check_revision(args.expected_revision)?;
        match args.action {
            Action::Undo if self.editor.can_undo() => self.editor.undo(),
            Action::Redo if self.editor.can_redo() => self.editor.redo(),
            _ => return Err("No such history step available.".into()),
        }
        self.after_edit();
        self.get_state(Empty {})
    }
}
