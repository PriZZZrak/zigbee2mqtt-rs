//! The log's outputs (zigbee2mqtt `util/logger.ts`, `advanced.log_output`): the console, a file
//! in the log directory and syslog. `bridge/logging` is [`crate::log_layer`].
//!
//! The console and the file use tracing's format with the record's namespace in place of its
//! target (`format.rs`; the file without colours); syslog gets zigbee2mqtt's
//! `<namespace>: <message>`. The file and syslog are written on a thread of their
//! own each, so the runtime never waits for the disk or the network.

use std::io;
use std::sync::mpsc;
use std::time::Duration;

use anyhow::{Context, Result};
use tracing_subscriber::fmt::MakeWriter;
use tracing_subscriber::{Layer, Registry};

use app::config::{Config, LogOutput};

mod file;
mod format;
mod syslog;

/// An output, filtered with the others by `log_level`.
pub type BoxedLayer = Box<dyn Layer<Registry> + Send + Sync>;

/// How long [`LogGuard`] waits for a writer thread to write what it was sent.
const FLUSH_TIMEOUT: Duration = Duration::from_secs(2);

/// The outputs `advanced.log_output` names, opened (the log directory is created) but not yet
/// installed: install [`LogOutputs::layers`], then call [`LogOutputs::started`].
pub struct LogOutputs {
    layers: Vec<BoxedLayer>,
    workers: Vec<Worker>,
    /// zigbee2mqtt's `Logging to ..` line
    started: String,
    cleanup: Option<file::Cleanup>,
    warnings: Vec<String>,
}

impl LogOutputs {
    /// zigbee2mqtt `logger.init`: creates the log directory (and its `current` link) for a file;
    /// an invalid syslog protocol is an error, as there.
    pub fn open(config: &Config) -> Result<Self> {
        let advanced = &config.settings().advanced;
        let outputs = &advanced.log_output;
        let console = outputs.contains(&LogOutput::Console);
        let mut opened = Self {
            layers: vec![],
            workers: vec![],
            started: format!(
                "Logging to console{}",
                if console { "" } else { " (silenced)" }
            ),
            cleanup: None,
            warnings: vec![],
        };
        if console {
            opened.layers.push(
                tracing_subscriber::fmt::layer()
                    .event_format(format::NamespaceFormat)
                    .boxed(),
            );
        }
        if outputs.contains(&LogOutput::File) {
            let files =
                file::LogFiles::new(&config.log_directory(), advanced, chrono::Local::now());
            files.prepare()?;
            opened.started += &format!(", file (filename: {})", files.file_name());
            let worker = Worker::spawn("log-file", files.sink())?;
            let layer = tracing_subscriber::fmt::layer()
                .event_format(format::NamespaceFormat)
                .with_ansi(false)
                .with_writer(worker.clone());
            opened.layers.push(layer.boxed());
            opened.workers.push(worker);
            opened.cleanup = files.cleanup();
        }
        if outputs.contains(&LogOutput::Syslog) {
            let settings = advanced.log_syslog.clone().unwrap_or_default();
            match syslog::open(&settings)? {
                syslog::Opened::Ready(producer, sink) => {
                    let worker = Worker::spawn("log-syslog", sink)?;
                    opened.started += ", syslog";
                    opened
                        .layers
                        .push(syslog::SyslogLayer::new(producer, worker.clone()).boxed());
                    opened.workers.push(worker);
                }
                syslog::Opened::Unsupported(warning) => opened.warnings.push(warning),
            }
        }
        Ok(opened)
    }

    /// The outputs to install, under one `log_level` filter.
    pub fn layers(&mut self) -> Vec<BoxedLayer> {
        std::mem::take(&mut self.layers)
    }

    /// Once the outputs are installed: removes old log directories and logs which outputs are
    /// in use. The guard writes out what is queued when dropped.
    pub fn started(self) -> LogGuard {
        for warning in &self.warnings {
            tracing::warn!("{warning}");
        }
        if let Some(cleanup) = self.cleanup {
            cleanup.run();
        }
        tracing::info!("{}", self.started);
        LogGuard {
            workers: self.workers,
        }
    }
}

/// Waits, when dropped, until the file and syslog threads have written what they were sent
/// (zigbee2mqtt `logger.end`), so the last lines before an exit aren't lost.
pub struct LogGuard {
    workers: Vec<Worker>,
}

impl LogGuard {
    pub fn flush(&self) {
        for worker in &self.workers {
            worker.flush(FLUSH_TIMEOUT);
        }
    }
}

impl Drop for LogGuard {
    fn drop(&mut self) {
        self.flush();
    }
}

/// Where a writer thread puts what it is sent.
trait Sink: Send + 'static {
    fn write(&mut self, bytes: &[u8]);
    /// Called when nothing more is queued.
    fn flush(&mut self);
}

enum Job {
    Write(Vec<u8>),
    /// answered once everything before it is written
    Flush(mpsc::SyncSender<()>),
}

/// A thread writing to a [`Sink`]: the log path's own, outside the runtime (an unbounded queue,
/// like the console's pipe).
#[derive(Clone)]
struct Worker {
    tx: mpsc::Sender<Job>,
}

impl Worker {
    fn spawn(name: &str, mut sink: impl Sink) -> Result<Self> {
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name(name.into())
            .spawn(move || {
                while let Ok(job) = rx.recv() {
                    let mut next = Some(job);
                    while let Some(job) = next {
                        match job {
                            Job::Write(bytes) => sink.write(&bytes),
                            Job::Flush(done) => {
                                sink.flush();
                                let _ = done.send(());
                            }
                        }
                        next = rx.try_recv().ok();
                    }
                    sink.flush();
                }
            })
            .with_context(|| format!("starting the {name} thread"))?;
        Ok(Self { tx })
    }

    fn send(&self, bytes: Vec<u8>) {
        let _ = self.tx.send(Job::Write(bytes));
    }

    fn flush(&self, timeout: Duration) {
        let (done, wait) = mpsc::sync_channel(1);
        if self.tx.send(Job::Flush(done)).is_ok() {
            let _ = wait.recv_timeout(timeout);
        }
    }
}

/// tracing's formatter writes each record with one `write_all`.
impl io::Write for &Worker {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.send(buf.to_vec());
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl<'a> MakeWriter<'a> for Worker {
    type Writer = &'a Self;

    fn make_writer(&'a self) -> Self::Writer {
        self
    }
}

/// Reports the first failure of a streak once (a report goes to the same output, where it
/// fails again quietly) and a recovery.
#[derive(Default)]
struct Failing(bool);

impl Failing {
    fn report(&mut self, result: io::Result<()>, what: impl FnOnce() -> String) {
        match result {
            Ok(()) if self.0 => {
                self.0 = false;
                tracing::info!("{} works again", what());
            }
            Ok(()) => {}
            Err(e) if !self.0 => {
                self.0 = true;
                tracing::error!("{} failed: {e}", what());
            }
            Err(_) => {}
        }
    }
}

#[cfg(test)]
mod tests;
