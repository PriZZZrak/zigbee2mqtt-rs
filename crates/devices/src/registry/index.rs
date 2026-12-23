//! The definition index: model ids, fingerprints and white labels' fingerprints.

use std::borrow::Cow;

use crate::definition::{Definition, Fingerprint, Source};
use crate::registry::loader::bundled;
use model::database::DeviceRecord;

/// Index-entry prefix of bundled scripts (`bundled:<path below definitions/>`).
pub(super) const BUNDLED_PREFIX: &str = "bundled:";

/// The script file of an index entry.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ScriptRef {
    /// Position in [`bundled::BUNDLED`] (no copy of the name is kept).
    Bundled(u32),
    /// Path of a script file.
    File(Box<str>),
}

impl ScriptRef {
    /// The name of the script in logs (`bundled:<path>` or the file path).
    pub fn name(&self) -> Cow<'static, str> {
        match self {
            Self::Bundled(i) => bundled::BUNDLED
                .get(*i as usize)
                .map_or(Cow::Borrowed("bundled:?"), |(n, _)| {
                    Cow::Owned(format!("{BUNDLED_PREFIX}{n}"))
                }),
            Self::File(path) => Cow::Owned(path.to_string()),
        }
    }
}

/// What the registry keeps of every definition without compiling its script: enough to find the
/// definition of a device (herdsman's model index + fingerprints + white labels). The bundled
/// scripts' entries are static data the build writes (`bundled::BUNDLED_INDEX`), borrowed, not
/// copied; a directory's are owned.
#[derive(Clone, Debug, PartialEq)]
pub struct IndexEntry {
    pub script: ScriptRef,
    pub source: Source,
    /// Position of the `device(...)` call in the script.
    pub position: u32,
    pub model: Cow<'static, str>,
    pub zigbee_model: Cow<'static, [Cow<'static, str>]>,
    pub fingerprint: Cow<'static, [Fingerprint]>,
    /// The fingerprints of the definition's white labels, by position (none: the white label
    /// never replaces the definition's names).
    pub white_label: Cow<'static, [Cow<'static, [Fingerprint]>]>,
}

/// herdsman `normalizeModelID`: some devices pad their modelID with NUL bytes or whitespace;
/// cut at the first NUL and trimmed.
pub(super) fn normalize_model_id(model_id: &str) -> &str {
    model_id.split('\0').next().unwrap_or_default().trim()
}

impl IndexEntry {
    /// herdsman's fallback after the fingerprints: a zigbee model equal to the modelID, or to
    /// its normalized form, compared case-insensitively like the candidate lookup.
    pub(super) fn matches_zigbee_model(&self, model_id: &str) -> bool {
        let model_id = model_id.to_lowercase();
        let normalized = normalize_model_id(&model_id);
        self.zigbee_model.iter().any(|z| {
            let z = z.to_lowercase();
            z == model_id || z == normalized
        })
    }

    /// Highest priority of a matching fingerprint.
    pub(super) fn fingerprint_priority(&self, dev: &DeviceRecord) -> Option<i64> {
        self.fingerprint
            .iter()
            .filter(|f| f.matches(dev))
            .map(|f| f.priority)
            .max()
    }
}

impl IndexEntry {
    /// The entry of an evaluated definition.
    pub(super) fn of_definition(
        d: &Definition,
        script: ScriptRef,
        source: Source,
        position: u32,
    ) -> Self {
        Self {
            script,
            source,
            position,
            model: d.model.clone().into(),
            zigbee_model: (d.zigbee_model.iter())
                .map(|m| m.clone().into())
                .collect::<Vec<_>>()
                .into(),
            fingerprint: d.fingerprint.clone().into(),
            white_label: (d.white_label.iter())
                .map(|w| w.fingerprint.clone().into())
                .collect::<Vec<_>>()
                .into(),
        }
    }
}

/// An entry of a registry's index: a bundled definition's, borrowed from the static index the
/// build wrote (no copy of it on the heap), or one a script was evaluated for.
#[derive(Clone, Debug)]
pub enum Indexed {
    Static(&'static IndexEntry),
    Owned(Box<IndexEntry>),
}

impl std::ops::Deref for Indexed {
    type Target = IndexEntry;

    fn deref(&self) -> &IndexEntry {
        match self {
            Self::Static(e) => e,
            Self::Owned(e) => e,
        }
    }
}

impl PartialEq for Indexed {
    fn eq(&self, other: &Self) -> bool {
        **self == **other
    }
}

/// The model index of a registry: `(lower case modelID, index entry listing it)` (zigbee model
/// or fingerprint), one sorted list per definition set, in the sets' order. A model listed in
/// several sets is found in each, so its entries come in index order (herdsman's index lists
/// them in load order).
#[derive(Default)]
pub(super) struct ModelIndex(Vec<Models>);

/// The model index of one definition set.
enum Models {
    /// The bundled scripts' (`bundled::BUNDLED_MODELS`, static data), their entries from `first`
    Bundled { first: u32 },
    /// A set whose scripts were evaluated: sorted, entries as they are in the registry's index
    Owned(Vec<(Box<str>, u32)>),
}

/// The entries of the sorted `list` whose model is `model`.
fn listing<'l, K: AsRef<str>>(list: &'l [(K, u32)], model: &str) -> &'l [(K, u32)] {
    let start = list.partition_point(|(k, _)| k.as_ref() < model);
    let len = list[start..].partition_point(|(k, _)| k.as_ref() == model);
    &list[start..start + len]
}

impl ModelIndex {
    /// The bundled scripts' model index, their entries from `first` in the registry's index.
    pub(super) fn push_bundled(&mut self, first: u32) {
        self.0.push(Models::Bundled { first });
    }

    /// The model index of a set whose scripts were evaluated.
    pub(super) fn push(&mut self, mut models: Vec<(Box<str>, u32)>) {
        models.sort_unstable();
        models.dedup();
        models.shrink_to_fit();
        self.0.push(Models::Owned(models));
    }

    /// The index entries listing `model` (lower case), in index order.
    pub(super) fn find(&self, model: &str) -> Vec<usize> {
        let mut found = vec![];
        for set in &self.0 {
            match set {
                Models::Bundled { first } => found.extend(
                    (listing(bundled::BUNDLED_MODELS, model).iter())
                        .map(|(_, i)| (first + i) as usize),
                ),
                Models::Owned(list) => {
                    found.extend(listing(list, model).iter().map(|(_, i)| *i as usize));
                }
            }
        }
        found
    }

    /// Every `(model, entry)`, sorted (the index as one list, to compare two registries').
    #[cfg(test)]
    pub(super) fn all(&self) -> Vec<(String, u32)> {
        let mut all: Vec<(String, u32)> = (self.0.iter())
            .flat_map(|set| -> Vec<(String, u32)> {
                match set {
                    Models::Bundled { first } => (bundled::BUNDLED_MODELS.iter())
                        .map(|(m, i)| ((*m).to_string(), first + i))
                        .collect(),
                    Models::Owned(list) => list.iter().map(|(m, i)| (m.to_string(), *i)).collect(),
                }
            })
            .collect();
        all.sort_unstable();
        all
    }
}
