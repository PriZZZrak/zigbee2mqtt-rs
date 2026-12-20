//! Ready-made devices, and the parts to build others from.

use std::collections::BTreeMap;
use std::time::Duration;

use zigbee_primitives::Ieee;
use zigbee_zcl::{DataType, Value, attr, cluster_id};

use super::{Attributes, SimDevice, SimEndpoint, SimFirmware, TuyaValue, tuya};

/// The manufacturer name simulated devices report.
pub const SIM_MANUFACTURER: &str = "zigbee-bridge-sim";

/// Power sources in the Basic cluster.
const MAINS: u8 = 0x01;
const BATTERY: u8 = 0x03;

fn basic(manufacturer: &str, model: &str, power_source: u8) -> Attributes {
    BTreeMap::from([
        (attr::basic::ZCL_VERSION, Value::u8(8)),
        (attr::basic::APPLICATION_VERSION, Value::u8(1)),
        (attr::basic::STACK_VERSION, Value::u8(2)),
        (attr::basic::HW_VERSION, Value::u8(1)),
        (attr::basic::MANUFACTURER_NAME, Value::string(manufacturer)),
        (attr::basic::MODEL_IDENTIFIER, Value::string(model)),
        (attr::basic::DATE_CODE, Value::string("20261119")),
        (attr::basic::POWER_SOURCE, Value::enum8(power_source)),
        (attr::basic::SW_BUILD_ID, Value::string("1.0.0")),
    ])
}

fn identify() -> Attributes {
    BTreeMap::from([(attr::identify::IDENTIFY_TIME, Value::u16(0))])
}

fn groups() -> Attributes {
    BTreeMap::from([(attr::groups::NAME_SUPPORT, Value::map8(0))])
}

fn scenes() -> Attributes {
    BTreeMap::from([
        (attr::scenes::SCENE_COUNT, Value::u8(0)),
        (attr::scenes::NAME_SUPPORT, Value::map8(0)),
    ])
}

/// A full battery of 3 V.
fn battery() -> Attributes {
    use attr::power_configuration as power;
    BTreeMap::from([
        (power::BATTERY_VOLTAGE, Value::u8(30)),
        (power::BATTERY_PERCENTAGE_REMAINING, Value::u8(200)),
    ])
}

fn on_off() -> Attributes {
    BTreeMap::from([(attr::on_off::ON_OFF, Value::bool(false))])
}

impl SimEndpoint {
    /// An endpoint of the Home Automation profile without clusters.
    pub fn new(endpoint: u8, device_id: u16) -> SimEndpoint {
        SimEndpoint {
            endpoint,
            profile_id: zigbee_zcl::PROFILE_HOME_AUTOMATION,
            device_id,
            ..SimEndpoint::default()
        }
    }

    /// Add a server cluster with its attributes.
    pub fn server(
        mut self,
        cluster: u16,
        attributes: impl IntoIterator<Item = (u16, Value)>,
    ) -> Self {
        let server = self.servers.entry(cluster).or_default();
        server.extend(attributes);
        self
    }

    /// Add an attribute that is only there for frames with the manufacturer code `code`.
    pub fn manufacturer_attribute(
        mut self,
        code: u16,
        cluster: u16,
        attribute: u16,
        value: Value,
    ) -> Self {
        self.manufacturer_codes.insert((cluster, attribute), code);
        self.server(cluster, [(attribute, value)])
    }

    /// Add client clusters.
    pub fn client(mut self, clusters: &[u16]) -> Self {
        self.clients.extend(clusters);
        self
    }
}

impl SimDevice {
    fn new(ieee: Ieee, router: bool, endpoints: Vec<SimEndpoint>) -> SimDevice {
        let (lqi, rssi) = if router { (230, -40) } else { (180, -58) };
        SimDevice {
            ieee,
            router,
            sleepy: !router,
            legacy: false,
            install_code_key: None,
            manufacturer_code: 0x1234,
            endpoints,
            lqi,
            rssi,
            pairing: true,
            firmware: None,
            parent: None,
            long_poll: None,
            travel_time: Duration::from_secs(2),
            datapoints: BTreeMap::new(),
            hooks: Vec::new(),
        }
    }

    /// A mains-powered router with these endpoints.
    pub fn router(ieee: Ieee, endpoints: Vec<SimEndpoint>) -> SimDevice {
        SimDevice::new(ieee, true, endpoints)
    }

    /// A battery-powered, sleepy end device with these endpoints.
    pub fn end_device(ieee: Ieee, endpoints: Vec<SimEndpoint>) -> SimDevice {
        SimDevice::new(ieee, false, endpoints)
    }

    /// Give the device the manufacturer name and model a host recognizes it by.
    pub fn named(mut self, manufacturer: &str, model: &str) -> SimDevice {
        let power = if self.router { MAINS } else { BATTERY };
        if let Some(first) = self.endpoints.first_mut() {
            let attributes = first.servers.entry(cluster_id::BASIC).or_default();
            if attributes.is_empty() {
                *attributes = basic(manufacturer, model, power);
            }
            let name = |v| Value::string(v);
            attributes.insert(attr::basic::MANUFACTURER_NAME, name(manufacturer));
            attributes.insert(attr::basic::MODEL_IDENTIFIER, name(model));
        }
        self
    }

    /// Put the device in range of the router `parent` only.
    pub fn behind(mut self, parent: Ieee) -> SimDevice {
        self.parent = Some(parent);
        self
    }

    /// A battery temperature and humidity sensor (sleepy end device).
    pub fn temperature_humidity_sensor(ieee: Ieee) -> SimDevice {
        use attr::temperature_measurement as temperature;
        let endpoint = SimEndpoint::new(1, 0x0302)
            .server(cluster_id::POWER_CONFIGURATION, battery())
            .server(cluster_id::IDENTIFY, identify())
            .server(
                cluster_id::TEMPERATURE_MEASUREMENT,
                [
                    (temperature::MEASURED_VALUE, Value::i16(2000)),
                    (temperature::MIN_MEASURED_VALUE, Value::i16(-4000)),
                    (temperature::MAX_MEASURED_VALUE, Value::i16(12500)),
                ],
            )
            .server(
                cluster_id::RELATIVE_HUMIDITY_MEASUREMENT,
                [(
                    attr::relative_humidity_measurement::MEASURED_VALUE,
                    Value::u16(4500),
                )],
            )
            .client(&[cluster_id::OTA_UPGRADE]);
        SimDevice::end_device(ieee, vec![endpoint]).named(SIM_MANUFACTURER, "SIM-TH1")
    }

    /// A mains-powered on/off plug with power metering (router).
    pub fn plug(ieee: Ieee) -> SimDevice {
        use attr::electrical_measurement as electrical;
        let endpoint = SimEndpoint::new(1, 0x0051)
            .server(cluster_id::IDENTIFY, identify())
            .server(cluster_id::GROUPS, groups())
            .server(cluster_id::SCENES, scenes())
            .server(cluster_id::ON_OFF, on_off())
            .server(
                cluster_id::ELECTRICAL_MEASUREMENT,
                [
                    (electrical::ACTIVE_POWER, Value::Int(DataType::Int16, 0)),
                    (electrical::RMS_VOLTAGE, Value::u16(230)),
                    (electrical::RMS_CURRENT, Value::u16(0)),
                    (electrical::AC_VOLTAGE_MULTIPLIER, Value::u16(1)),
                    (electrical::AC_VOLTAGE_DIVISOR, Value::u16(1)),
                    (electrical::AC_CURRENT_MULTIPLIER, Value::u16(1)),
                    (electrical::AC_CURRENT_DIVISOR, Value::u16(1000)),
                    (electrical::AC_POWER_MULTIPLIER, Value::u16(1)),
                    (electrical::AC_POWER_DIVISOR, Value::u16(1)),
                ],
            )
            .client(&[cluster_id::OTA_UPGRADE]);
        let mut plug = SimDevice::router(ieee, vec![endpoint]).named(SIM_MANUFACTURER, "SIM-PLUG1");
        plug.firmware = Some(SimFirmware {
            image_type: 0x0001,
            file_version: 0x0100_0000,
            image: Vec::new(),
            reject_next: None,
        });
        plug
    }

    /// A door contact sensor using an IAS zone (sleepy end device).
    pub fn contact_sensor(ieee: Ieee) -> SimDevice {
        let endpoint = SimEndpoint::new(1, 0x0402)
            .server(cluster_id::POWER_CONFIGURATION, battery())
            .server(
                cluster_id::IAS_ZONE,
                [
                    (attr::ias_zone::ZONE_STATE, Value::enum8(0)),
                    (attr::ias_zone::ZONE_TYPE, Value::enum16(0x0015)),
                    (attr::ias_zone::ZONE_STATUS, Value::map16(0)),
                    (attr::ias_zone::IAS_CIE_ADDRESS, Value::Ieee(Ieee::ZERO)),
                    (attr::ias_zone::ZONE_ID, Value::u8(0xFF)),
                ],
            );
        let mut sensor = SimDevice::end_device(ieee, vec![endpoint]);
        (sensor.lqi, sensor.rssi) = (150, -70);
        sensor.named(SIM_MANUFACTURER, "SIM-DOOR1")
    }

    /// A lamp with brightness, color and color temperature (router).
    pub fn light(ieee: Ieee) -> SimDevice {
        use attr::color_control as color;
        use attr::level_control as level;
        let endpoint = SimEndpoint::new(1, 0x010D)
            .server(cluster_id::IDENTIFY, identify())
            .server(cluster_id::GROUPS, groups())
            .server(cluster_id::SCENES, scenes())
            .server(cluster_id::ON_OFF, on_off())
            .server(
                cluster_id::LEVEL_CONTROL,
                [
                    (level::CURRENT_LEVEL, Value::u8(254)),
                    (level::OPTIONS, Value::map8(0)),
                ],
            )
            .server(
                cluster_id::COLOR_CONTROL,
                [
                    (color::CURRENT_HUE, Value::u8(0)),
                    (color::CURRENT_SATURATION, Value::u8(0)),
                    (color::CURRENT_X, Value::u16(24939)),
                    (color::CURRENT_Y, Value::u16(24701)),
                    (color::COLOR_TEMPERATURE_MIREDS, Value::u16(370)),
                    (color::COLOR_MODE, Value::enum8(2)),
                    (color::OPTIONS, Value::map8(0)),
                    (color::ENHANCED_CURRENT_HUE, Value::u16(0)),
                    (color::ENHANCED_COLOR_MODE, Value::enum8(2)),
                    (color::COLOR_LOOP_ACTIVE, Value::u8(0)),
                    (color::COLOR_CAPABILITIES, Value::map16(0x001F)),
                    (color::COLOR_TEMP_PHYSICAL_MIN_MIREDS, Value::u16(153)),
                    (color::COLOR_TEMP_PHYSICAL_MAX_MIREDS, Value::u16(500)),
                ],
            );
        SimDevice::router(ieee, vec![endpoint]).named(SIM_MANUFACTURER, "SIM-LIGHT1")
    }

    /// A roller shade (router).
    pub fn cover(ieee: Ieee) -> SimDevice {
        use attr::window_covering as covering;
        let endpoint = SimEndpoint::new(1, 0x0202)
            .server(cluster_id::IDENTIFY, identify())
            .server(cluster_id::GROUPS, groups())
            .server(cluster_id::SCENES, scenes())
            .server(
                cluster_id::WINDOW_COVERING,
                [
                    (covering::WINDOW_COVERING_TYPE, Value::enum8(0)),
                    (covering::CONFIG_STATUS, Value::map8(0x0B)),
                    (covering::CURRENT_POSITION_LIFT_PERCENTAGE, Value::u8(0)),
                    (covering::MODE, Value::map8(0)),
                ],
            );
        SimDevice::router(ieee, vec![endpoint]).named(SIM_MANUFACTURER, "SIM-COVER1")
    }

    /// A radiator valve (sleepy end device with Poll Control).
    pub fn thermostat(ieee: Ieee) -> SimDevice {
        use attr::poll_control as poll;
        use attr::thermostat as heating;
        let endpoint = SimEndpoint::new(1, 0x0301)
            .server(cluster_id::POWER_CONFIGURATION, battery())
            .server(cluster_id::IDENTIFY, identify())
            .server(
                cluster_id::POLL_CONTROL,
                [
                    (poll::CHECK_IN_INTERVAL, Value::u32(14400)),
                    (poll::LONG_POLL_INTERVAL, Value::u32(24)),
                    (poll::SHORT_POLL_INTERVAL, Value::u16(2)),
                    (poll::FAST_POLL_TIMEOUT, Value::u16(40)),
                ],
            )
            .server(
                cluster_id::THERMOSTAT,
                [
                    (heating::LOCAL_TEMPERATURE, Value::i16(2000)),
                    (
                        heating::LOCAL_TEMPERATURE_CALIBRATION,
                        Value::Int(DataType::Int8, 0),
                    ),
                    (heating::OCCUPIED_HEATING_SETPOINT, Value::i16(2000)),
                    (heating::PI_HEATING_DEMAND, Value::u8(0)),
                    (heating::CONTROL_SEQUENCE_OF_OPERATION, Value::enum8(2)),
                    (heating::SYSTEM_MODE, Value::enum8(4)),
                    (heating::RUNNING_STATE, Value::map16(0)),
                ],
            );
        SimDevice::end_device(ieee, vec![endpoint]).named(SIM_MANUFACTURER, "SIM-TRV1")
    }

    /// A battery remote that controls what its clusters are bound to (sleepy end device).
    pub fn remote(ieee: Ieee) -> SimDevice {
        let endpoint = SimEndpoint::new(1, 0x0820)
            .server(cluster_id::POWER_CONFIGURATION, battery())
            .server(cluster_id::IDENTIFY, identify())
            .client(&[
                cluster_id::GROUPS,
                cluster_id::SCENES,
                cluster_id::ON_OFF,
                cluster_id::LEVEL_CONTROL,
            ]);
        SimDevice::end_device(ieee, vec![endpoint]).named(SIM_MANUFACTURER, "SIM-REMOTE1")
    }

    /// A Tuya device (model TS0601) with these datapoints (router).
    pub fn tuya(
        ieee: Ieee,
        manufacturer: &str,
        datapoints: impl IntoIterator<Item = (u8, TuyaValue)>,
    ) -> SimDevice {
        let endpoint = SimEndpoint::new(1, 0x0051)
            .server(cluster_id::GROUPS, groups())
            .server(cluster_id::SCENES, scenes())
            .server(tuya::CLUSTER, [])
            .client(&[cluster_id::TIME, cluster_id::OTA_UPGRADE]);
        let mut device = SimDevice::router(ieee, vec![endpoint]).named(manufacturer, "TS0601");
        device.manufacturer_code = 0x1002;
        device.datapoints = datapoints.into_iter().collect();
        device
    }
}
