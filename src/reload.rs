//! Hot reload (REQ-DATA-003, ADR-0006): watches a project's KDL and every sound file it names, and when one is
//! saved, loads the project again and switches the controller to it. A broken save keeps the old content
//! playing and reports why. Call `check` from the game loop; it looks at the files at most every `interval`.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use crate::clip::Library;
use crate::data::Project;
use crate::engine::{self, Controller, LoadedProject};

pub struct HotReload {
    path: PathBuf,
    files: Vec<(PathBuf, Option<SystemTime>)>,
    next: Instant,
    /// How often `check` looks at the files (default 0.25 s).
    pub interval: Duration,
}

fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// The KDL file and every sound file it names, with their modification times now.
fn watched(path: &Path, project: &Project) -> Vec<(PathBuf, Option<SystemTime>)> {
    let mut files = vec![path.to_path_buf()];
    files.extend(project.sounds.iter().map(|s| s.file.clone()));
    for c in &project.cues {
        files.extend(
            c.sections
                .iter()
                .flat_map(|s| s.files.iter().map(|f| f.file.clone())),
        );
        files.extend(c.stingers.iter().map(|s| s.file.clone()));
    }
    files.sort();
    files.dedup();
    files
        .into_iter()
        .map(|f| (modified(&f), f))
        .map(|(t, f)| (f, t))
        .collect()
}

impl HotReload {
    /// Watches `path`, the KDL file `project` was loaded from.
    pub fn new(path: &Path, project: &Project) -> HotReload {
        HotReload {
            path: path.to_path_buf(),
            files: watched(path, project),
            next: Instant::now(),
            interval: Duration::from_millis(250),
        }
    }

    /// `None` when nothing changed. Otherwise loads the project again: `Ok` with it once the controller has
    /// switched to it (`Controller::reload`), or `Err` with the reason while the old content plays on.
    pub fn check(
        &mut self,
        lib: &Library,
        ctl: &mut Controller,
    ) -> Option<Result<Arc<LoadedProject>, String>> {
        let now = Instant::now();
        if now < self.next {
            return None;
        }
        self.next = now + self.interval;
        let mut changed = false;
        for (f, t) in &mut self.files {
            let m = modified(f);
            if m != *t {
                *t = m;
                changed = true;
            }
        }
        if !changed {
            return None;
        }
        Some(match engine::load_project(lib, &self.path) {
            Ok(p) => match ctl.reload(&p) {
                Ok(()) => {
                    self.files = watched(&self.path, &p.def);
                    Ok(p)
                }
                Err(e) => Err(e.to_string()),
            },
            Err(e) => Err(e.to_string()),
        })
    }
}
