//! Automatic recovery never overwrites the user's last explicit save.
use crate::{model::Project, storage};
use std::{
    fs,
    path::{Path, PathBuf},
    thread::JoinHandle,
    time::{Duration, Instant},
};

const INTERVAL: Duration = Duration::from_secs(10);

#[derive(Default)]
pub struct Recovery {
    path: Option<PathBuf>,
    last_attempt: Option<Instant>,
    revision: Option<u64>,
    worker: Option<JoinHandle<Result<(), String>>>,
}

impl Recovery {
    pub fn tick(
        &mut self,
        now: Instant,
        dir: &Path,
        plan: &Project,
        revision: u64,
    ) -> Result<(), String> {
        if self.worker.as_ref().is_some_and(|job| !job.is_finished()) {
            return Ok(());
        }
        self.finish()?;
        let last = *self.last_attempt.get_or_insert(now);
        if self.revision == Some(revision) || now.duration_since(last) < INTERVAL {
            return Ok(());
        }
        self.last_attempt = Some(now);
        let path = self.destination(dir, plan)?.to_owned();
        let copy = plan.clone();
        self.revision = Some(revision);
        self.worker = Some(std::thread::spawn(move || copy.save(&path)));
        Ok(())
    }

    fn destination(&mut self, dir: &Path, plan: &Project) -> Result<&Path, String> {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        Ok(self.path.get_or_insert_with(|| {
            dir.join(format!("{}.nook", storage::new_project_id(&plan.name)))
        }))
    }

    /// The headless client may close the pipe immediately after a successful response.
    pub fn checkpoint(&mut self, dir: &Path, plan: &Project, revision: u64) -> Result<(), String> {
        self.finish()?;
        if self.revision != Some(revision) {
            plan.save(self.destination(dir, plan)?)?;
            self.revision = Some(revision);
        }
        Ok(())
    }

    fn finish(&mut self) -> Result<(), String> {
        if let Some(worker) = self.worker.take()
            && let Err(error) = worker
                .join()
                .unwrap_or_else(|_| Err("Recovery writer stopped".into()))
        {
            self.revision = None;
            return Err(error);
        }
        Ok(())
    }

    pub fn clear(&mut self) -> Result<(), String> {
        // Join first so an in-flight write cannot recreate a discarded recovery file.
        let _ = self.finish();
        let old = std::mem::take(self);
        if let Some(path) = old.path
            && let Err(error) = fs::remove_file(path)
            && error.kind() != std::io::ErrorKind::NotFound
        {
            return Err(error.to_string());
        }
        Ok(())
    }

    pub fn backed_up(&self, revision: u64) -> bool {
        self.worker.is_none() && self.revision == Some(revision)
    }
}

pub struct Draft {
    pub path: PathBuf,
    pub name: String,
    pub saved: u64,
}

pub fn list(dir: &Path) -> Vec<Draft> {
    let mut drafts: Vec<_> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            if path.extension()? != "nook" || !entry.file_type().ok()?.is_file() {
                return None;
            }
            let plan = Project::load(&path).ok()?;
            Some(Draft {
                saved: storage::file_mtime(&path),
                path,
                name: plan.name,
            })
        })
        .collect();
    drafts.sort_by_key(|draft| std::cmp::Reverse(draft.saved));
    drafts
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unsaved_edits_survive_an_interrupted_session_and_clean_up_after_save() {
        let home = tempfile::tempdir().unwrap();
        let now = Instant::now();
        let mut writer = Recovery::default();
        let mut plan = Project::demo();
        writer.tick(now, home.path(), &plan, 1).unwrap();
        writer
            .tick(now + Duration::from_secs(12), home.path(), &plan, 1)
            .unwrap();
        writer.finish().unwrap();
        let drafts = list(home.path());
        assert_eq!(drafts.len(), 1);
        assert_eq!(Project::load(&drafts[0].path).unwrap(), plan);
        plan.name = "Next iteration".into();
        writer
            .tick(now + Duration::from_secs(30), home.path(), &plan, 2)
            .unwrap();
        writer.clear().unwrap();
        assert!(list(home.path()).is_empty());
    }
}
