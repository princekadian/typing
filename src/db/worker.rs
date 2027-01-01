//! Runs database work on one background thread, in order.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Sender, channel};
use std::thread::JoinHandle;

use super::repository::Repository;
use super::{DbError, unix_now};

type Job = Box<dyn FnOnce(&mut Repository) + Send>;

pub struct Worker {
    jobs: Option<Sender<Job>>,
    thread: Option<JoinHandle<()>>,
}

impl Worker {
    /// Starts the thread and opens the database on it, so startup does not wait for the disk.
    /// `warn` receives a message when the stored history cannot be used.
    pub fn start(
        path: PathBuf,
        warn: impl FnOnce(String) + Send + 'static,
    ) -> std::io::Result<Self> {
        let (jobs, queue) = channel::<Job>();
        let thread = std::thread::Builder::new().name("database".into()).spawn(move || {
            let (repo, warning) = open_or_recover(&path);
            if let Some(w) = warning {
                tracing::error!("{w}");
                warn(w);
            }
            let Some(mut repo) = repo else { return };
            for job in queue {
                job(&mut repo);
            }
        })?;
        Ok(Self { jobs: Some(jobs), thread: Some(thread) })
    }

    /// Queues work. Returns immediately.
    pub fn run(&self, job: impl FnOnce(&mut Repository) + Send + 'static) {
        let sent = self.jobs.as_ref().is_some_and(|j| j.send(Box::new(job)).is_ok());
        if !sent {
            tracing::error!("the database thread is not running");
        }
    }
}

impl Drop for Worker {
    /// Finishes queued writes before the application exits.
    fn drop(&mut self) {
        self.jobs = None;
        if let Some(t) = self.thread.take()
            && t.join().is_err()
        {
            tracing::error!("the database thread panicked");
        }
    }
}

/// Opens the database. A file that is not a database is moved aside and a new one is started.
/// For any other failure, typing still works with a temporary database.
pub fn open_or_recover(path: &Path) -> (Option<Repository>, Option<String>) {
    let error = match Repository::open(path) {
        Ok(repo) => return (Some(repo), None),
        Err(e) => e,
    };
    let damaged = matches!(
        &error,
        DbError::Sqlite(rusqlite::Error::SqliteFailure(e, _))
            if matches!(e.code, rusqlite::ErrorCode::NotADatabase | rusqlite::ErrorCode::DatabaseCorrupt)
    );
    if damaged {
        let aside = path.with_extension(format!("damaged-{}.db", unix_now()));
        if std::fs::rename(path, &aside).is_ok() {
            // Stale companions must not be applied to the new file.
            for suffix in ["-wal", "-shm"] {
                let companion = |p: &Path| {
                    let mut name = p.as_os_str().to_owned();
                    name.push(suffix);
                    PathBuf::from(name)
                };
                let _ = std::fs::rename(companion(path), companion(&aside));
            }
            if let Ok(repo) = Repository::open(path) {
                let note = format!(
                    "Your history was damaged and a new one was started. The old file is {}.",
                    aside.display()
                );
                return (Some(repo), Some(note));
            }
        }
    }
    (
        Repository::in_memory().ok(),
        Some(format!("History is unavailable ({error}). Results of this run will not be kept.")),
    )
}
