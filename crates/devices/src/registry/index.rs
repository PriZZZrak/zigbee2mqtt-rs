//! The definition index: model ids, fingerprints and white labels' fingerprints.

use std::borrow::Cow;

use anyhow::Result;
use serde::Deserialize;

use crate::definition::{Definition, Fingerprint, Source};
use crate::registry::loader::bundled;
use crate::script::{ScriptFingerprint, fingerprints};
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

/// What the registry keeps in memory of every definition without compiling its script: enough
/// to find the definition of a device (herdsman's model index + fingerprints + white labels).
#[derive(Clone, Debug, PartialEq)]
pub struct IndexEntry {
    pub script: ScriptRef,
    pub source: Source,
    /// Position of the `device(...)` call in the script.
    pub position: u32,
    pub model: Box<str>,
    pub zigbee_model: Box<[Box<str>]>,
    pub fingerprint: Box<[Fingerprint]>,
    /// The fingerprints of the definition's white labels, by position (none: the white label
    /// never replaces the definition's names).
    pub white_label: Box<[Box<[Fingerprint]>]>,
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
            model: d.model.as_str().into(),
            zigbee_model: d.zigbee_model.iter().map(|m| m.as_str().into()).collect(),
            fingerprint: d.fingerprint.clone().into_boxed_slice(),
            white_label: (d.white_label.iter())
                .map(|w| w.fingerprint.clone().into_boxed_slice())
                .collect(),
        }
    }
}

/// The index fields of a definition as its script writes them, read from the script's text
/// at build time for the bundled scripts (`registry::literal`, `build.rs`).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct IndexFields {
    model: String,
    #[serde(default)]
    zigbee_model: Vec<String>,
    #[serde(default)]
    fingerprint: Vec<ScriptFingerprint>,
    #[serde(default)]
    white_label: Vec<WhiteLabelFields>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WhiteLabelFields {
    #[serde(default)]
    fingerprint: Vec<ScriptFingerprint>,
}

impl IndexFields {
    /// The entries of a script's definitions (in the order of its `device(..)` calls).
    pub(super) fn entries(
        definitions: Vec<Self>,
        script: &ScriptRef,
        source: Source,
    ) -> Result<Vec<IndexEntry>> {
        (definitions.into_iter().enumerate())
            .map(|(position, f)| f.into_entry(script.clone(), source, u32::try_from(position)?))
            .collect()
    }

    fn into_entry(self, script: ScriptRef, source: Source, position: u32) -> Result<IndexEntry> {
        Ok(IndexEntry {
            script,
            source,
            position,
            model: self.model.into_boxed_str(),
            zigbee_model: (self.zigbee_model.into_iter())
                .map(String::into_boxed_str)
                .collect(),
            fingerprint: fingerprints(self.fingerprint)?.into_boxed_slice(),
            white_label: (self.white_label.into_iter())
                .map(|w| Ok(fingerprints(w.fingerprint)?.into_boxed_slice()))
                .collect::<Result<_>>()?,
        })
    }
}
