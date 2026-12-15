//! The converter model: messages, converter context ([`Meta`]), converters and extends.

use serde_json::{Map, Value as Json};

mod converters;
mod definition_meta;
mod endpoints;
mod message;
mod meta;

pub use converters::*;
pub use definition_meta::*;
pub use endpoints::*;
pub use message::*;
pub use meta::*;

pub type Payload = Map<String, Json>;

#[cfg(test)]
mod tests {
    use super::*;

    /// herdsman's `deviceInterview` comes with a status; a hook on `deviceInterview:successful`
    /// is a handler checking `event.data.status === "successful"`.
    #[test]
    fn a_successful_interview_is_also_an_interview() {
        let successful: DeviceEvent = "deviceInterview:successful".parse().unwrap();
        assert_eq!(successful, DeviceEvent::InterviewSuccessful);
        assert!(DeviceEvent::Interview.fires_on(DeviceEvent::InterviewSuccessful));
        assert!(DeviceEvent::Interview.fires_on(DeviceEvent::Interview));
        assert!(!successful.fires_on(DeviceEvent::Interview));
        assert!(!DeviceEvent::Announce.fires_on(DeviceEvent::InterviewSuccessful));
    }

    /// zigbee2mqtt logs a message herdsman cannot parse with its frame buffer
    /// (`data '{"type":"Buffer","data":[..]}'`), a parsed one with its payload.
    #[test]
    fn logged_data_shows_the_frame_of_raw_messages() {
        let mut msg = ZclMessage {
            cluster: "manuSpecificTuya".into(),
            msg_type: MessageType::Raw,
            endpoint: 1,
            data: Payload::new(),
            linkquality: 100,
            tsn: 7,
            raw: vec![0x09, 0x07, 0x24, 0x00],
            group_id: 0,
        };
        assert_eq!(msg.logged_data(), r#"{"data":[9,7,36,0],"type":"Buffer"}"#);
        msg.msg_type = MessageType::AttributeReport;
        assert_eq!(msg.logged_data(), "{}");
        msg.data.insert("onOff".into(), 1.into());
        msg.data.insert("currentLevel".into(), 254.into());
        // zigbee2mqtt's `stringify`: keys sorted, no spaces
        assert_eq!(msg.logged_data(), r#"{"currentLevel":254,"onOff":1}"#);
    }

    #[test]
    fn message_types_use_herdsman_names() {
        for (text, t) in [
            ("attributeReport", MessageType::AttributeReport),
            ("readResponse", MessageType::ReadResponse),
            ("commandOn", MessageType::command("on")),
            ("commandMcuSyncTime", MessageType::command("mcuSyncTime")),
            ("command17", MessageType::command("17")),
            ("raw", MessageType::Raw),
            ("write", MessageType::Write),
        ] {
            assert_eq!(text.parse::<MessageType>(), Ok(t.clone()), "{text}");
            assert_eq!(t.to_string(), text);
        }
        assert!("command".parse::<MessageType>().is_err());
        assert!("attributereport".parse::<MessageType>().is_err());
        assert_eq!(MessageType::command("on").command_name(), Some("on"));
        assert!(MessageType::ReadResponse.is_attribute_data());
    }
}
