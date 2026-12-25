//! The record of every resource a run creates. The intent is on disk before the resource exists, so a run
//! that dies at any moment leaves enough behind to clean up after it.

use std::fs::{DirBuilder, File, OpenOptions, TryLockError};
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Resource {
    Container(String),
    Network(String),
    Volume(String),
    Image(String),
    Database { container: String, name: String },
}

#[derive(Debug, thiserror::Error)]
pub enum JournalError {
    #[error("journal {}: {source}", path.display())]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("journal {} is in use by a running Skew", .0.display())]
    Locked(PathBuf),
    #[error("journal {} is damaged at line {line}", path.display())]
    Corrupt { path: PathBuf, line: usize },
}

pub const FILE_NAME: &str = "journal.jsonl";

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Event {
    Intent,
    Created,
    Removed,
}

#[derive(Serialize, Deserialize)]
struct Line {
    event: Event,
    resource: Resource,
}

/// Holds the lock on its file for as long as it lives. Cleanup skips a locked journal.
#[derive(Debug)]
pub struct Journal {
    file: File,
    path: PathBuf,
}

impl Drop for Journal {
    /// A child process that is just being started holds a copy of the file, and with it the lock.
    fn drop(&mut self) {
        let _ = self.file.unlock();
    }
}

/// A panic elsewhere must not keep cleanup from using the journal.
pub(super) fn locked(journal: &Mutex<Journal>) -> MutexGuard<'_, Journal> {
    journal.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Journal {
    /// Creates the run's folder and an empty journal in it.
    pub fn create(dir: &Path) -> Result<Journal, JournalError> {
        let path = dir.join(FILE_NAME);
        let open = || {
            DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
            let file = OpenOptions::new()
                .append(true)
                .create_new(true)
                .mode(0o600)
                .open(&path)?;
            // Without this, a power failure could lose the file's name while keeping its contents.
            File::open(dir)?.sync_all()?;
            Ok(file)
        };
        let file = open().map_err(|source| io(&path, source))?;
        lock(file, path)
    }

    /// Opens the journal of a run that has ended, to record its cleanup.
    pub fn open(path: &Path) -> Result<Journal, JournalError> {
        let file = OpenOptions::new()
            .read(true)
            .append(true)
            .open(path)
            .map_err(|source| io(path, source))?;
        let journal = lock(file, path.into())?;
        // Drop a half-written last line, or the next one would be joined to it.
        let (_, complete) = read(path)?;
        journal
            .file
            .set_len(complete)
            .map_err(|source| io(path, source))?;
        Ok(journal)
    }

    /// On disk before it returns. Call it before creating the resource.
    pub fn intend(&mut self, r: &Resource) -> Result<(), JournalError> {
        self.write(Event::Intent, r)
    }

    pub fn created(&mut self, r: &Resource) -> Result<(), JournalError> {
        self.write(Event::Created, r)
    }

    pub fn removed(&mut self, r: &Resource) -> Result<(), JournalError> {
        self.write(Event::Removed, r)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Everything that may still exist, in the order it was first created.
    pub fn outstanding(path: &Path) -> Result<Vec<Resource>, JournalError> {
        let mut open: Vec<Resource> = Vec::new();
        for Line { event, resource } in read(path)?.0 {
            match event {
                Event::Removed => open.retain(|r| {
                    let inside = matches!((r, &resource),
                        (Resource::Database { container, .. }, Resource::Container(c)) if container == c);
                    *r != resource && !inside
                }),
                _ if open.contains(&resource) => {}
                _ => open.push(resource),
            }
        }
        Ok(open)
    }

    fn write(&mut self, event: Event, resource: &Resource) -> Result<(), JournalError> {
        let line = Line {
            event,
            resource: resource.clone(),
        };
        let mut text = serde_json::to_string(&line).expect("a line is always valid JSON");
        text.push('\n');
        self.file
            .write_all(text.as_bytes())
            .and_then(|()| self.file.sync_data())
            .map_err(|source| io(&self.path, source))
    }
}

fn io(path: &Path, source: std::io::Error) -> JournalError {
    JournalError::Io {
        path: path.into(),
        source,
    }
}

fn lock(file: File, path: PathBuf) -> Result<Journal, JournalError> {
    match file.try_lock() {
        Ok(()) => Ok(Journal { file, path }),
        Err(TryLockError::WouldBlock) => Err(JournalError::Locked(path)),
        Err(TryLockError::Error(source)) => Err(io(&path, source)),
    }
}

/// The complete lines, and their total length in bytes.
fn read(path: &Path) -> Result<(Vec<Line>, u64), JournalError> {
    let bytes = std::fs::read(path).map_err(|source| io(path, source))?;
    let complete = bytes.iter().rposition(|b| *b == b'\n').map_or(0, |n| n + 1);
    let lines = bytes[..complete]
        .split_inclusive(|b| *b == b'\n')
        .enumerate()
        .map(|(n, line)| {
            serde_json::from_slice(line).map_err(|_| JournalError::Corrupt {
                path: path.into(),
                line: n + 1,
            })
        })
        .collect::<Result<_, _>>()?;
    Ok((lines, complete as u64))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn container(name: &str) -> Resource {
        Resource::Container(name.into())
    }

    /// A journal, its path, and the folder that must outlive both.
    fn journal() -> (Journal, PathBuf, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let run = dir.path().join("run");
        (Journal::create(&run).unwrap(), run.join(FILE_NAME), dir)
    }

    fn append(path: &Path, text: &str) {
        let old = std::fs::read_to_string(path).unwrap();
        std::fs::write(path, old + text).unwrap();
    }

    #[test]
    fn intent_without_created_is_outstanding() {
        let (mut j, path, _dir) = journal();
        j.intend(&container("a")).unwrap();
        // Read while the journal is still open: the line must be there already.
        assert_eq!(Journal::outstanding(&path).unwrap(), [container("a")]);
    }

    #[test]
    fn removed_is_not_outstanding() {
        let (mut j, path, _dir) = journal();
        for name in ["a", "b"] {
            j.intend(&container(name)).unwrap();
            j.created(&container(name)).unwrap();
        }
        j.removed(&container("a")).unwrap();
        assert_eq!(Journal::outstanding(&path).unwrap(), [container("b")]);
    }

    #[test]
    fn a_name_used_again_is_outstanding_again() {
        let (mut j, path, _dir) = journal();
        j.intend(&container("a")).unwrap();
        j.removed(&container("a")).unwrap();
        j.intend(&container("a")).unwrap();
        assert_eq!(Journal::outstanding(&path).unwrap(), [container("a")]);
    }

    #[test]
    fn same_name_of_another_kind_is_another_resource() {
        let (mut j, path, _dir) = journal();
        j.intend(&container("a")).unwrap();
        j.intend(&Resource::Network("a".into())).unwrap();
        j.removed(&container("a")).unwrap();
        assert_eq!(
            Journal::outstanding(&path).unwrap(),
            [Resource::Network("a".into())]
        );
    }

    #[test]
    fn databases_go_with_their_container() {
        let (mut j, path, _dir) = journal();
        j.intend(&container("pg")).unwrap();
        j.intend(&Resource::Database {
            container: "pg".into(),
            name: "d".into(),
        })
        .unwrap();
        assert_eq!(Journal::outstanding(&path).unwrap().len(), 2);
        j.removed(&container("pg")).unwrap();
        assert!(Journal::outstanding(&path).unwrap().is_empty());
    }

    #[test]
    fn truncated_last_line_is_tolerated() {
        let (mut j, path, _dir) = journal();
        j.intend(&container("a")).unwrap();
        drop(j);
        append(&path, "{\"event\":\"remo");
        assert_eq!(Journal::outstanding(&path).unwrap(), [container("a")]);
    }

    #[test]
    fn writing_after_a_truncated_line_keeps_the_journal_readable() {
        let (mut j, path, _dir) = journal();
        j.intend(&container("a")).unwrap();
        drop(j);
        append(&path, "{\"event\":\"remo");
        Journal::open(&path)
            .unwrap()
            .removed(&container("a"))
            .unwrap();
        assert!(Journal::outstanding(&path).unwrap().is_empty());
    }

    #[test]
    fn corrupt_middle_line_is_an_error() {
        let (mut j, path, _dir) = journal();
        j.intend(&container("a")).unwrap();
        append(&path, "garbage\n");
        j.intend(&container("b")).unwrap();
        assert!(matches!(
            Journal::outstanding(&path),
            Err(JournalError::Corrupt { line: 2, .. })
        ));
        drop(j);
        assert!(matches!(
            Journal::open(&path),
            Err(JournalError::Corrupt { line: 2, .. })
        ));
    }

    #[test]
    fn second_lock_is_refused() {
        let (j, path, _dir) = journal();
        assert!(matches!(Journal::open(&path), Err(JournalError::Locked(_))));
        drop(j);
        Journal::open(&path).unwrap();
    }

    #[test]
    fn an_existing_run_is_never_reused() {
        let (j, path, _dir) = journal();
        drop(j);
        assert!(Journal::create(path.parent().unwrap()).is_err());
    }

    #[test]
    fn files_have_mode_0600() {
        let (_j, path, _dir) = journal();
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&path), 0o600);
        assert_eq!(mode(path.parent().unwrap()), 0o700);
    }
}
