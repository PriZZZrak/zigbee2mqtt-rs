//! Duplicate external-definition precedence against the pinned Node oracle.

use std::sync::Arc;

use serde_json::Value;
use zigbee_apiarist::controller::database::{Database, DeviceType};
use zigbee_apiarist::controller::model::device::{Device as ZhDevice, InterviewState};
use zigbee_apiarist::controller::model::entity::inject_database;
use zigbee_converters::{Definition, DefinitionRegistry, Fingerprint};

fn definition(model: &str, vendor: &str, priority: Option<i32>) -> Definition {
    let mut definition = Definition::new(model, vendor, vendor);
    definition.zigbee_model = vec![model.to_owned()];
    definition.exposes = zigbee_converters::Exposes::Static(Vec::new());
    if let Some(priority) = priority {
        definition.fingerprint = vec![Fingerprint {
            model_id: Some(model.to_owned()),
            manufacturer_name: Some("M".to_owned()),
            type_: Some("Router".to_owned()),
            endpoint_id: None,
            priority,
        }];
    }
    definition
}

#[test]
fn duplicate_external_precedence_matches_pinned_node_oracle() {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/external_precedence.json");
    let fixture: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();

    inject_database(Arc::new(std::sync::Mutex::new(Database::open(
        std::env::temp_dir().join(format!("z2m-external-precedence-{}.db", std::process::id())),
    ))));
    ZhDevice::reset_cache();
    let zh = ZhDevice::create(
        DeviceType::Router,
        "0x00124b0000000001",
        0x1234,
        Some(1),
        Some("M".to_owned()),
        Some("Mains".to_owned()),
        Some("DUP".to_owned()),
        InterviewState::Successful,
        None,
    )
    .unwrap();
    zh.create_endpoint(1).unwrap();

    for case in fixture["cases"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let first = &case["first"];
        let second = &case["second"];
        // Upstream addExternalDefinition unshifts, so the last added module is
        // first in the candidate list.
        let mut registry = DefinitionRegistry::new();
        registry.register_shared_external(Arc::new(definition(
            second["model"].as_str().unwrap(),
            second["vendor"].as_str().unwrap(),
            case["name"]
                .as_str()
                .unwrap()
                .contains("higher")
                .then_some(10)
                .or_else(|| {
                    case["name"]
                        .as_str()
                        .unwrap()
                        .contains("equal")
                        .then_some(10)
                })
                .or_else(|| {
                    case["name"]
                        .as_str()
                        .unwrap()
                        .contains("last-added")
                        .then_some(0)
                }),
        )));
        registry.register_shared_external(Arc::new(definition(
            first["model"].as_str().unwrap(),
            first["vendor"].as_str().unwrap(),
            case["name"]
                .as_str()
                .unwrap()
                .contains("higher")
                .then_some(5),
        )));
        let selected = registry.find_by_device(&zh, false);
        match case["expected"].as_object() {
            Some(expected) => {
                let selected = selected.unwrap_or_else(|| panic!("{name}: no definition"));
                assert_eq!(
                    selected.model,
                    expected["model"].as_str().unwrap(),
                    "{name}"
                );
                assert_eq!(
                    selected.vendor,
                    expected["vendor"].as_str().unwrap(),
                    "{name}"
                );
            }
            None => assert!(selected.is_none(), "{name}: expected no definition"),
        }
    }
}
