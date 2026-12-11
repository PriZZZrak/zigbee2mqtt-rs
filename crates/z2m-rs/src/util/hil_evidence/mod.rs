//! Local diagnostics and remote telemetry facade.
//!
//! The real sink (NDJSON, rotation, spool, HTTPS shipping) is compiled only
//! with the `telemetry` feature. The normal release build uses the no-op
//! facade below, so no telemetry code or runtime state is linked into the
//! product binary.

#[cfg(feature = "telemetry")]
mod telemetry;

#[cfg(feature = "telemetry")]
pub use telemetry::*;

#[cfg(not(feature = "telemetry"))]
mod disabled {
    use serde_json::Value;

    pub fn frame(
        _ieee: &str,
        _endpoint: u8,
        _cluster: &Value,
        _message_type: &str,
        _tsn: Option<u8>,
        _manufacturer_code: Option<u16>,
        _linkquality: u8,
        _raw_data: &[u8],
        _data: &Value,
    ) {
    }

    pub fn definition(_ieee: &str, _model: &str, _vendor: &str) {}

    pub fn definition_identity(
        _ieee: &str,
        _file: Option<&str>,
        _index: Option<u32>,
        _model: &str,
        _vendor: &str,
        _white_label: bool,
        _fingerprint: &Value,
    ) {
    }

    pub fn decoded(_ieee: &str, _model: &str, _cluster: &str, _data: &Value) {}

    pub fn error(_ieee: &str, _stage: &str, _message: &str) {}

    pub fn publish(_ieee: &str, _name: &str, _payload: &Value) {}

    pub fn host_request(_device: &str, _operation: &Value) {}

    pub fn host_result(_device: &str, _correlation: u64, _result: &Value) {}

    pub fn converter_call(_ieee: &str, _kind: &str, _key: Option<&str>) {}

    pub fn health(_payload: &Value) {}

    pub fn runtime_snapshot(_payload: Value) {}

    pub fn lifecycle(_event: &str, _payload: Value) {}

    pub fn bridge_state(_state: &str, _payload: Value) {}

    pub fn mqtt_in(_topic: &str, _payload: &str) {}

    pub fn mqtt_out(_topic: &str, _payload: &str, _qos: u8, _retain: bool) {}

    pub fn mqtt_state(_state: &str, _detail: &str) {}

    pub fn znp_frame(_direction: &str, _bytes: &[u8]) {}

    pub fn znp_message(_direction: &str, _subsystem: &str, _command: &str, _payload: &Value) {}

    pub fn init() {}

    pub fn telemetry_failures() -> u64 {
        0
    }
}

#[cfg(not(feature = "telemetry"))]
pub use disabled::*;

