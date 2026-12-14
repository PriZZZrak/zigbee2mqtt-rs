//! Loading definitions: bundled scripts and directories, compiled lazily per file.

use parking_lot::Mutex;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result};

use crate::definition::{Definition, Source};
use crate::registry::index::{
    CachedEntry, CachedFile, IndexCache, ScriptRef, build_id, file_stamp,
};
use crate::registry::{NO_MODEL_ID, Registry};
use crate::{DeviceStore, script};
use model::util::FileWrite;

/// Device definitions compiled into the binary from `definitions/` (see `build.rs`).
pub mod bundled {
    include!(concat!(env!("OUT_DIR"), "/bundled_devices.rs"));
}

/// `*.rhai` files below `dir` (one folder per brand, any depth), sorted. The vendors' base
/// modules (`<vendor>/base/`) are imported by scripts, not definitions.
pub fn rhai_files(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut files = vec![];
    let mut dirs = vec![dir.to_path_buf()];
    while let Some(d) = dirs.pop() {
        for entry in std::fs::read_dir(&d).with_context(|| format!("reading {}", d.display()))? {
            let path = entry?.path();
            if path.is_dir() {
                let base = path.file_name().is_some_and(|n| n == "base")
                    && path.parent().and_then(Path::parent) == Some(dir);
                if !base {
                    dirs.push(path);
                }
            } else if path.extension().is_some_and(|e| e == "rhai") {
                files.push(path);
            }
        }
    }
    files.sort();
    Ok(files)
}

/// Where the scripts of a definition set are read from.
#[derive(Clone, Copy, Debug)]
pub enum Location<'a> {
    /// `*.rhai` files below a directory
    Dir(&'a Path),
    /// the definitions bundled into the binary
    Bundled,
}

/// An owned [`Location`]: a registry keeps its sets to index them again ([`Registry::reload`]).
#[derive(Clone, Debug)]
pub(super) enum LocationBuf {
    Dir(PathBuf),
    Bundled,
}

impl LocationBuf {
    fn of(location: Location) -> Self {
        match location {
            Location::Dir(d) => Self::Dir(d.to_path_buf()),
            Location::Bundled => Self::Bundled,
        }
    }

    pub(super) fn as_location(&self) -> Location<'_> {
        match self {
            Self::Dir(d) => Location::Dir(d),
            Self::Bundled => Location::Bundled,
        }
    }
}

/// Evaluates the script of an index entry; a script file's imports are looked up in its
/// definition directory `root` (its own folder without one).
fn load_script(
    engine: &Arc<rhai::Engine>,
    collector: &script::Collector,
    script: &ScriptRef,
    root: Option<&Path>,
) -> Result<script::Loaded> {
    let name = script.name();
    match script {
        ScriptRef::Bundled(b) => {
            let (path, text) = bundled::BUNDLED
                .get(*b as usize)
                .ok_or_else(|| anyhow::anyhow!("bundled definition {name} not found"))?;
            script::load_source(
                engine,
                collector,
                &name,
                text,
                script::Imports::bundled(path),
            )
        }
        ScriptRef::File(path) => {
            let path = Path::new(path.as_ref());
            let imports = script::Imports::file(root, path);
            script::load_file(engine, collector, path, imports)
        }
    }
}

/// A script whose cached index entry is missing or outdated.
struct Stale {
    script: ScriptRef,
    name: String,
    size: u64,
    modified_ns: u128,
}

/// Below this many scripts, indexing runs on the caller's thread with the registry's engine.
const PARALLEL_FROM: usize = 64;

/// Evaluates the `stale` scripts for the index, in their order. In debug builds (tests,
/// `print-definition` while porting, where every rebuild indexes all scripts again) many are
/// spread over the processor's cores, each thread with an engine of its own (an engine collects
/// the `device(..)` calls of the script it evaluates); the compiled scripts are not kept, only
/// their index entries. Release builds index on the caller's thread.
fn index_scripts(
    engine: &Arc<rhai::Engine>,
    collector: &script::Collector,
    store: &Arc<DeviceStore>,
    root: Option<&Path>,
    stale: &[Stale],
) -> Vec<Result<CachedFile>> {
    let threads = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
    if !cfg!(debug_assertions) || threads == 1 || stale.len() < PARALLEL_FROM {
        return stale
            .iter()
            .map(|s| index_script(engine, collector, root, s))
            .collect();
    }
    // contiguous parts: the scripts of a vendor share its base modules (cached per engine)
    let part = stale.len().div_ceil(threads);
    std::thread::scope(|scope| {
        let workers: Vec<_> = stale
            .chunks(part)
            .map(|scripts| {
                scope.spawn(move || {
                    let (engine, collector, _imports) = script::engine_with_imports(store.clone());
                    let engine = Arc::new(engine);
                    scripts
                        .iter()
                        .map(|s| index_script(&engine, &collector, root, s))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|w| w.join().unwrap_or_else(|p| std::panic::resume_unwind(p)))
            .collect()
    })
}

/// The index entries of a script, from evaluating it.
fn index_script(
    engine: &Arc<rhai::Engine>,
    collector: &script::Collector,
    root: Option<&Path>,
    stale: &Stale,
) -> Result<CachedFile> {
    let loaded = load_script(engine, collector, &stale.script, root)?;
    Ok(CachedFile {
        definitions: loaded
            .definitions
            .iter()
            .map(CachedEntry::from_definition)
            .collect(),
        imports: loaded.imports,
        name: stale.name.clone(),
        size: stale.size,
        modified_ns: stale.modified_ns,
    })
}

/// zigbee2mqtt's handling of an external converter that doesn't load: logged, renamed to
/// `<file>.invalid` so it is not tried again, and the others load.
fn set_aside_invalid(script: &ScriptRef, error: &anyhow::Error) {
    let ScriptRef::File(path) = script else {
        return;
    };
    let invalid = format!("{path}.invalid");
    match std::fs::rename(path.as_ref(), &invalid) {
        Ok(()) => tracing::error!(
            "Invalid external device definition '{path}' was ignored and renamed to '{invalid}' \
             ({error:#})"
        ),
        Err(e) => tracing::error!(
            "Invalid external device definition '{path}' was ignored ({error:#}); renaming it \
             failed: {e}"
        ),
    }
}

/// How to write a device definition (the guide on the documentation site).
const GUIDE: &str = "https://founek2.github.io/zigbee2mqtt-rs/device-support/support-new-devices";

/// zigbee2mqtt's external converters are JavaScript: say why they are not loaded.
fn warn_javascript(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for path in entries.filter_map(|e| e.ok().map(|e| e.path())) {
        if path
            .extension()
            .is_some_and(|e| e == "js" || e == "mjs" || e == "cjs")
        {
            tracing::warn!(
                "Ignoring '{}': zigbee2mqtt-rs device definitions are Rhai scripts (*.rhai), see \
                 {GUIDE}",
                path.display()
            );
        }
    }
}

impl Registry {
    /// Indexes every `*.rhai` file below `dir` without keeping the compiled scripts.
    #[cfg(test)]
    pub fn load_dir(dir: &Path) -> Result<Self> {
        Self::load_dirs(&[(Location::Dir(dir), Source::Native)], None)
    }

    /// Indexes several definition sets (directories or the bundled scripts; an external
    /// directory may be missing). Earlier sets win when definitions match the same device
    /// (external before native, like zigbee-herdsman's external definitions). Scripts unchanged
    /// since they were written to `cache` are not evaluated at all. Vendors and descriptions are
    /// not kept (see [`Self::load_dirs_with_details`]).
    pub fn load_dirs(dirs: &[(Location, Source)], cache: Option<&Path>) -> Result<Self> {
        Self::load(dirs, cache, false, Arc::default())
    }

    /// [`Self::load_dirs`] keeping the vendor and description of every definition
    /// ([`Self::details`]), for the device list of the docs.
    pub fn load_dirs_with_details(
        dirs: &[(Location, Source)],
        cache: Option<&Path>,
    ) -> Result<Self> {
        Self::load(dirs, cache, true, Arc::default())
    }

    /// Indexes `dirs`; the converters' `store` is a new one, or the one of the registry this one
    /// replaces.
    pub(super) fn load(
        dirs: &[(Location, Source)],
        cache: Option<&Path>,
        keep_details: bool,
        store: Arc<DeviceStore>,
    ) -> Result<Self> {
        let (engine, collector, import_cache) = script::engine_with_imports(store.clone());
        let engine = Arc::new(engine);
        let build = build_id();
        // by name; entries are moved out of it (no second copy of the cached index)
        let mut old: HashMap<String, CachedFile> = cache
            .and_then(|c| std::fs::read(c).ok())
            .and_then(|b| serde_json::from_slice::<IndexCache>(&b).ok())
            .filter(|c| c.build == build)
            .map(|c| c.files.into_iter().map(|f| (f.name.clone(), f)).collect())
            .unwrap_or_default();
        let old_files = old.len();
        // (script, its source, cached form of its definitions)
        let mut indexed: Vec<(ScriptRef, Source, CachedFile)> = vec![];
        let mut from_cache = 0;
        for (location, source) in dirs {
            // (script, size, modification time)
            let mut scripts: Vec<(ScriptRef, u64, u128)> = vec![];
            let what = match location {
                Location::Dir(dir) => {
                    // external definitions are optional: a missing directory just means there are none
                    if *source == Source::External && !dir.exists() {
                        tracing::info!(
                            "No external device definitions ({} does not exist)",
                            dir.display()
                        );
                        continue;
                    }
                    if *source == Source::External {
                        warn_javascript(dir);
                    }
                    for path in rhai_files(dir)? {
                        let (size, modified_ns) = file_stamp(&path)?;
                        let path = path.to_string_lossy().into_owned().into_boxed_str();
                        scripts.push((ScriptRef::File(path), size, modified_ns));
                    }
                    dir.display().to_string()
                }
                Location::Bundled => {
                    for (i, (_, text)) in bundled::BUNDLED.iter().enumerate() {
                        // the build id of the cache covers changes of bundled scripts
                        let i = u32::try_from(i).context("too many bundled scripts")?;
                        scripts.push((ScriptRef::Bundled(i), text.len() as u64, 0));
                    }
                    "the binary (bundled)".to_string()
                }
            };
            let before: usize = indexed.iter().map(|(_, _, f)| f.definitions.len()).sum();
            let count = scripts.len();
            let root = match location {
                Location::Dir(dir) => Some(*dir),
                Location::Bundled => None,
            };
            // the cached form of each script, `None` for those to evaluate
            let mut files: Vec<(ScriptRef, Option<CachedFile>)> = Vec::with_capacity(count);
            let mut stale: Vec<Stale> = vec![];
            for (script, size, modified_ns) in scripts {
                let name = script.name().into_owned();
                let cached = old.remove(&name).filter(|f| {
                    f.size == size
                        && f.modified_ns == modified_ns
                        && f.imports.iter().all(script::ImportStamp::unchanged)
                });
                if cached.is_some() {
                    from_cache += 1;
                } else {
                    stale.push(Stale {
                        script: script.clone(),
                        name,
                        size,
                        modified_ns,
                    });
                }
                files.push((script, cached));
            }
            let mut evaluated =
                index_scripts(&engine, &collector, &store, root, &stale).into_iter();
            for (script, cached) in files {
                let file = match cached {
                    Some(f) => f,
                    None => match evaluated.next().context("a script was not indexed")? {
                        Ok(file) => file,
                        Err(e) if *source == Source::External => {
                            set_aside_invalid(&script, &e);
                            continue;
                        }
                        Err(e) => return Err(e),
                    },
                };
                indexed.push((script, *source, file));
            }
            let after: usize = indexed.iter().map(|(_, _, f)| f.definitions.len()).sum();
            tracing::info!(
                "Indexed {} {} device definition(s) from {count} script(s) in {what}",
                after - before,
                source.as_str()
            );
        }
        drop(old);
        // Indexing imported the base modules of every script, but only the devices in use are
        // compiled again: drop the modules instead of keeping all of them for the whole run.
        import_cache.clear();
        if let Some(cache) = cache
            && (from_cache != indexed.len() || old_files != indexed.len())
        {
            write_cache(cache, build, &indexed);
        }
        let total = indexed.iter().map(|(_, _, f)| f.definitions.len()).sum();
        let mut index = Vec::with_capacity(total);
        let mut details = Vec::with_capacity(if keep_details { total } else { 0 });
        for (script, source, file) in indexed {
            for (position, entry) in file.definitions.into_iter().enumerate() {
                let position = u32::try_from(position).context("too many definitions")?;
                let (entry, d) = entry.into_entry(script.clone(), source, position);
                index.push(entry);
                if keep_details {
                    details.push(d);
                }
            }
        }
        // lower case modelID -> index entries listing it, sorted (by model, then index)
        let mut by_model: Vec<(Box<str>, u32)> = vec![];
        for (i, e) in index.iter().enumerate() {
            let i = u32::try_from(i).context("too many definitions")?;
            let models = e
                .zigbee_model
                .iter()
                .map(AsRef::as_ref)
                // herdsman's indexer files a fingerprint without a modelID under "null"
                .chain(
                    e.fingerprint
                        .iter()
                        .map(|f| f.model_id.as_deref().unwrap_or(NO_MODEL_ID)),
                );
            for m in models {
                by_model.push((m.to_lowercase().into_boxed_str(), i));
            }
        }
        by_model.sort_unstable();
        by_model.dedup();
        by_model.shrink_to_fit();
        let sets = dirs
            .iter()
            .map(|(location, source)| (LocationBuf::of(*location), *source))
            .collect();
        Ok(Self {
            engine,
            store,
            collector,
            sets,
            cache: cache.map(Path::to_path_buf),
            index,
            details: keep_details.then_some(details),
            by_model,
            loaded: Mutex::default(),
            white_labels: Mutex::default(),
            generated: Mutex::default(),
        })
    }

    /// Number of compiled script files (lazy loading).
    pub fn loaded_files(&self) -> usize {
        self.loaded.lock().values().filter(|f| f.is_some()).count()
    }

    /// Compiles the script of index entry `i` (once) and returns its definition.
    pub(crate) fn definition(&self, i: usize) -> Option<Arc<Definition>> {
        let entry = &self.index[i];
        let mut loaded = self.loaded.lock();
        let file = loaded.entry(entry.script.clone()).or_insert_with(|| {
            let name = entry.script.name();
            let root = match &entry.script {
                ScriptRef::Bundled(_) => None,
                ScriptRef::File(path) => {
                    let path = Path::new(path.as_ref());
                    self.dirs().find(|d| path.starts_with(d))
                }
            };
            let loaded = load_script(&self.engine, &self.collector, &entry.script, root);
            match loaded.map(|l| l.definitions) {
                Ok(defs) => {
                    tracing::info!(
                        "Loaded {} {} device definition(s) from {name}",
                        defs.len(),
                        entry.source.as_str(),
                    );
                    Some(Arc::new(
                        defs.into_iter()
                            .map(|d| {
                                Arc::new(Definition {
                                    source: entry.source,
                                    ..d
                                })
                            })
                            .collect(),
                    ))
                }
                Err(e) => {
                    tracing::error!("Failed to load device definitions from {name}: {e:#}");
                    None
                }
            }
        });
        let def = file.as_ref()?.get(entry.position as usize).cloned();
        if def.as_ref().is_some_and(|d| *d.model != *entry.model) {
            tracing::warn!(
                "{} changed since it was indexed, restart to re-index",
                entry.script.name()
            );
        }
        def
    }
}

/// Writes the index cache (atomically: a temporary file renamed over it).
fn write_cache(cache: &Path, build: String, indexed: &[(ScriptRef, Source, CachedFile)]) {
    #[derive(serde::Serialize)]
    struct Out<'a> {
        build: String,
        files: Vec<&'a CachedFile>,
    }
    let out = Out {
        build,
        files: indexed.iter().map(|(_, _, f)| f).collect(),
    };
    if let Err(e) = serde_json::to_vec(&out)
        .map_err(anyhow::Error::from)
        .and_then(|b| Ok(FileWrite::new(cache.to_path_buf(), b).write()?))
    {
        tracing::warn!("Could not write {}: {e:#}", cache.display());
    }
}
