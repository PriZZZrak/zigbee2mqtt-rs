//! The log file (zigbee2mqtt's winston `File` transport): `log_directory` / `log_file` with
//! `%TIMESTAMP%`, the `current` link, rotation and the removal of old log directories.

use std::fs::{self, File, OpenOptions};
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use anyhow::{Context, Result};
use chrono::{DateTime, Local};

use super::{Failing, Sink};

/// winston's `maxsize` with `log_rotation`: the file is rotated once it reaches 10 MB.
const MAX_SIZE: u64 = 10_000_000;
/// winston's `maxFiles` with `log_rotation`: `log.log`, `log1.log` and `log2.log`.
const MAX_FILES: u32 = 3;

/// The paths of this run's log.
pub(super) struct LogFiles {
    /// `log_directory` as set, `%TIMESTAMP%` included
    setting: String,
    timestamp: String,
    directory: PathBuf,
    file_name: String,
    rotation: bool,
    symlink_current: bool,
    keep: u32,
}

impl LogFiles {
    /// `log_directory` and `log_file` with the start time for (their first) `%TIMESTAMP%`.
    pub(super) fn new(
        log_directory: &str,
        advanced: &app::config::AdvancedSettings,
        now: DateTime<Local>,
    ) -> Self {
        let timestamp = timestamp(now);
        Self {
            setting: log_directory.to_string(),
            directory: log_directory.replacen("%TIMESTAMP%", &timestamp, 1).into(),
            file_name: advanced.log_file.replacen("%TIMESTAMP%", &timestamp, 1),
            timestamp,
            rotation: advanced.log_rotation,
            symlink_current: advanced.log_symlink_current,
            keep: advanced.log_directories_to_keep,
        }
    }

    pub(super) fn file_name(&self) -> &str {
        &self.file_name
    }

    /// Creates the directory and, with `log_symlink_current`, points `current` to it.
    pub(super) fn prepare(&self) -> Result<()> {
        fs::create_dir_all(&self.directory).with_context(|| {
            format!("creating the log directory '{}'", self.directory.display())
        })?;
        if self.symlink_current {
            let current = PathBuf::from(self.setting.replacen("%TIMESTAMP%", "current", 1));
            link_current(&current, &format!("./{}", self.timestamp))
                .with_context(|| format!("linking '{}'", current.display()))?;
        }
        Ok(())
    }

    pub(super) fn sink(&self) -> FileSink {
        FileSink {
            path: self.directory.join(&self.file_name),
            rotation: self.rotation,
            file: None,
            size: 0,
            failing: Failing::default(),
        }
    }

    /// zigbee2mqtt `logger.cleanup`: only when each run has its own directory.
    pub(super) fn cleanup(&self) -> Option<Cleanup> {
        if !self.setting.contains("%TIMESTAMP%") {
            return None;
        }
        let root = match self.directory.parent() {
            Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
            _ => PathBuf::from("."),
        };
        Some(Cleanup {
            root,
            keep: usize::try_from(self.keep).unwrap_or(usize::MAX),
        })
    }
}

/// zigbee2mqtt's `%TIMESTAMP%`: local time, `2026-12-15.09-30-05`.
fn timestamp(now: DateTime<Local>) -> String {
    now.format("%Y-%m-%d.%H-%M-%S").to_string()
}

#[cfg(unix)]
fn link_current(current: &Path, target: &str) -> io::Result<()> {
    if fs::symlink_metadata(current).is_ok() {
        fs::remove_file(current)?;
    }
    std::os::unix::fs::symlink(target, current)
}

#[cfg(not(unix))]
fn link_current(_: &Path, _: &str) -> io::Result<()> {
    Err(io::Error::other(
        "symbolic links are supported on Unix only",
    ))
}

/// The removal of old log directories, once the log runs (it logs what it removes).
pub(super) struct Cleanup {
    root: PathBuf,
    keep: usize,
}

impl Cleanup {
    /// Keeps the `log_directories_to_keep` newest entries of the log directories' parent (by
    /// modification time) and removes the rest.
    pub(super) fn run(self) {
        let Ok(entries) = fs::read_dir(&self.root) else {
            return;
        };
        let mut entries: Vec<(PathBuf, SystemTime)> = entries
            .flatten()
            .map(|e| {
                let path = e.path();
                // through a link, as Node's `statSync`
                let meta = fs::metadata(&path).or_else(|_| fs::symlink_metadata(&path));
                let modified = meta.and_then(|m| m.modified());
                (path, modified.unwrap_or(SystemTime::UNIX_EPOCH))
            })
            .collect();
        entries.sort_by_key(|e| std::cmp::Reverse(e.1));
        for (path, _) in entries.into_iter().skip(self.keep) {
            tracing::debug!("Removing old log directory '{}'", path.display());
            if let Err(e) = remove(&path) {
                tracing::error!(
                    "Failed to remove old log directory '{}': {e}",
                    path.display()
                );
            }
        }
    }
}

/// Node's `rmSync(path, {recursive: true, force: true})`.
fn remove(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() => fs::remove_dir_all(path),
        Ok(_) => fs::remove_file(path),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

/// Appends to the log file; with rotation, a file that reached [`MAX_SIZE`] becomes
/// `<name>1<ext>` and a new one starts (winston's `tailable`).
pub(super) struct FileSink {
    path: PathBuf,
    rotation: bool,
    file: Option<BufWriter<File>>,
    /// of the open file
    size: u64,
    failing: Failing,
}

impl FileSink {
    fn open(&mut self) -> io::Result<BufWriter<File>> {
        let mut size = fs::metadata(&self.path).map_or(0, |m| m.len());
        if self.rotation && size >= MAX_SIZE {
            self.rotate()?;
            size = 0;
        }
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
        self.size = size;
        Ok(BufWriter::new(file))
    }

    fn try_write(&mut self, bytes: &[u8]) -> io::Result<()> {
        let file = match self.file.take() {
            Some(file) => file,
            None => self.open()?,
        };
        let file = self.file.insert(file);
        file.write_all(bytes)?;
        self.size += bytes.len() as u64;
        if self.rotation && self.size >= MAX_SIZE {
            if let Some(mut file) = self.file.take() {
                file.flush()?;
            }
            self.rotate()?;
        }
        Ok(())
    }

    /// `log1.log` → `log2.log`, .., `log.log` → `log1.log`; the oldest is overwritten.
    fn rotate(&self) -> io::Result<()> {
        for n in (2..MAX_FILES).rev() {
            let older = self.numbered(n - 1);
            if older.exists() {
                fs::rename(older, self.numbered(n))?;
            }
        }
        fs::rename(&self.path, self.numbered(1))
    }

    /// winston: `<basename><n><ext>` (`log.log` → `log1.log`).
    fn numbered(&self, n: u32) -> PathBuf {
        let stem = self.path.file_stem().unwrap_or_default().to_string_lossy();
        let name = match self.path.extension() {
            Some(ext) => format!("{stem}{n}.{}", ext.to_string_lossy()),
            None => format!("{stem}{n}"),
        };
        self.path.with_file_name(name)
    }

    fn report(&mut self, result: io::Result<()>) {
        if result.is_err() {
            self.file = None;
        }
        let path = &self.path;
        self.failing.report(result, || {
            format!("Writing the log file '{}'", path.display())
        });
    }
}

impl Sink for FileSink {
    fn write(&mut self, bytes: &[u8]) {
        let result = self.try_write(bytes);
        self.report(result);
    }

    fn flush(&mut self) {
        let result = self.file.as_mut().map_or(Ok(()), Write::flush);
        self.report(result);
    }
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;
    use serde_json::json;

    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("z2m-rs-log-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn advanced(options: serde_json::Value) -> app::config::AdvancedSettings {
        serde_json::from_value(options).unwrap()
    }

    /// zigbee2mqtt: `new Date(now - offset).toISOString().slice(0, 19)` with `.` and `-`.
    #[test]
    fn timestamps_are_local_time() {
        let now = Local.with_ymd_and_hms(2026, 3, 7, 9, 5, 1).unwrap();
        assert_eq!(timestamp(now), "2026-03-07.09-05-01");
        let files = LogFiles::new(
            "data/log/%TIMESTAMP%",
            &advanced(json!({"log_file": "z2m_%TIMESTAMP%.log"})),
            now,
        );
        assert_eq!(files.directory, Path::new("data/log/2026-03-07.09-05-01"));
        assert_eq!(files.file_name(), "z2m_2026-03-07.09-05-01.log");
        let cleanup = files.cleanup().unwrap();
        assert_eq!(cleanup.root, Path::new("data/log"));
        assert_eq!(cleanup.keep, 10);
        let fixed = LogFiles::new("/var/log/z2m", &advanced(json!({})), now);
        assert!(fixed.cleanup().is_none(), "no %TIMESTAMP%, nothing removed");
        assert_eq!(fixed.file_name(), "log.log");
    }

    #[test]
    fn prepare_creates_the_directory_and_links_current() {
        let root = temp("prepare");
        let setting = format!("{}/%TIMESTAMP%", root.display());
        let now = Local.with_ymd_and_hms(2026, 3, 7, 9, 5, 1).unwrap();
        let files = LogFiles::new(
            &setting,
            &advanced(json!({"log_symlink_current": true})),
            now,
        );
        files.prepare().unwrap();
        // a second run replaces the link
        let later = Local.with_ymd_and_hms(2026, 3, 8, 10, 0, 0).unwrap();
        let files = LogFiles::new(
            &setting,
            &advanced(json!({"log_symlink_current": true})),
            later,
        );
        files.prepare().unwrap();
        assert!(root.join("2026-03-07.09-05-01").is_dir());
        assert_eq!(
            fs::read_link(root.join("current")).unwrap(),
            Path::new("./2026-03-08.10-00-00")
        );
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn cleanup_keeps_the_newest_directories() {
        let root = temp("cleanup");
        let base = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        for i in 0..7_u64 {
            let dir = root.join(format!("run{i}"));
            fs::create_dir(&dir).unwrap();
            fs::write(dir.join("log.log"), "x").unwrap();
            let modified = base + std::time::Duration::from_secs(i * 60);
            File::open(&dir).unwrap().set_modified(modified).unwrap();
        }
        Cleanup {
            root: root.clone(),
            keep: 5,
        }
        .run();
        let mut left: Vec<String> = fs::read_dir(&root)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        assert_eq!(left, ["run2", "run3", "run4", "run5", "run6"]);
        fs::remove_dir_all(&root).unwrap();
    }

    /// winston `File` with `tailable: true, maxFiles: 3, maxsize: 10000000`.
    #[test]
    fn rotation_keeps_three_files() {
        let root = temp("rotation");
        let files = LogFiles::new(
            &root.display().to_string(),
            &advanced(json!({})),
            Local::now(),
        );
        let mut sink = files.sink();
        let line = vec![b'a'; 4_000_000];
        for byte in *b"1234" {
            let mut chunk = line.clone();
            chunk[0] = byte;
            // 3 chunks reach the limit: the file is rotated after the third
            for _ in 0..3 {
                sink.write(&chunk);
            }
        }
        sink.write(b"last\n");
        sink.flush();
        let first = |name: &str| fs::read(root.join(name)).unwrap()[0];
        assert_eq!(fs::read(root.join("log.log")).unwrap(), b"last\n");
        assert_eq!(first("log1.log"), b'4');
        assert_eq!(first("log2.log"), b'3');
        assert!(!root.join("log3.log").exists());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn without_rotation_the_file_grows() {
        let root = temp("append");
        fs::write(root.join("log.log"), vec![b'x'; 10_000_001]).unwrap();
        let files = LogFiles::new(
            &root.display().to_string(),
            &advanced(json!({"log_rotation": false})),
            Local::now(),
        );
        let mut sink = files.sink();
        sink.write(b"more\n");
        sink.flush();
        assert_eq!(
            fs::metadata(root.join("log.log")).unwrap().len(),
            10_000_006
        );
        // with rotation, an existing full file is rotated first
        let mut sink = LogFiles::new(
            &root.display().to_string(),
            &advanced(json!({})),
            Local::now(),
        )
        .sink();
        sink.write(b"new\n");
        sink.flush();
        assert_eq!(fs::read(root.join("log.log")).unwrap(), b"new\n");
        assert_eq!(
            fs::metadata(root.join("log1.log")).unwrap().len(),
            10_000_006
        );
        fs::remove_dir_all(&root).unwrap();
    }
}
