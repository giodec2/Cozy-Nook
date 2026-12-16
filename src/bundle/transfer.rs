//! Share a stable plan snapshot. Cancellation is available until the final file commit.
use super::{ImportedBundle, Project, read_bundle, write_bundle};
use bevy_egui::egui;
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    thread::JoinHandle,
    time::Duration,
};

#[derive(Default, Clone, Copy)]
enum Stage {
    #[default]
    Preparing,
    Checking(usize),
    Cancelling,
    Committing,
}

#[derive(Default)]
pub(super) struct Progress(Mutex<Stage>);

impl Progress {
    pub(super) fn check(&self) -> Result<(), String> {
        let mut stage = self.0.lock().unwrap();
        *stage = match *stage {
            Stage::Cancelling => return Err("Bundle transfer cancelled.".into()),
            Stage::Checking(n) => Stage::Checking(n + 1),
            _ => Stage::Checking(1),
        };
        Ok(())
    }

    pub(super) fn check_cancelled(&self) -> Result<(), String> {
        if matches!(*self.0.lock().unwrap(), Stage::Cancelling) {
            return Err("Bundle transfer cancelled.".into());
        }
        Ok(())
    }

    pub(super) fn commit(&self) -> Result<(), String> {
        let mut stage = self.0.lock().unwrap();
        if matches!(*stage, Stage::Cancelling) {
            return Err("Bundle transfer cancelled.".into());
        }
        *stage = Stage::Committing;
        Ok(())
    }

    pub(super) fn cancel(&self) {
        let mut stage = self.0.lock().unwrap();
        if !matches!(*stage, Stage::Committing) {
            *stage = Stage::Cancelling;
        }
    }
}

pub enum Completed {
    Imported(Box<ImportedBundle>),
    Exported(String),
}

pub struct Job {
    title: &'static str,
    progress: Arc<Progress>,
    worker: JoinHandle<Result<Completed, String>>,
}

impl Job {
    fn start(
        title: &'static str,
        run: impl FnOnce(&Progress) -> Result<Completed, String> + Send + 'static,
    ) -> Self {
        let progress = Arc::<Progress>::default();
        let state = progress.clone();
        let worker = std::thread::spawn(move || run(&state));
        Self {
            title,
            progress,
            worker,
        }
    }

    pub fn open(path: PathBuf, libraries: PathBuf) -> Self {
        Self::start("Opening bundle", move |state| {
            let bundle = read_bundle(&path, &libraries, state)?;
            Ok(Completed::Imported(Box::new(bundle)))
        })
    }

    pub fn save(
        project: Project,
        preview: Option<PathBuf>,
        path: PathBuf,
        libraries: PathBuf,
    ) -> Self {
        Self::start("Sharing project", move |state| {
            let png = preview
                .and_then(|path| std::fs::read(path).ok())
                .unwrap_or_else(|| crate::storage::render_plan_thumbnail(&project));
            let report = write_bundle(&project, &libraries, Some(&png), &path, state)?;
            let n = report.embedded_count;
            let unit = if n == 1 { "model" } else { "models" };
            Ok(Completed::Exported(format!(
                "Exported bundle with {n} extra {unit} to {}",
                path.display()
            )))
        })
    }

    pub fn ready(&self) -> bool {
        self.worker.is_finished()
    }

    pub fn cancel(&self) {
        self.progress.cancel();
    }

    pub fn finish(self) -> Result<Completed, String> {
        self.worker
            .join()
            .unwrap_or_else(|_| Err("Bundle worker stopped. Please retry.".into()))
    }

    pub fn show(&self, ctx: &egui::Context) {
        let stage = *self.progress.0.lock().unwrap();
        let modal = egui::Modal::new(egui::Id::new("bundle_transfer")).show(ctx, |ui| {
            ui.set_width(286.);
            ui.heading(self.title);
            ui.add_space(8.);
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(match stage {
                    Stage::Preparing => "Preparing plan…".to_string(),
                    Stage::Checking(n) => format!("Checking model files · {n}"),
                    Stage::Cancelling => "Cancelling…".to_string(),
                    Stage::Committing => "Finishing transfer…".to_string(),
                });
            });
            ui.add_space(10.);
            if ui
                .add_enabled(
                    matches!(stage, Stage::Preparing | Stage::Checking(_)),
                    egui::Button::new("Cancel"),
                )
                .clicked()
            {
                self.cancel();
            }
        });
        if modal.should_close() {
            self.cancel();
        }
        ctx.request_repaint_after(Duration::from_millis(50));
    }
}
