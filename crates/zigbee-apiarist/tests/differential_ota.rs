//! Differential checks for the OTA parser, block payloads and matching against
//! committed fixtures generated from pinned zigbee-herdsman v11.2.0.
//!
//! Regenerate with `tsx tools/oracle/generate-ota.mjs`; `cargo test` never
//! requires Node.

use std::path::PathBuf;

use serde_json::Value;
use sha2::{Digest, Sha256};

use zigbee_apiarist::controller::helpers::ota::{
    build_image_block_payload, find_matching_image, image_available, parse_ota_firmware,
    parse_ota_index, OtaCurrentImage, OtaExtraMetas, OtaFirmware,
};

fn fixture() -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/ota.json");
    serde_json::from_str(&std::fs::read_to_string(&path).expect("ota fixture")).expect("json")
}

fn data_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../.upstream/zigbee-herdsman/test/data")
        .join(name)
}

fn hex(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(text, "{byte:02x}");
    }
    text
}

fn sha256(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

#[test]
fn parser_matches_pinned_node_oracle() {
    let fixture = fixture();
    for entry in fixture["fixtures"].as_array().expect("fixtures") {
        let name = entry["name"].as_str().expect("name");
        let bytes = std::fs::read(data_path(name)).expect("fixture file");
        let image = parse_ota_firmware(OtaFirmware::from_bytes(bytes, None).unwrap())
            .unwrap_or_else(|error| panic!("{name}: {error}"));
        let header = &entry["header"];
        assert_eq!(
            image.header.manufacturer_code as u64,
            header["manufacturerCode"].as_u64().unwrap(),
            "{name}"
        );
        assert_eq!(
            image.header.image_type as u64,
            header["imageType"].as_u64().unwrap(),
            "{name}"
        );
        assert_eq!(
            image.header.file_version,
            header["fileVersion"].as_u64().unwrap() as u32,
            "{name}"
        );
        assert_eq!(
            image.header.total_image_size,
            header["totalImageSize"].as_u64().unwrap() as u32,
            "{name}"
        );
        assert_eq!(
            image.header.ota_header_length,
            header["otaHeaderLength"].as_u64().unwrap() as u16,
            "{name}"
        );
        assert_eq!(
            image.header.ota_header_field_control,
            header["otaHeaderFieldControl"].as_u64().unwrap() as u16,
            "{name}"
        );
        assert_eq!(
            image.header.zigbee_stack_version,
            header["zigbeeStackVersion"].as_u64().unwrap() as u16,
            "{name}"
        );
        assert_eq!(
            image.header.ota_header_string,
            header["otaHeaderString"]
                .as_str()
                .unwrap()
                .trim_end_matches('\0'),
            "{name}"
        );
        assert_eq!(
            image.header.total_image_size as u64,
            entry["rawLength"].as_u64().unwrap(),
            "{name}"
        );

        let expected = entry["elements"].as_array().expect("elements");
        assert_eq!(image.elements.len(), expected.len(), "{name}");
        for (element, expected) in image.elements.iter().zip(expected) {
            assert_eq!(
                element.tag_id as u64,
                expected["tagId"].as_u64().unwrap(),
                "{name}"
            );
            assert_eq!(
                element.length as u64,
                expected["length"].as_u64().unwrap(),
                "{name}"
            );
            let data = image
                .read_block(element.data_offset, element.length)
                .unwrap();
            assert_eq!(
                sha256(&data),
                expected["dataSha256"].as_str().unwrap(),
                "{name} element hash"
            );
        }
    }
}

#[test]
fn block_payloads_match_pinned_node_oracle() {
    let fixture = fixture();
    let name = "zbminir2_v1.0.8.ota";
    let bytes = std::fs::read(data_path(name)).unwrap();
    let image = parse_ota_firmware(OtaFirmware::from_bytes(bytes, None).unwrap()).unwrap();

    for case in fixture["blocks"].as_array().expect("blocks") {
        let case_name = case["name"].as_str().unwrap();
        let manufacturer_code =
            case.get("manufacturerCode")
                .and_then(Value::as_u64)
                .unwrap_or(image.header.manufacturer_code as u64) as u16;
        let image_type = case
            .get("imageType")
            .and_then(Value::as_u64)
            .unwrap_or(image.header.image_type as u64) as u16;
        let file_version = case
            .get("fileVersion")
            .and_then(Value::as_u64)
            .unwrap_or(image.header.file_version as u64) as u32;
        let file_offset = case["fileOffset"].as_u64().unwrap() as u32;
        let maximum_data_size = case["maximumDataSize"].as_u64().unwrap() as u8;
        let base_size = case.get("baseSize").and_then(Value::as_u64).unwrap_or(50);
        let page_size = case.get("pageSize").and_then(Value::as_u64).unwrap_or(0);
        let request = serde_json::json!({
            "manufacturerCode": manufacturer_code,
            "imageType": image_type,
            "fileVersion": file_version,
            "fileOffset": file_offset,
            "maximumDataSize": maximum_data_size,
        });
        let expected = case["responses"].as_array().expect("responses");
        assert!(!expected.is_empty(), "{case_name}");
        for response in expected {
            let expected_offset = response["fileOffset"].as_u64().unwrap() as u32;
            let page_offset = expected_offset.saturating_sub(file_offset) as u64;
            let payload =
                build_image_block_payload(&image, &request, page_offset, page_size, base_size)
                    .unwrap_or_else(|error| {
                        panic!("{case_name} page_offset {page_offset}: {error}")
                    });
            assert_eq!(
                payload.status as u64,
                response["status"].as_u64().unwrap(),
                "{case_name}"
            );
            assert_eq!(
                payload.manufacturer_code as u64,
                response["manufacturerCode"].as_u64().unwrap(),
                "{case_name}"
            );
            assert_eq!(
                payload.image_type as u64,
                response["imageType"].as_u64().unwrap(),
                "{case_name}"
            );
            assert_eq!(
                payload.file_version as u64,
                response["fileVersion"].as_u64().unwrap(),
                "{case_name}"
            );
            assert_eq!(
                payload.file_offset as u64,
                response["fileOffset"].as_u64().unwrap(),
                "{case_name}"
            );
            assert_eq!(
                payload.data_size as u64,
                response["dataSize"].as_u64().unwrap(),
                "{case_name}"
            );
            assert_eq!(
                hex(&payload.data),
                response["dataHex"].as_str().unwrap(),
                "{case_name}"
            );
        }
    }
}

#[test]
fn matching_and_availability_match_pinned_node_oracle() {
    let fixture = fixture();
    for case in fixture["matching"].as_array().expect("matching") {
        let case_name = case["name"].as_str().unwrap();
        let images = parse_ota_index(&case["index"]).unwrap();
        let current = OtaCurrentImage::from_payload(&case["current"]).unwrap();
        let extra = OtaExtraMetas::from_json(case.get("extraMetas").unwrap_or(&Value::Null));
        let selected = find_matching_image(
            &images,
            &current,
            &extra,
            case.get("modelID").and_then(Value::as_str),
            case.get("manufacturerName").and_then(Value::as_str),
        );
        let downgrade = case
            .get("downgrade")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let available = image_available(selected, &current, downgrade);
        let expected = &case["expected"];
        assert_eq!(
            available,
            expected["available"].as_bool().unwrap(),
            "{case_name} availability"
        );
        match expected.get("availableMeta").and_then(Value::as_object) {
            Some(meta) => {
                let selected =
                    selected.unwrap_or_else(|| panic!("{case_name}: expected a matching image"));
                assert_eq!(
                    selected.url,
                    meta["url"].as_str().unwrap(),
                    "{case_name} url"
                );
                assert_eq!(
                    selected.file_version,
                    meta["fileVersion"].as_u64().unwrap() as u32,
                    "{case_name} version"
                );
            }
            None => assert!(selected.is_none(), "{case_name}: expected no match"),
        }
    }
}
