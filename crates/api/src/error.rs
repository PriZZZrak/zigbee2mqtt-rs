//! The errors of the zigbee2mqtt API, worded exactly as zigbee2mqtt words them: the frontend and
//! users' scripts match on the text. Every zigbee2mqtt text is here, grouped by the file it
//! comes from. The errors of the core and the application ([`CoreError`]) and the OTA extension's
//! ([`OtaError`]) are worded only here.

use serde_json::Value as Json;

use app::ota::OtaError;
use devices::{ConvertError, Verb};
use protocol::types::Ieee;
use zigbee::{CoreError, KeyError};

#[derive(Debug, thiserror::Error)]
pub(super) enum ApiError {
    // --- extension/bridge.ts, util/settings.ts
    #[error("Invalid payload")]
    InvalidPayload,
    #[error("Device '{0}' does not exist")]
    DeviceNotFound(String),
    #[error("Group '{0}' does not exist")]
    GroupNotFound(String),
    #[error("Device '{device}' does not have endpoint '{endpoint}'")]
    NoEndpoint { device: String, endpoint: String },
    #[error("No device has joined since start")]
    NoneJoined,
    /// zigbee2mqtt `Device.reInterview`.
    #[error("Interview of '{name}' ({ieee}) failed: Error: {error:#}")]
    InterviewFailed {
        name: String,
        ieee: Ieee,
        error: CoreError,
    },
    /// zigbee2mqtt interpolates the JavaScript `Error`: `Error: <message>`.
    #[error("Failed to remove device '{name}'{flags} (Error: {error:#})")]
    RemoveFailed {
        name: String,
        /// ` (block: .., force: .., keep config: .., clear cache: ..)`
        flags: String,
        error: CoreError,
    },
    #[error("Invalid action")]
    InvalidAction,
    /// `group/add` with an `id` JavaScript's `Number` can't read
    #[error("Group ID must be a number")]
    GroupIdNotANumber,
    #[error("Failed to factory reset device through Touchlink")]
    TouchlinkResetFailed,

    // --- extension/configure.ts
    #[error("Device '{0}' cannot be configured")]
    CannotConfigure(String),
    #[error("Failed to configure ({0:#})")]
    ConfigureFailed(CoreError),

    // --- extension/bind.ts
    #[error("Source device '{0}' does not exist")]
    SourceNotFound(String),
    #[error("Target device or group '{0}' does not exist")]
    TargetNotFound(String),
    /// No cluster to bind (`bind` / `unbind`).
    #[error("Nothing to {0}")]
    NothingToBind(&'static str),
    /// Every cluster failed (`bind` / `unbind`).
    #[error("Failed to {0}")]
    BindFailed(&'static str),

    // --- extension/networkMap.ts
    #[error("Type '{0}' not supported, allowed are: raw,graphviz,plantuml")]
    MapType(String),

    // --- extension/otaUpdate.ts
    #[error("{}", ota_text(name, error))]
    Ota { name: String, error: OtaError },

    // --- extension/externalJS.ts (`converter/save`, `converter/remove`)
    #[error("{name} contains invalid code: {error:#}")]
    InvalidCode { name: String, error: anyhow::Error },
    #[error("{name} ({}) doesn't exists", path.display())]
    ScriptNotFound {
        name: String,
        path: std::path::PathBuf,
    },

    // --- extension/publish.ts: logged, `set` / `get` topics have no response
    #[error("Entity '{0}' is unknown")]
    EntityUnknown(String),
    #[error("Cannot publish to unsupported device '{0}'")]
    PublishUnsupported(String),
    #[error("Device '{device}' has no endpoint '{endpoint}'")]
    PublishNoEndpoint { device: String, endpoint: String },
    #[error(
        "No converter available for '{key}' on '{name}': ({})",
        protocol::js::stable_stringify(value)
    )]
    NoConverter {
        key: String,
        name: String,
        value: Json,
    },
    #[error("No converter available for '{}' '{key}' ({})", verb.as_str(), protocol::js::string(value))]
    NoConvert {
        verb: Verb,
        key: String,
        value: Json,
    },
    /// zigbee2mqtt interpolates the JavaScript `Error`: `Error: <message>`.
    #[error("Publish '{}' '{key}' to '{name}' failed: 'Error: {error:#}'", verb.as_str())]
    PublishFailed {
        verb: Verb,
        key: String,
        name: String,
        error: ConvertError,
    },

    // --- zigbee-herdsman-converters converters/actions.ts (`philips_hue_factory_reset`)
    /// Node's message of the `assert` without a message of its own.
    #[error(
        "The expression evaluated to a falsy value:\n\n  (0, node_assert_1.default)(typeof extendedPanId === \"string\" && /^0x[a-f0-9]{{16}}$/i.test(extendedPanId))\n"
    )]
    HueResetExtendedPanId,
    #[error("serial_numbers must be an array of 6-character hex strings")]
    HueResetSerialNumbers,

    // --- zigbee2mqtt-rs
    #[error("Request '{0}' is not supported by zigbee2mqtt-rs yet")]
    UnsupportedRequest(String),
    #[error("Invalid group ID")]
    InvalidGroupId,
    /// zigbee2mqtt: `JavaScript file must have '.mjs', '.js' or '.cjs' extension`
    #[error("Device definition file must have '.rhai' extension")]
    NotRhai,
    #[error("'{0}' is not a file name in the external definitions directory")]
    InvalidScriptName(String),
    /// Errors worded where they happen: herdsman's (`Timeout - ...`), a Rhai `throw` (kept as it
    /// is, CLAUDE.md section 6.3), parsing.
    #[error(transparent)]
    Other(#[from] anyhow::Error),
}

/// The core's and the application's errors outside `set` / `get`. Handlers resolve the names a
/// request gives before calling them, so a device that is gone by then is named by its address.
impl From<CoreError> for ApiError {
    fn from(e: CoreError) -> Self {
        match e {
            CoreError::DeviceNotFound(ieee) => Self::DeviceNotFound(ieee.to_string()),
            CoreError::Other(e) => Self::Other(e),
            e => Self::Other(e.into()),
        }
    }
}

impl ApiError {
    /// zigbee2mqtt `publish.ts`: what a failed `set` / `get` of the device or group `name`
    /// logs, one line per failed key.
    pub(super) fn publish(e: CoreError, verb: Verb, name: &str) -> Vec<Self> {
        match e {
            CoreError::Unsupported(_) => vec![Self::PublishUnsupported(name.into())],
            CoreError::Convert(ConvertError::NoEndpoint(endpoint)) => {
                vec![Self::PublishNoEndpoint {
                    device: name.into(),
                    endpoint,
                }]
            }
            CoreError::Keys(keys) => keys
                .into_iter()
                .map(|KeyError { key, value, error }| match error {
                    ConvertError::NoConverter => Self::NoConverter {
                        key,
                        name: name.into(),
                        value,
                    },
                    ConvertError::NoConvert(verb) => Self::NoConvert { verb, key, value },
                    error => Self::PublishFailed {
                        verb,
                        key,
                        name: name.into(),
                        error,
                    },
                })
                .collect(),
            CoreError::DeviceNotFound(_) => vec![Self::EntityUnknown(name.into())],
            e => vec![e.into()],
        }
    }

    /// An OTA request for the device `id` (as the request names it), called `name`.
    pub(super) fn ota(error: OtaError, id: &str, name: String) -> Self {
        match error {
            OtaError::DeviceNotFound => Self::DeviceNotFound(id.into()),
            OtaError::InvalidPayload => Self::InvalidPayload,
            OtaError::Other(e) => Self::Other(e),
            error => Self::Ota { name, error },
        }
    }
}

/// zigbee2mqtt `otaUpdate.ts`.
fn ota_text(name: &str, error: &OtaError) -> String {
    match error {
        OtaError::NotSupported => format!("Device '{name}' does not support OTA updates"),
        OtaError::InProgress => {
            format!("OTA update or check for update already in progress for '{name}'")
        }
        OtaError::NothingToAbort => format!("No OTA in progress to abort for device '{name}'"),
        OtaError::CheckFailed(e) => {
            format!("Failed to check if OTA update available for '{name}' ({e:#})")
        }
        OtaError::NoImage => format!("Update of '{name}' failed (No image currently available)"),
        OtaError::UpdateFailed(e) => format!("OTA update of '{name}' failed ({e:#})"),
        // zigbee2mqtt-rs
        OtaError::UnknownRequest(request) => format!("Unknown OTA request '{request}'"),
        // mapped by `ApiError::ota`
        OtaError::DeviceNotFound | OtaError::InvalidPayload | OtaError::Other(_) => {
            error.to_string()
        }
    }
}

#[cfg(test)]
mod tests {
    use anyhow::anyhow;
    use serde_json::json;

    use super::*;

    fn text(e: &ApiError) -> String {
        format!("{e:#}")
    }

    /// Every text, as the zigbee2mqtt file in the comment words it.
    #[test]
    fn texts_are_zigbee2mqtt_s() {
        let plug = || "plug".to_string();
        let flags = " (block: false, force: true, keep config: false, clear cache: false)";
        let cases = [
            // extension/bridge.ts, util/settings.ts
            (ApiError::InvalidPayload, "Invalid payload"),
            (
                ApiError::DeviceNotFound(plug()),
                "Device 'plug' does not exist",
            ),
            (
                ApiError::GroupNotFound("hall".into()),
                "Group 'hall' does not exist",
            ),
            (
                ApiError::NoEndpoint {
                    device: plug(),
                    endpoint: "l3".into(),
                },
                "Device 'plug' does not have endpoint 'l3'",
            ),
            (ApiError::NoneJoined, "No device has joined since start"),
            (ApiError::GroupIdNotANumber, "Group ID must be a number"),
            (
                ApiError::RemoveFailed {
                    name: plug(),
                    flags: flags.into(),
                    error: anyhow!("Device didn't respond").into(),
                },
                "Failed to remove device 'plug' (block: false, force: true, keep config: false, \
                 clear cache: false) (Error: Device didn't respond)",
            ),
            (
                ApiError::InterviewFailed {
                    name: "plug".into(),
                    ieee: Ieee(0x0012_4b00_0000_0001),
                    error: anyhow::anyhow!("Status 'NOT_ACTIVE'").into(),
                },
                "Interview of 'plug' (0x00124b0000000001) failed: Error: Status 'NOT_ACTIVE'",
            ),
            (ApiError::InvalidAction, "Invalid action"),
            // zigbee-herdsman-converters converters/actions.ts
            (
                ApiError::HueResetSerialNumbers,
                "serial_numbers must be an array of 6-character hex strings",
            ),
            (
                ApiError::HueResetExtendedPanId,
                "The expression evaluated to a falsy value:\n\n  (0, node_assert_1.default)(typeof \
                 extendedPanId === \"string\" && /^0x[a-f0-9]{16}$/i.test(extendedPanId))\n",
            ),
            (
                ApiError::TouchlinkResetFailed,
                "Failed to factory reset device through Touchlink",
            ),
            (
                CoreError::TouchlinkBusy.into(),
                "Touchlink operation already in progress",
            ),
            // extension/externalJS.ts
            (
                ApiError::InvalidCode {
                    name: "plug.rhai".into(),
                    error: anyhow!("plug.rhai: Unknown function: nope ()"),
                },
                "plug.rhai contains invalid code: plug.rhai: Unknown function: nope ()",
            ),
            (
                ApiError::ScriptNotFound {
                    name: "plug.rhai".into(),
                    path: "data/external_converters/plug.rhai".into(),
                },
                "plug.rhai (data/external_converters/plug.rhai) doesn't exists",
            ),
            // extension/configure.ts
            (
                ApiError::CannotConfigure(plug()),
                "Device 'plug' cannot be configured",
            ),
            (
                ApiError::ConfigureFailed(anyhow!("Timeout").into()),
                "Failed to configure (Timeout)",
            ),
            // extension/bind.ts
            (
                ApiError::SourceNotFound(plug()),
                "Source device 'plug' does not exist",
            ),
            (
                ApiError::TargetNotFound("hall".into()),
                "Target device or group 'hall' does not exist",
            ),
            (ApiError::NothingToBind("unbind"), "Nothing to unbind"),
            (ApiError::BindFailed("bind"), "Failed to bind"),
            // extension/networkMap.ts
            (
                ApiError::MapType("svg".into()),
                "Type 'svg' not supported, allowed are: raw,graphviz,plantuml",
            ),
            // extension/otaUpdate.ts
            (
                ApiError::ota(OtaError::DeviceNotFound, "0x01", plug()),
                "Device '0x01' does not exist",
            ),
            (
                ApiError::ota(OtaError::NotSupported, "0x01", plug()),
                "Device 'plug' does not support OTA updates",
            ),
            (
                ApiError::ota(OtaError::InProgress, "0x01", plug()),
                "OTA update or check for update already in progress for 'plug'",
            ),
            (
                ApiError::ota(OtaError::NothingToAbort, "0x01", plug()),
                "No OTA in progress to abort for device 'plug'",
            ),
            (
                ApiError::ota(OtaError::CheckFailed(anyhow!("Timeout")), "0x01", plug()),
                "Failed to check if OTA update available for 'plug' (Timeout)",
            ),
            (
                ApiError::ota(OtaError::NoImage, "0x01", plug()),
                "Update of 'plug' failed (No image currently available)",
            ),
            (
                ApiError::ota(OtaError::UpdateFailed(anyhow!("Timeout")), "0x01", plug()),
                "OTA update of 'plug' failed (Timeout)",
            ),
            // extension/publish.ts
            (
                ApiError::EntityUnknown("nope".into()),
                "Entity 'nope' is unknown",
            ),
            (
                ApiError::PublishUnsupported(plug()),
                "Cannot publish to unsupported device 'plug'",
            ),
            (
                ApiError::PublishNoEndpoint {
                    device: plug(),
                    endpoint: "9".into(),
                },
                "Device 'plug' has no endpoint '9'",
            ),
        ];
        for (e, expected) in &cases {
            assert_eq!(text(e), *expected);
        }
    }

    /// zigbee2mqtt `publish.ts`: one line per failed key, the others are still sent.
    #[test]
    fn failed_set_and_get_are_logged_like_zigbee2mqtt() {
        let keys = CoreError::Keys(vec![
            KeyError {
                key: "color".into(),
                value: json!({"y": 0.3, "x": 0.5}),
                error: ConvertError::NoConverter,
            },
            KeyError {
                key: "state".into(),
                value: json!("ON"),
                error: ConvertError::NoConvert(Verb::Set),
            },
            KeyError {
                key: "brightness".into(),
                value: json!(254),
                error: ConvertError::Failed(anyhow!(
                    "Status 'UNSUP_COMMAND' genLevelCtrl:moveToLevel"
                )),
            },
        ]);
        let logged: Vec<String> = ApiError::publish(keys, Verb::Set, "lamp")
            .iter()
            .map(text)
            .collect();
        assert_eq!(
            logged,
            [
                r#"No converter available for 'color' on 'lamp': ({"x":0.5,"y":0.3})"#,
                "No converter available for 'set' 'state' (ON)",
                "Publish 'set' 'brightness' to 'lamp' failed: 'Error: Status 'UNSUP_COMMAND' \
                 genLevelCtrl:moveToLevel'",
            ]
        );
        let get = CoreError::Keys(vec![KeyError {
            key: "state".into(),
            value: json!(""),
            error: ConvertError::NoConvert(Verb::Get),
        }]);
        assert_eq!(
            text(&ApiError::publish(get, Verb::Get, "lamp")[0]),
            "No converter available for 'get' 'state' ()"
        );
        let unsupported = CoreError::Unsupported(Ieee(1));
        assert_eq!(
            text(&ApiError::publish(unsupported, Verb::Set, "lamp")[0]),
            "Cannot publish to unsupported device 'lamp'"
        );
        let endpoint = CoreError::Convert(ConvertError::NoEndpoint("9".into()));
        assert_eq!(
            text(&ApiError::publish(endpoint, Verb::Get, "lamp")[0]),
            "Device 'lamp' has no endpoint '9'"
        );
    }

    #[test]
    fn controller_errors_keep_their_text() {
        let gone = ApiError::from(CoreError::DeviceNotFound(Ieee(0x0012_4b00_0000_0001)));
        assert_eq!(text(&gone), "Device '0x00124b0000000001' does not exist");
        let timeout = anyhow!("Timeout - 4660 - 1 - 7 - 6 - 0 after 10000ms").context("on");
        assert_eq!(
            text(&ApiError::from(CoreError::from(timeout))),
            "on: Timeout - 4660 - 1 - 7 - 6 - 0 after 10000ms"
        );
    }
}
