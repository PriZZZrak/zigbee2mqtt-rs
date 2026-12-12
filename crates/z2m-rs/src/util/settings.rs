// Original: .upstream/zigbee2mqtt/lib/util/settings.ts

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::{json, Map, Value};

use crate::util::settings_schema;

pub const CURRENT_VERSION: u32 = 5;
pub const LOG_LEVELS: [&str; 4] = ["debug", "info", "warning", "error"];
pub const CONFIGURATION_FILE: &str = "configuration.yaml";
pub const DEVICES_FILE: &str = "devices.yaml";
pub const DEVICES_FILE2: &str = "devices2.yaml";
pub const GROUPS_FILE: &str = "groups.yaml";
pub const SECRET_FILE: &str = "secret.yaml";

#[derive(Debug)]
pub struct Settings {
    pub configuration: Value,
    pub files: BTreeMap<String, Value>,
    pub env: BTreeMap<String, String>,
    /// Data directory backing `files`; `None` keeps the settings in memory (tests).
    pub path: Option<PathBuf>,
}

impl Settings {
    pub fn new(configuration: Value) -> Self {
        Self {
            configuration,
            files: BTreeMap::new(),
            env: BTreeMap::new(),
            path: None,
        }
    }

    pub fn from_config(configuration: Value) -> Self {
        Self::new(configuration)
    }

    pub fn with_config(configuration: Value) -> Self {
        Self::new(deep_merge(defaults(), &configuration))
    }

    pub fn with_files(files: BTreeMap<String, Value>) -> Self {
        let configuration = files
            .get(CONFIGURATION_FILE)
            .cloned()
            .unwrap_or_else(|| json!({}));
        Self {
            configuration,
            files,
            env: BTreeMap::new(),
            path: None,
        }
    }

    /// Upstream `writeMinimalDefaults()` (`settings.ts:157-183`): a brand-new
    /// installation starts from a minimal, schema-valid configuration.
    pub fn minimal_configuration() -> Value {
        json!({
            "version": CURRENT_VERSION,
            "mqtt": {"base_topic": "zigbee2mqtt", "server": "mqtt://localhost:1883"},
            "serial": {},
            "advanced": {
                "log_level": "info",
                "channel": 11,
                "network_key": "GENERATE",
                "pan_id": "GENERATE",
                "ext_pan_id": "GENERATE",
                "enable_external_js": false,
                "enable_ota": false,
            },
            "frontend": {"enabled": false, "port": 8080, "websocket_ping_interval": 30},
            "homeassistant": {"enabled": false},
        })
    }

    /// Upstream `read()` (`settings.ts:186`): load `configuration.yaml`, the
    /// separate devices/groups files it points at, `secret.yaml`, and capture
    /// `ZIGBEE2MQTT_CONFIG_*` overrides. Mutations are written back by `write()`.
    pub fn read_data_dir(dir: impl AsRef<Path>) -> Result<Self, String> {
        let dir = dir.as_ref().to_path_buf();
        let mut files = BTreeMap::new();
        let configuration_path = dir.join(CONFIGURATION_FILE);
        if configuration_path.exists() {
            let value =
                crate::util::yaml::read(&configuration_path).map_err(|error| error.to_string())?;
            files.insert(CONFIGURATION_FILE.to_string(), value);
        }
        let mut configuration = files
            .get(CONFIGURATION_FILE)
            .cloned()
            .unwrap_or_else(Self::minimal_configuration);
        files
            .entry(CONFIGURATION_FILE.to_string())
            .or_insert_with(|| configuration.clone());
        // Upstream `read()` runs `migrateIfNecessary()` before using the file.
        if configuration.is_object() {
            let mut next_version = CURRENT_VERSION;
            if let Err(error) = crate::util::settings_migration::migrate_if_necessary(
                &mut configuration,
                next_version,
                None,
            ) {
                return Err(error);
            }
            let _ = &mut next_version;
            files.insert(CONFIGURATION_FILE.to_string(), configuration.clone());
        }
        for key in ["devices", "groups"] {
            let names: Vec<String> = match configuration.get(key) {
                Some(Value::String(name)) => vec![name.clone()],
                Some(Value::Array(names)) => names
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect(),
                _ => Vec::new(),
            };
            for name in names {
                let path = dir.join(&name);
                if !path.exists() {
                    continue;
                }
                let value = crate::util::yaml::read(&path).map_err(|error| error.to_string())?;
                files.insert(name, value);
            }
        }
        if let Ok(value) = crate::util::yaml::read(dir.join(SECRET_FILE)) {
            files.insert(SECRET_FILE.to_string(), value);
        }
        let env = std::env::vars()
            .filter(|(name, _)| name.starts_with("ZIGBEE2MQTT_CONFIG_"))
            .collect();
        Ok(Self {
            configuration,
            files,
            env,
            path: Some(dir),
        })
    }

    /// Upstream `reRead()` (`settings.ts:705-711`): drop the cached settings and
    /// re-read `configuration.yaml`. The parsed file store is this port's disk.
    pub fn re_read(&mut self) {
        if let Some(configuration) = self.files.get(CONFIGURATION_FILE) {
            self.configuration = configuration.clone();
        }
    }

    pub fn read_file(&self, name: &str) -> Value {
        if name == CONFIGURATION_FILE {
            return self.configuration.clone();
        }
        self.files.get(name).cloned().unwrap_or_else(|| json!({}))
    }

    fn secret(&self, name: &str) -> Option<Value> {
        self.files
            .get(SECRET_FILE)
            .and_then(|secrets| secrets.get(name))
            .cloned()
    }

    fn resolve_secrets(value: &mut Value, secrets: Option<&Value>) {
        match value {
            Value::String(text) => {
                let secret_name = text
                    .strip_prefix("!secret ")
                    .or_else(|| text.strip_prefix("!secret.yaml "));
                if let Some(secret_name) = secret_name {
                    if let Some(secret) = secrets.and_then(|secrets| secrets.get(secret_name)) {
                        *value = secret.clone();
                    }
                }
            }
            Value::Object(map) => {
                for entry in map.values_mut() {
                    Self::resolve_secrets(entry, secrets);
                }
            }
            Value::Array(items) => {
                for item in items {
                    Self::resolve_secrets(item, secrets);
                }
            }
            _ => {}
        }
    }

    fn entity_files(&self, key: &str) -> Option<Vec<String>> {
        match self.configuration.get(key) {
            Some(Value::String(file)) => Some(vec![file.clone()]),
            Some(Value::Array(files)) => Some(
                files
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect(),
            ),
            _ => None,
        }
    }

    fn entities(&self, key: &str) -> Map<String, Value> {
        self.entities_in(&self.configuration, key)
    }

    /// Upstream `readDevicesOrGroups()` (`settings.ts:369-379`) for an
    /// arbitrary settings document.
    fn entities_in(&self, settings: &Value, key: &str) -> Map<String, Value> {
        let files = match settings.get(key) {
            Some(Value::String(file)) => Some(vec![file.clone()]),
            Some(Value::Array(files)) => Some(
                files
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect(),
            ),
            _ => None,
        };

        if let Some(files) = files {
            let mut merged = Map::new();
            for file in files {
                if let Some(Value::Object(entries)) = self.files.get(&file) {
                    for (id, entry) in entries {
                        merged.insert(id.clone(), entry.clone());
                    }
                }
            }
            merged
        } else {
            match settings.get(key) {
                Some(Value::Object(entries)) => entries.clone(),
                _ => Map::new(),
            }
        }
    }

    fn entities_mut(&mut self, key: &str) -> &mut Map<String, Value> {
        if let Some(file) = self
            .entity_files(key)
            .and_then(|files| files.first().cloned())
        {
            let entry = self
                .files
                .entry(file)
                .or_insert_with(|| Value::Object(Map::new()));
            if !entry.is_object() {
                *entry = Value::Object(Map::new());
            }
            return entry.as_object_mut().unwrap();
        }

        if !self.configuration.get(key).is_some_and(Value::is_object) {
            self.configuration[key] = Value::Object(Map::new());
        }
        self.configuration[key].as_object_mut().unwrap()
    }

    fn entity_option_files(&self, key: &str, id: &str) -> Option<String> {
        let files = self.entity_files(key)?;
        files.into_iter().find(|file| {
            self.files
                .get(file)
                .and_then(|value| value.get(id))
                .is_some()
        })
    }

    pub fn get(&self) -> Value {
        let mut applied = deep_merge(defaults(), &self.configuration);

        for (name, value) in &self.env {
            let Some(path) = name.strip_prefix("ZIGBEE2MQTT_CONFIG_") else {
                continue;
            };
            let path = env_path(&path.to_ascii_lowercase());
            let parsed =
                serde_json::from_str(value).unwrap_or_else(|_| Value::String(value.clone()));
            set_path(&mut applied, &path, parsed);
        }

        applied["devices"] = Value::Object(self.entities("devices"));
        applied["groups"] = Value::Object(self.entities("groups"));

        let secrets = self.files.get(SECRET_FILE);
        Self::resolve_secrets(&mut applied, secrets);
        applied
    }

    /// Upstream `getDevice(IDorName)` (`settings.ts:430`): ID first, then
    /// `friendly_name`.
    pub fn get_device(&self, id: &str) -> Option<Value> {
        let devices = self.entities("devices");
        let with_id = |key: &str, device: &Value| {
            let mut value = json!({"ID": key});
            if let Value::Object(entry) = device {
                for (key, entry) in entry {
                    value[key] = entry.clone();
                }
            }
            value
        };

        if let Some(device) = devices.get(id) {
            return Some(with_id(id, device));
        }

        devices.iter().find_map(|(key, device)| {
            (device.get("friendly_name").and_then(Value::as_str) == Some(id))
                .then(|| with_id(key, device))
        })
    }

    /// Upstream `getGroup(IDorName)` (`settings.ts:512`): ID first, then
    /// `friendly_name`.
    pub fn get_group(&self, id: &str) -> Option<Value> {
        let groups = self.entities("groups");
        let with_id = |key: &str, group: &Value| {
            let mut value = json!({"ID": key.parse::<u64>().unwrap_or(0)});
            if let Value::Object(entry) = group {
                for (key, entry) in entry {
                    value[key] = entry.clone();
                }
            }
            value
        };

        if let Some(group) = groups.get(id) {
            return Some(with_id(id, group));
        }

        groups.iter().find_map(|(key, group)| {
            (group.get("friendly_name").and_then(Value::as_str) == Some(id))
                .then(|| with_id(key, group))
        })
    }

    /// Upstream `setOnboarding(value)` (`settings.ts`).
    pub fn set_onboarding(&mut self, value: bool) -> Result<(), String> {
        let current = self
            .configuration
            .get("onboarding")
            .and_then(Value::as_bool);
        if value {
            if current != Some(true) {
                self.configuration["onboarding"] = Value::Bool(true);
                self.write()?;
            }
        } else if self.configuration.get("onboarding").is_some() {
            if let Value::Object(map) = &mut self.configuration {
                map.remove("onboarding");
            }
            self.write()?;
        }
        Ok(())
    }

    pub fn set(&mut self, path: &[&str], value: Value) {
        let requested: Vec<String> = path.iter().map(|key| (*key).to_string()).collect();
        if self.env.keys().any(|name| {
            name.strip_prefix("ZIGBEE2MQTT_CONFIG_")
                .map(|suffix| env_path(&suffix.to_ascii_lowercase()) == requested)
                .unwrap_or(false)
        }) {
            return;
        }

        let mut current = &self.configuration;
        let mut secret_name = None;
        for key in path {
            match current.get(*key) {
                Some(next) => current = next,
                None => break,
            }
        }
        if let Value::String(text) = current {
            secret_name = text
                .strip_prefix("!secret ")
                .or_else(|| text.strip_prefix("!secret.yaml "))
                .map(str::to_string);
        }

        if let Some(secret_name) = secret_name {
            let entry = self
                .files
                .entry(SECRET_FILE.to_string())
                .or_insert_with(|| Value::Object(Map::new()));
            if !entry.is_object() {
                *entry = Value::Object(Map::new());
            }
            let object = entry.as_object_mut().unwrap();
            object.insert(secret_name, value);
        } else {
            let path: Vec<String> = path.iter().map(|key| (*key).to_string()).collect();
            set_path(&mut self.configuration, &path, value);
        }
    }

    pub fn add_device(&mut self, id: &str) -> Result<(), String> {
        if self.get_device(id).is_some() || self.entities("devices").contains_key(id) {
            panic!("Device '{id}' already exists");
        }
        let devices = self.entities_mut("devices");
        devices.insert(id.to_string(), json!({"friendly_name": id}));
        self.write()?;
        Ok(())
    }

    pub fn remove_device(&mut self, id: &str) -> Result<(), String> {
        let devices = self.entities("devices");
        let key = if devices.contains_key(id) {
            Some(id.to_string())
        } else {
            devices.iter().find_map(|(key, device)| {
                (device.get("friendly_name").and_then(Value::as_str) == Some(id))
                    .then(|| key.clone())
            })
        };
        let Some(key) = key else {
            return Err(format!("Device '{id}' does not exist"));
        };

        if let Some(file) = self.entity_option_files("devices", &key) {
            if let Some(Value::Object(entries)) = self.files.get_mut(&file) {
                entries.remove(&key);
            }
        } else if let Some(Value::Object(entries)) = self.configuration.get_mut("devices") {
            entries.remove(&key);
        }
        self.write()?;
        Ok(())
    }

    pub fn block_device(&mut self, id: &str) -> Result<(), String> {
        if !self
            .configuration
            .get("blocklist")
            .is_some_and(Value::is_array)
        {
            self.configuration["blocklist"] = json!([]);
        }
        if let Some(Value::Array(items)) = self.configuration.get_mut("blocklist") {
            let value = Value::String(id.to_string());
            if !items.contains(&value) {
                items.push(value);
            }
        }
        self.write()?;
        Ok(())
    }

    /// Upstream `addGroup(name, id?)` (`settings.ts:600-634`).
    pub fn add_group(&mut self, name: &str, id: Option<&str>) -> Result<u64, String> {
        if let Some(error) = Self::validate_friendly_name(name).into_iter().next() {
            return Err(error);
        }
        if self.get_group(name).is_some() || self.get_device(name).is_some() {
            return Err(format!("friendly_name '{name}' is already in use"));
        }
        let groups = self.entities("groups");
        let id = match id.map(str::trim).filter(|id| !id.is_empty()) {
            Some(id) => {
                let id = id.to_string();
                if groups.contains_key(&id) {
                    return Err(format!("Group ID '{id}' is already in use"));
                }
                id
            }
            None => {
                // Upstream scans upwards from "1" for the first free ID.
                let mut candidate = 1u64;
                while groups.contains_key(&candidate.to_string()) {
                    candidate += 1;
                }
                candidate.to_string()
            }
        };
        self.entities_mut("groups")
            .insert(id.clone(), json!({"friendly_name": name}));
        self.write()?;
        Ok(id.parse().unwrap_or(0))
    }

    pub fn remove_group(&mut self, id: &str) -> Result<(), String> {
        let groups = self.entities("groups");
        let key = if groups.contains_key(id) {
            Some(id.to_string())
        } else {
            groups.iter().find_map(|(key, group)| {
                (group.get("friendly_name").and_then(Value::as_str) == Some(id))
                    .then(|| key.clone())
            })
        };
        let Some(key) = key else {
            return Err(format!("Group '{id}' does not exist"));
        };

        if let Some(file) = self.entity_option_files("groups", &key) {
            if let Some(Value::Object(entries)) = self.files.get_mut(&file) {
                entries.remove(&key);
            }
        } else if let Some(Value::Object(entries)) = self.configuration.get_mut("groups") {
            entries.remove(&key);
        }
        self.write()?;
        Ok(())
    }

    /// Upstream `utils.validateFriendlyName(name)` (`utils.ts:223-239`).
    pub fn validate_friendly_name(name: &str) -> Vec<String> {
        let mut errors = Vec::new();
        if name.is_empty() {
            errors.push("friendly_name must be at least 1 char long".to_string());
        }
        if name.starts_with('/') || name.ends_with('/') {
            errors.push("friendly_name is not allowed to end or start with /".to_string());
        }
        if name.chars().any(|character| character.is_control()) {
            errors.push("friendly_name is not allowed to contain control char".to_string());
        }
        if let Some(position) = name.rfind('/') {
            if name[position + 1..]
                .chars()
                .all(|character| character.is_ascii_digit())
            {
                errors.push(format!(
                    "Friendly name cannot end with a \"/DIGIT\" ('{name}')"
                ));
            }
        }
        if name.contains('#') || name.contains('+') {
            errors.push(format!(
                "MQTT wildcard (+ and #) not allowed in friendly_name ('{name}')"
            ));
        }
        errors
    }

    pub fn change_friendly_name(&mut self, from: &str, to: &str) -> Result<(), String> {
        if let Some(error) = Self::validate_friendly_name(to).into_iter().next() {
            return Err(error);
        }
        let Some((entity_type, key)) = self.find_entity(from) else {
            return Err(format!("Device or group '{from}' does not exist"));
        };
        if self.find_friendly_name(to).is_some() {
            return Err(format!("friendly_name '{to}' is already in use"));
        }
        self.set_entity_friendly_name(&entity_type, &key, to);
        // Upstream `changeFriendlyName` persists the rename (settings.ts:702).
        self.write()?;
        Ok(())
    }

    /// Upstream `changeEntityOptions` restart detection (`bridge.ts:494`).
    pub fn change_entity_options_with_restart(
        &mut self,
        entity_type: &str,
        id: &str,
        options: Value,
    ) -> Result<bool, String> {
        let restart = settings_schema::definition_restart_required(entity_type, &options);
        self.change_entity_options(id, options)?;
        Ok(restart)
    }

    pub fn change_entity_options(&mut self, id: &str, options: Value) -> Result<(), String> {
        let Some((entity_type, key)) = self.find_entity(id) else {
            return Err(format!("Device or group '{id}' does not exist"));
        };

        if let Some(file) = self.entity_option_files(&entity_type, &key) {
            if let Some(Value::Object(entry)) = self
                .files
                .get_mut(&file)
                .and_then(|value| value.get_mut(&key))
            {
                merge_entity_options(entry, &options);
                let mut value = Value::Object(std::mem::take(entry));
                crate::util::utils::remove_null_properties_from_object(
                    &mut value,
                    &["homeassistant"],
                );
                if let Value::Object(map) = value {
                    *entry = map;
                }
            }
        } else if let Some(Value::Object(entry)) = self
            .configuration
            .get_mut(&entity_type)
            .and_then(|value| value.get_mut(&key))
        {
            merge_entity_options(entry, &options);
            let mut value = Value::Object(std::mem::take(entry));
            crate::util::utils::remove_null_properties_from_object(&mut value, &["homeassistant"]);
            if let Value::Object(map) = value {
                *entry = map;
            }
        }
        self.write()?;
        Ok(())
    }

    /// Upstream `apply(settings, throwOnError = true)` (`settings.ts:487-510`).
    pub fn apply(&mut self, overrides: Value) -> Result<bool, String> {
        self.apply_with(overrides, true)
    }

    /// Upstream `apply(settings, throwOnError)`; with `throwOnError = false`
    /// invalid settings are persisted without reporting an error, exactly like
    /// upstream (`settings.ts:492-501`).
    pub fn apply_with(&mut self, overrides: Value, throw_on_error: bool) -> Result<bool, String> {
        // `objectAssignDeep({}, getPersistedSettings(), settings)` — the
        // persisted settings stay the merge base so separate `devices`/`groups`
        // file references survive in this storage model.
        let mut new_settings = deep_merge(self.configuration.clone(), &overrides);

        crate::util::utils::remove_null_properties_from_object(
            &mut new_settings,
            &["homeassistant"],
        );

        let candidate = self.normalized_for(&new_settings);
        let errors = settings_schema::validate_non_required(&candidate);
        if let Some(error) = errors.first() {
            if throw_on_error {
                return Err(error.render());
            }
        }

        self.configuration = new_settings;
        self.write()?;

        // Upstream compiles `ajvRestartRequired` against the *override*
        // document (`settings.ts:505-507`), not against the merged settings.
        Ok(settings_schema::restart_required(&overrides))
    }

    /// Upstream `testing.write` (`settings.ts:713`).
    pub fn testing_write(&mut self) -> Result<bool, String> {
        self.write()
    }

    pub fn write(&mut self) -> Result<bool, String> {
        let before = self.configuration.clone();
        let mut applied = self.configuration.clone();

        for (name, value) in &self.env {
            let Some(path) = name.strip_prefix("ZIGBEE2MQTT_CONFIG_") else {
                continue;
            };
            let path = env_path(&path.to_ascii_lowercase());
            let parsed =
                serde_json::from_str(value).unwrap_or_else(|_| Value::String(value.clone()));
            set_path(&mut applied, &path, parsed);
        }

        let changed = !self.env.is_empty() || applied != before;
        self.configuration = applied;

        // Upstream `write()` (`settings.ts:206-269`): persist the settings and
        // the split devices/groups files. Those files are written from `files`,
        // so renames/removals that touched a split file land there while
        // `configuration.yaml` keeps the reference (`devices: devices.yaml`).
        if let Some(dir) = self.path.clone() {
            for (name, value) in &self.files {
                if name == CONFIGURATION_FILE || name == SECRET_FILE {
                    continue;
                }
                crate::util::yaml::write_if_changed(dir.join(name), value)
                    .map_err(|error| error.to_string())?;
            }
            crate::util::yaml::write_if_changed(dir.join(CONFIGURATION_FILE), &self.configuration)
                .map_err(|error| error.to_string())?;
        }

        self.files
            .insert(CONFIGURATION_FILE.to_string(), self.configuration.clone());
        Ok(changed)
    }

    fn find_entity(&self, id: &str) -> Option<(String, String)> {
        for key in ["devices", "groups"] {
            let entities = self.entities(key);
            if entities.contains_key(id) {
                return Some((key.to_string(), id.to_string()));
            }
            for (entry_key, entry) in &entities {
                if entry.get("friendly_name").and_then(Value::as_str) == Some(id) {
                    return Some((key.to_string(), entry_key.clone()));
                }
            }
        }
        None
    }

    fn find_friendly_name(&self, friendly_name: &str) -> Option<(String, String)> {
        for key in ["devices", "groups"] {
            for (entry_key, entry) in self.entities(key) {
                if entry.get("friendly_name").and_then(Value::as_str) == Some(friendly_name) {
                    return Some((key.to_string(), entry_key));
                }
            }
        }
        None
    }

    fn set_entity_friendly_name(&mut self, entity_type: &str, key: &str, name: &str) {
        if let Some(file) = self.entity_option_files(entity_type, key) {
            if let Some(entry) = self
                .files
                .get_mut(&file)
                .and_then(|value| value.get_mut(key))
            {
                entry["friendly_name"] = Value::String(name.to_string());
            }
        } else if let Some(entry) = self
            .configuration
            .get_mut(entity_type)
            .and_then(|value| value.get_mut(key))
        {
            entry["friendly_name"] = Value::String(name.to_string());
        }
    }

    /// Upstream `getPersistedSettings()` view after `read()`
    /// (`settings.ts:335-385`): separate device/group files are merged and
    /// `!secret` references are resolved before validation.
    fn normalized_for(&self, settings: &Value) -> Value {
        let mut persisted = settings.clone();

        for key in ["devices", "groups"] {
            let points_at_files = match persisted.get(key) {
                Some(Value::String(_)) => true,
                Some(Value::Array(files)) => !files.is_empty(),
                _ => false,
            };
            if points_at_files {
                persisted[key] = Value::Object(self.entities_in(settings, key));
            }
        }

        let secrets = self.files.get(SECRET_FILE);
        Self::resolve_secrets(&mut persisted, secrets);
        persisted
    }

    fn normalized_persisted(&self) -> Value {
        self.normalized_for(&self.configuration)
    }

    /// Upstream `validateNonRequired()` (`settings.ts:322-333`).
    pub fn validate_non_required(&self) -> Vec<String> {
        settings_schema::validate_non_required(&self.normalized_persisted())
            .iter()
            .map(|error| error.render())
            .collect()
    }

    /// Upstream `validate()` (`settings.ts:268-320`): schema errors first, then
    /// the custom network-key and friendly-name checks.
    pub fn validate(&self) -> Vec<String> {
        let persisted = self.normalized_persisted();
        let schema_errors = settings_schema::validate(&persisted);
        if !schema_errors.is_empty() {
            return schema_errors.iter().map(|error| error.render()).collect();
        }

        let mut errors = Vec::new();
        let applied = self.get();

        for (key, message) in [
            (
                "network_key",
                "advanced.network_key: should be array or 'GENERATE'",
            ),
            ("pan_id", "advanced.pan_id: should be number or 'GENERATE'"),
            (
                "ext_pan_id",
                "advanced.ext_pan_id: should be array or 'GENERATE'",
            ),
        ] {
            if let Some(Value::String(value)) = applied
                .get("advanced")
                .and_then(|advanced| advanced.get(key))
            {
                if value != "GENERATE" {
                    errors.push(format!("{message} (is '{value}')"));
                }
            }
        }

        // Upstream `utils.validateFriendlyName` order is preserved.
        let mut seen = std::collections::HashSet::new();
        for (entity_type, entities) in [
            ("devices", self.entities("devices")),
            ("groups", self.entities("groups")),
        ] {
            for (_id, entity) in entities {
                let Some(name) = entity.get("friendly_name").and_then(Value::as_str) else {
                    continue;
                };
                if !seen.insert(name.to_string()) {
                    errors.push(format!("Duplicate friendly_name '{name}' found"));
                }
                if name.is_empty() {
                    errors.push("friendly_name must be at least 1 char long".to_string());
                }
                if name.starts_with('/') || name.ends_with('/') {
                    errors.push("friendly_name is not allowed to end or start with /".to_string());
                }
                if name.chars().any(|c| c.is_control()) {
                    errors.push("friendly_name is not allowed to contain control char".to_string());
                }
                if let Some(position) = name.rfind('/') {
                    if name[position + 1..]
                        .chars()
                        .all(|character| character.is_ascii_digit())
                    {
                        errors.push(format!(
                            "Friendly name cannot end with a \"/DIGIT\" ('{name}')"
                        ));
                    }
                }
                if name.contains('+') || name.contains('#') {
                    errors.push(format!(
                        "MQTT wildcard (+ and #) not allowed in friendly_name ('{name}')"
                    ));
                }

                if entity_type == "devices" {
                    if let Some(icon) = entity.get("icon").and_then(Value::as_str) {
                        if !icon.starts_with("device_icons/")
                            && !icon.starts_with("http://")
                            && !icon.starts_with("https://")
                        {
                            errors.push(format!(
                                "Device icon of '{name}' should start with 'device_icons/', got '{icon}'"
                            ));
                        }
                    }
                }
            }
        }

        let mqtt_version = applied
            .get("mqtt")
            .and_then(|mqtt| mqtt.get("version"))
            .and_then(Value::as_u64);
        if mqtt_version != Some(5) {
            for device in self.entities("devices").values() {
                if device.get("retention").is_some_and(js_truthy) {
                    errors.push("MQTT retention requires protocol version 5".to_string());
                }
            }
        }

        errors
    }
}

/// JavaScript truthiness for JSON values (`if (device.retention)`).
fn js_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(value) => *value,
        Value::Number(number) => number.as_f64().is_some_and(|value| value != 0.0),
        Value::String(text) => !text.is_empty(),
        Value::Array(items) => !items.is_empty(),
        Value::Object(map) => !map.is_empty(),
    }
}

fn merge_entity_options(target: &mut Map<String, Value>, options: &Value) {
    if let Value::Object(map) = options {
        for (key, value) in map {
            target.insert(key.clone(), value.clone());
        }
    }
}

fn env_path(path: &str) -> Vec<String> {
    match path {
        "serial_disable_led" => vec!["serial".into(), "disable_led".into()],
        "advanced_log_output" => vec!["advanced".into(), "log_output".into()],
        "advanced_network_key" => vec!["advanced".into(), "network_key".into()],
        "advanced_channel" => vec!["advanced".into(), "channel".into()],
        "advanced_output" => vec!["advanced".into(), "output".into()],
        "mqtt_base_topic" => vec!["mqtt".into(), "base_topic".into()],
        "mqtt_server" => vec!["mqtt".into(), "server".into()],
        "mqtt_user" => vec!["mqtt".into(), "user".into()],
        "mqtt_password" => vec!["mqtt".into(), "password".into()],
        "map_options_graphviz_colors_fill" => vec![
            "map_options".into(),
            "graphviz".into(),
            "colors".into(),
            "fill".into(),
        ],
        _ => path.split('_').map(str::to_string).collect(),
    }
}

fn set_path(value: &mut Value, path: &[String], new_value: Value) {
    if path.is_empty() {
        *value = new_value;
        return;
    }
    let mut current = value;
    for key in &path[..path.len() - 1] {
        if !current.get(key.as_str()).is_some_and(Value::is_object) {
            current[key.as_str()] = Value::Object(Map::new());
        }
        current = current.get_mut(key.as_str()).unwrap();
    }
    current[path[path.len() - 1].as_str()] = new_value;
}

fn deep_merge(mut base: Value, overrides: &Value) -> Value {
    match (&mut base, overrides) {
        (Value::Object(base_map), Value::Object(override_map)) => {
            for (key, value) in override_map {
                if let Some(existing) = base_map.get_mut(key) {
                    *existing = deep_merge(existing.clone(), value);
                } else {
                    base_map.insert(key.clone(), value.clone());
                }
            }
            base
        }
        (_, value) => value.clone(),
    }
}

fn defaults() -> Value {
    json!({
        "version": CURRENT_VERSION,
        "homeassistant": {
            "enabled": false,
            "discovery_topic": "homeassistant",
            "status_topic": "homeassistant/status",
            "legacy_action_sensor": false,
            "experimental_event_entities": false,
        },
        "availability": {
            "enabled": false,
            "active": {"timeout": 10, "max_jitter": 30000, "backoff": true, "pause_on_backoff_gt": 0},
            "passive": {"timeout": 1500},
        },
        "frontend": {
            "enabled": false,
            "package": "zigbee2mqtt-windfront",
            "port": 8080,
            "base_url": "/",
        },
        "mqtt": {
            "base_topic": "zigbee2mqtt",
            "include_device_information": false,
            "force_disable_retain": false,
            "maximum_packet_size": 1048576,
            "keepalive": 60,
            "reject_unauthorized": true,
            "version": 4,
        },
        "serial": {"disable_led": false},
        "passlist": [],
        "blocklist": [],
        "map_options": {
            "graphviz": {
                "colors": {
                    "fill": {
                        "enddevice": "#fff8ce",
                        "coordinator": "#e04e5d",
                        "router": "#4ea3e0",
                    },
                    "font": {
                        "coordinator": "#ffffff",
                        "router": "#ffffff",
                        "enddevice": "#000000",
                    },
                    "line": {"active": "#009900", "inactive": "#994444"},
                },
            },
        },
        "ota": {
            "enable_automatic_update_check": false,
            "update_check_interval": 24 * 60,
            "disable_automatic_update_check": false,
            "image_block_request_timeout": 150000,
            "image_block_response_delay": 250,
            "default_maximum_data_size": 50,
        },
        "device_options": {},
        "advanced": {
            "log_rotation": true,
            "log_console_json": false,
            "log_symlink_current": false,
            "log_output": ["console", "file"],
            "log_directory": crate::util::data::get_path().join("log/%TIMESTAMP%").display().to_string(),
            "log_file": "log.log",
            "log_level": "info",
            "log_namespaced_levels": {},
            "log_syslog": {},
            "log_debug_to_mqtt_frontend": false,
            "log_debug_namespace_ignore": "",
            "log_directories_to_keep": 10,
            "pan_id": 0x1a62,
            "ext_pan_id": [0xdd, 0xdd, 0xdd, 0xdd, 0xdd, 0xdd, 0xdd, 0xdd],
            "channel": 11,
            "cache_state": true,
            "cache_state_persistent": true,
            "cache_state_send_on_startup": true,
            "last_seen": "disable",
            "elapsed": false,
            "network_key": [1, 3, 5, 7, 9, 11, 13, 15, 0, 2, 4, 6, 8, 10, 12, 13],
            "timestamp_format": "YYYY-MM-DD HH:mm:ss",
            "output": "json",
            "enable_external_js": true,
            "enable_ota": false,
        },
        "health": {"interval": 10, "reset_on_check": false},
    })
}
