#!/usr/bin/env node
// Per-case mapping of the upstream extension suites
// (`.upstream/zigbee2mqtt/test/extensions/*`) onto the Rust port.
//
// Input: the vitest JSON report produced by
//   node node_modules/vitest/vitest.mjs run --config ./test/vitest.config.mts \
//     --testTimeout=60000 --reporter=json --outputFile=/tmp/opencode/upstream_ext.json \
//     test/extensions
//
// Output: `docs/evidence/extension-test-cases.md` (one line per upstream case).
//
// Coverage classes:
//   asserted     - a named Rust test asserts the same observable behaviour
//   slice        - a broader Rust test covers part of the behaviour
//   code         - ported and reachable, no dedicated Rust assertion yet
//   converter-db - depends on zigbee-herdsman-converters definitions (R1 Q4)
//   adapter      - needs a live coordinator/adapter (HIL pending)
//   static       - frontend static assets deferred to OpenWrt packaging
//   omitted      - approved OMITTED (AGENTS §5 Q5)
//
// Usage:
//   node tools/oracle/map-extension-cases.mjs /tmp/opencode/upstream_ext.json \
//     docs/evidence/extension-test-cases.md

import fs from "node:fs";

const reportPath = process.argv[2];
const outPath = process.argv[3] ?? "docs/evidence/extension-test-cases.md";
if (!reportPath) {
    console.error("usage: map-extension-cases.mjs <vitest-json> [out.md]");
    process.exit(1);
}

const A = "asserted";
const S = "slice";
const C = "code";
const CDB = "converter-db";
const AD = "adapter";
const ST = "static";
const OM = "omitted";

const range = (from, to) => Array.from({ length: to - from + 1 }, (_, i) => from + i);
const entries = (indices, entry) => indices.map((i) => [i, entry]);

const CASES = {
    "availability.test.ts": {
        rust: "crates/z2m-rs/tests/availability.rs",
        default: [C, "timer/ping path ported, no dedicated assertion"],
        map: {
            1: [A, "publishes_offline_then_online_after_last_seen"],
            2: [AD, "startup ping needs a live coordinator"],
            3: [AD, "startup ping needs a live coordinator"],
            4: [A, "passive_device_publishes_offline_after_timeout_and_online_on_last_seen (paused clock)"],
            5: [A, "availability_disabled_via_device_option"],
            6: [S, "passive timeout path; the 25h default differs only by the timeout value"],
            7: [AD, "ping timer reset needs a live device"],
            8: [AD, "ping retry needs a live device"],
            9: [AD, "ping timer reset needs a live device"],
            10: [A, "publishes_offline_then_online_after_last_seen"],
            11: [A, "device_timeout_option_controls_the_timer"],
            12: [AD, "ping suppression needs a live device"],
            13: [C, "get_timeout reads availability.{active,passive}.timeout"],
            14: [AD, "ping queue removal on leave"],
            15: [AD, "ping queue removal on remove"],
            16: [C, "start() returns early when availability is disabled"],
            17: [C, "is_availability_enabled_for_entity per-device override"],
            18: [AD, "retrieveState pings through the adapter"],
            19: [A, "rename_publishes_empty_retained_availability"],
            20: [A, "passive_device_publishes_offline_after_timeout_and_online_on_last_seen"],
            21: [C, "group availability fan-out in publish_availability"],
            22: [C, "ping queue cleared on stop"],
            23: [C, "single-run ping queue drain"],
            24: [C, "instance restart guard"],
            25: [C, "jitter via utils::random_f64 in reset_timer"],
            26: [C, "backoff reset on ping success"],
            27: [C, "backoff growth on failures"],
            28: [C, "backoff cleared on last seen"],
            29: [C, "pause_on_backoff_gt handling"],
            30: [C, "MAX_TIMEOUT clamp"],
            31: [C, "backoff disabled via device option"],
        },
    },
    "bind.test.ts": {
        rust: "crates/z2m-rs/tests/bind.rs",
        default: [AD, "bind/reporting goes through a live coordinator"],
        map: {
            2: [A, "invalid_payload_errors"],
            7: [A, "bind_without_supported_clusters_reports_nothing_to_bind"],
            ...Object.fromEntries(
                entries([21, 22, 23, 24], [S, "binds_clear_validates_payload_and_target (target errors)"]),
            ),
            28: [A, "binds_clear_validates_payload_and_target"],
            29: [A, "binds_clear_validates_payload_and_target"],
            30: [A, "binds_clear_validates_payload_and_target"],
            31: [A, "binds_clear_validates_payload_and_target"],
        },
    },
    "bridge.test.ts": {
        rust: "crates/z2m-rs/tests/bridge.rs",
        default: [C, "request handler ported, no dedicated assertion"],
        map: {
            1: [A, "start_publishes_bridge_topics"],
            2: [A, "start_publishes_bridge_topics"],
            3: [A, "start_publishes_bridge_topics"],
            7: [A, "start_publishes_bridge_topics"],
            18: [S, "invalid payload rejected before reaching the adapter"],
            29: [S, "device removal by string id"],
            30: [S, "device removal by object id"],
            19: [AD, "permit-join info republish after a coordinator call"],
            20: [AD, "permit-join info republish while stopping"],
            4: [A, "logging_publishes_to_mqtt_with_dedupe_and_connection_guard"],
            92: [A, "backup_without_adapter_returns_an_error"],
            93: [A, "restart_request_triggers_the_restart_callback"],
            94: [A, "options_apply_homeassistant_and_log_levels"],
            96: [A, "options_apply_homeassistant_and_log_levels"],
            97: [A, "options_apply_homeassistant_and_log_levels"],
            6: [A, "logging_publishes_to_mqtt_with_dedupe_and_connection_guard (connection guard)"],
            23: [C, "transaction echo in responses"],
            24: [C, "error responses carry the transaction"],
            25: [C, "format errors in responses"],
            26: [C, "coverage helper"],
            27: [A, "health_check_and_invalid_options"],
            28: [AD, "coordinator check needs a live adapter"],
            30: [A, "force_remove_device_blocks_and_keeps_configuration"],
            31: [A, "force_remove_device_without_adapter"],
            32: [A, "force_remove_device_blocks_and_keeps_configuration"],
            33: [A, "force_remove_device_blocks_and_keeps_configuration"],
            35: [A, "force_remove_group_removes_settings"],
            36: [A, "force_remove_group_removes_settings"],
            38: [A, "force_remove_device_blocks_and_keeps_configuration"],
            41: [A, "rename_trims_validates_and_reports_errors"],
            42: [A, "rename_trims_validates_and_reports_errors"],
            44: [A, "rename_trims_validates_and_reports_errors"],
            45: [A, "rename_trims_validates_and_reports_errors"],
            48: [A, "rename_trims_validates_and_reports_errors"],
            51: [A, "interview_request_validates_payload_and_entity"],
            52: [A, "interview_request_validates_payload_and_entity"],
            53: [A, "interview_request_validates_payload_and_entity"],
            54: [A, "interview_request_validates_payload_and_entity"],
            59: [A, "device_and_group_options_apply_and_warn"],
            60: [A, "options_blocklist_and_device_option_variants (base64 icon)"],
            61: [A, "options_blocklist_and_device_option_variants (base64 icon)"],
            62: [A, "options_blocklist_and_device_option_variants (qos: null)"],
            63: [A, "options_blocklist_and_device_option_variants (disabled)"],
            66: [A, "device_and_group_options_apply_and_warn"],
            67: [A, "device_and_group_options_apply_and_warn"],
            82: [A, "reporting_configure_and_read_error_paths"],
            83: [A, "reporting_configure_and_read_error_paths"],
            84: [A, "reporting_configure_and_read_error_paths"],
            88: [A, "reporting_configure_and_read_error_paths"],
            89: [A, "reporting_configure_and_read_error_paths"],
            90: [A, "reporting_configure_and_read_error_paths"],
            8: [A, "device_joined_publishes_event_and_enables_rename_last"],
            10: [A, "zigbee_events_publish_bridge_events_and_devices"],
            11: [A, "zigbee_events_publish_bridge_events_and_devices"],
            12: [A, "zigbee_events_publish_bridge_events_and_devices"],
            13: [A, "zigbee_events_publish_bridge_events_and_devices"],
            14: [A, "zigbee_events_publish_bridge_events_and_devices"],
            9: [A, "device_joined_publishes_event_and_enables_rename_last"],
            37: [A, "options_blocklist_and_device_option_variants"],
            40: [A, "group_add_and_rename_device"],
            43: [A, "group_add_and_rename_device"],
            46: [A, "device_joined_publishes_event_and_enables_rename_last"],
            68: [A, "group_add_and_rename_device"],
            99: [A, "options_apply_arrays_null_and_report_restart_required"],
            100: [A, "options_apply_arrays_null_and_report_restart_required"],
            102: [A, "options_apply_arrays_null_and_report_restart_required"],
            103: [S, "consecutive options requests in the same test"],
            105: [A, "definitions_include_custom_clusters"],
            106: [A, "definitions_include_custom_clusters"],
            ...Object.fromEntries(
                entries([56, 57, 58, 72, 73, 76, 77, 78, 79, 107, 108, 109, 110], [
                    OM,
                    "approved OMITTED handler (AGENTS §5 Q5)",
                ]),
            ),
            ...Object.fromEntries(
                entries([91], [AD, "backup archive touches the coordinator"]),
            ),
            ...Object.fromEntries(
                entries([49, 50, 55, 74, 75], [
                    AD,
                    "interview/install code talks to the coordinator",
                ]),
            ),
            ...Object.fromEntries(
                entries(range(15, 22), [AD, "permit join talks to the coordinator"]),
            ),
            ...Object.fromEntries(
                entries([80, 81, 85, 86, 87], [AD, "reporting configuration goes through the adapter"]),
            ),
        },
    },
    "configure.test.ts": {
        rust: "crates/z2m-rs/tests/configure.rs",
        default: [C, "startup/interview scheduling ported, adapter-backed"],
        map: {
            10: [A, "configure request success path"],
            11: [A, "unknown device response"],
            13: [A, "non-configurable device response"],
            14: [S, "invalid payload response"],
            4: [C, "disabled device guard"],
        },
    },
    "externalConverters.test.ts": {
        rust: null,
        default: [OM, "external JavaScript evaluation is forbidden (AGENTS §5 Q5)"],
    },
    "externalExtensions.test.ts": {
        rust: null,
        default: [OM, "external JavaScript evaluation is forbidden (AGENTS §5 Q5)"],
    },
    "frontend.test.ts": {
        rust: "crates/z2m-rs/tests/frontend.rs",
        default: [C, "frontend behaviour ported, no dedicated assertion"],
        map: {
            1: [A, "start/stop with defaults (TCP listener)"],
            2: [A, "start/stop without host"],
            3: [A, "unix_socket_frontend_serves_websocket"],
            4: [A, "tls_frontend_serves_websocket"],
            5: [C, "missing TLS config falls back to plain HTTP (build_tls_acceptor)"],
            6: [C, "missing TLS file logs and falls back (build_tls_acceptor)"],
            7: [A, "replay_retained_and_receive_messages"],
            8: [C, "generic serve() handles request/upgrade callbacks"],
            9: [ST, "device icon serving deferred to OpenWrt packaging"],
            10: [ST, "static assets deferred to OpenWrt packaging"],
            11: [A, "auth_token_is_enforced"],
            12: [ST, "static assets deferred to OpenWrt packaging"],
            13: [ST, "static assets deferred to OpenWrt packaging"],
            14: [ST, "static assets deferred to OpenWrt packaging"],
            15: [C, "settings/extension mismatch guard in start()"],
            16: [A, "disables serving when disable_ui_serving is set"],
        },
    },
    "groups.test.ts": {
        rust: "crates/z2m-rs/tests/groups.rs",
        default: [C, "group state derivation ported, converter/endpoint dependent"],
        map: {
            1: [A, "optimistic state fan-out"],
            2: [A, "identical optimistic states are deduped"],
            3: [A, "optimistic state fan-out"],
            10: [A, "optimistic state fan-out"],
            23: [AD, "add to group goes through the coordinator"],
            35: [A, "unknown group response"],
            36: [A, "unknown device response"],
            37: [C, "unknown endpoint response"],
            38: [A, "invalid payload response"],
            39: [S, "invalid payload for add/remove"],
            40: [A, "member_state_filtering_uses_member_exposes"],
        },
    },
    "health.test.ts": {
        rust: "crates/z2m-rs/tests/health.rs",
        default: [C, "device health bookkeeping ported"],
        map: {
            1: [A, "publishes_bridge_health_payload"],
            2: [A, "publishes_bridge_health_payload (interval)"],
            5: [A, "reset_on_check_clears_stats"],
            3: [C, "init device health from leave"],
            4: [C, "init device health from network address change"],
        },
    },
    "homeassistant.test.ts": {
        rust: "crates/z2m-rs/tests/homeassistant.rs",
        default: [C, "discovery mapping ported, no dedicated per-device assertion"],
        map: {
            1: [A, "discovery_types_are_unique_and_templates_guarded"],
            2: [A, "discovery_types_are_unique_and_templates_guarded"],
            3: [S, "number entity SET guard"],
            4: [S, "presence check (not truthiness) in state_value_template"],
            5: [A, "configuration_switches_are_config_entities"],
            6: [A, "configuration_switches_are_config_entities"],
            7: [A, "applies_expose_metadata_and_null_name"],
            8: [A, "applies_expose_metadata_and_null_name"],
            9: [S, "discovers_numeric_binary_enum_and_switch_entities"],
            ...Object.fromEntries(
                entries(range(10, 35), [
                    A,
                    "extension::homeassistant::action_value_tests::parses_action_names_like_upstream",
                ]),
            ),
            36: [S, "discovery dedupe by topic+payload"],
            37: [A, "precision_options_do_not_change_discovery_payloads"],
            38: [A, "applies_device_option_overrides_and_null_filtering"],
            39: [A, "applies_device_option_overrides_and_null_filtering"],
            40: [A, "applies_device_option_overrides_and_null_filtering"],
            41: [A, "device_option_homeassistant_false_disables_discovery"],
            42: [A, "applies_device_option_overrides_and_null_filtering (temperature: null)"],
            43: [S, "fan discovery mapping (generic)"],
            44: [A, "discovers_endpoint_entities_with_suffixed_topics (fan_f1)"],
            46: [S, "siren mapping from the warning composite"],
            51: [CDB, "Bosch BTH-RA compatibility mapping lives in the converter DB"],
            54: [S, "user configuration applied after converter mapping"],
            55: [C, "overrideHaDiscoveryPayload errors are caught and logged"],
            56: [C, "overrideHaDiscoveryPayload receives entity options"],
            57: [CDB, "Bosch BTH-RM230Z exposes live in the converter DB"],
            63: [S, "endpoint cover discovery (cover_left) is asserted"],
            68: [C, "homeassistant.discovery_topic is honoured by discovery_topic_for"],
            71: [A, "starting_without_cache_state_warns"],
            69: [A, "start_rejects_attribute_output_and_conflicting_discovery_topic"],
            70: [A, "start_rejects_attribute_output_and_conflicting_discovery_topic"],
            73: [A, "adjust_message_copies_hue_and_saturation"],
            74: [S, "adjust_message copies only when all properties exist"],
            75: [S, "adjust_message copies only when color exists"],
            79: [A, "entity_options_changed_republishes_discovery"],
            80: [A, "status_online_republishes_bridge_state_and_cached_states"],
            81: [S, "status republish uses the configured status_topic"],
            83: [A, "status_offline_or_other_topics_do_not_republish"],
            84: [A, "status_offline_or_other_topics_do_not_republish"],
            85: [A, "availability_entries_cover_bridge_and_entity_topics"],
            86: [A, "clears_discovery_on_entity_removed"],
            87: [S, "group removal resolves by ID"],
            90: [A, "keeps_discovery_topics_when_rename_is_not_a_homeassistant_rename"],
            88: [A, "homeassistant_rename_clears_and_republishes_discovery"],
            89: [A, "group_rename_clears_and_republishes_discovery"],
            92: [A, "action_publishes_device_trigger_and_republication"],
            93: [A, "action_publishes_device_trigger_and_republication"],
            94: [S, "action republish on advanced.output=json"],
            95: [S, "action republish on advanced.output=json"],
            97: [A, "experimental_event_entities_prepare_wildcard_action_types"],
            98: [A, "endpoint_state_publish_is_split_per_endpoint_topic"],
            99: [A, "light_type_select_is_not_republished_as_endpoint_state"],
            100: [A, "group_state_publish_does_not_republish_endpoint_states"],
            101: [A, "clears_outdated_discovery_config_from_retained_messages"],
            91: [A, "discovers_ota_update_entity_when_definition_has_ota"],
            102: [A, "group_members_changed_rediscovers_the_group"],
            109: [C, "bridge entities are published once (dedupe)"],
            110: [A, "bridge discovery assertions in discovers_numeric_binary_enum_and_switch_entities"],
            111: [A, "exposes_changed_clears_removed_and_rediscovers_returning_entities"],
            112: [A, "exposes_changed_clears_removed_and_rediscovers_returning_entities"],
            113: [A, "exposes_changed_clears_removed_and_rediscovers_returning_entities"],
            105: [A, "discovers_last_seen_when_continuous_format_is_enabled"],
            106: [A, "configuration_url_points_at_the_frontend"],
            107: [A, "configuration_url_points_at_the_frontend"],
            108: [A, "scenes_are_discovered_and_rediscovered_on_change"],
            114: [A, "legacy_action_sensor_discovers_and_clears_action"],
            115: [C, "settings/extension mismatch guard"],
        },
    },
    "networkMap.test.ts": {
        rust: "crates/z2m-rs/tests/network_map.rs",
        default: [C, "network map rendering ported"],
        map: {
            1: [A, "raw network map output"],
            2: [A, "graphviz network map output"],
            3: [A, "plantuml network map output"],
            4: [A, "unsupported type error"],
            5: [C, "disabled devices filtered out"],
            6: [AD, "retry needs a live adapter"],
        },
    },
    "onEvent.test.ts": {
        rust: "crates/z2m-rs/tests/on_event.rs",
        default: [S, "start/stop and device event dispatch"],
        map: {
            1: [A, "start and stop"],
            2: [S, "device event dispatch"],
            3: [S, "startup is not blocked by a failing handler"],
        },
    },
    "otaUpdate.test.ts": {
        rust: null,
        default: [OM, "OTA is out of R1 (AGENTS §4)"],
    },
    "publish.test.ts": {
        rust: "crates/z2m-rs/tests/publish.rs",
        default: [CDB, "toZigbee converter behaviour from zigbee-herdsman-converters (R1 Q4)"],
        map: {
            25: [S, "group message fan-out through members"],
            28: [S, "group endpoint handling"],
            34: [S, "optimistic=false suppresses the optimistic publish"],
            35: [S, "filtered_optimistic suppresses the optimistic publish"],
            36: [S, "optimistic=false for groups"],
            ...Object.fromEntries(
                entries(range(37, 41), [S, "parse_message_variants (invalid topics)"]),
            ),
            42: [A, "set_and_get_dispatch_to_converters"],
            43: [S, "multi-endpoint get dispatch"],
            44: [S, "multi-endpoint cover get"],
            45: [A, "missing_endpoint_and_converter_are_logged"],
            46: [A, "unsupported_device_is_rejected (no definition)"],
            47: [C, "unknown property endpoint error"],
            ...Object.fromEntries(
                entries([48, 49, 50, 59, 60], [S, "parse_topic_resolves_entity_and_endpoint"]),
            ),
            ...Object.fromEntries(
                entries(range(51, 58), [S, "set topic parsing variants"]),
            ),
            61: [S, "invalid payload is rejected"],
            100: [A, "unsupported_device_is_rejected"],
            104: [A, "missing_endpoint_and_converter_are_logged"],
            110: [S, "unsupported_device_is_rejected (entity not found path)"],
        },
    },
    "receive.test.ts": {
        rust: "crates/z2m-rs/tests/receive.rs",
        default: [S, "receive pipeline covered by the behavioural tests"],
        map: {
            1: [A, "registered_converter_publishes_converted_payload"],
            2: [S, "endpoint-aware converter matching"],
            3: [S, "endpoint-aware converter matching"],
            4: [A, "tests/calibration.rs default_precision_is_applied"],
            6: [S, "legacy integration toggle"],
            7: [A, "debounce_publishes_once_with_debounce_reason_and_updates_cache"],
            9: [A, "last_seen_from_non_emitted_frame_is_throttled"],
            10: [A, "last_seen_from_non_emitted_frame_is_debounced"],
            11: [A, "last_seen_from_non_emitted_frame_publishes_immediately"],
            8: [S, "no-payload messages do not bypass the debounce"],
            12: [S, "debounce/retain via device options"],
            13: [A, "payload_conflict_uses_debounce_ignore"],
            14: [A, "debounce_merges_payloads_and_updates_the_state_cache"],
            17: [A, "tests/calibration.rs applies_calibration_offset_and_precision"],
            18: [S, "0 precision truncates"],
            19: [S, "precision via device options"],
            20: [S, "device_options precision override"],
            21: [CDB, "SP600 voltage correction lives in the converter DB"],
            22: [S, "single publish for duplicate conversions"],
            23: [S, "single publish for duplicate conversions"],
            24: [A, "tests/last_seen.rs last_seen_epoch_is_published_as_a_number"],
            25: [A, "tests/last_seen.rs last_seen_iso_8601_is_published_as_a_utc_string"],
            26: [A, "tests/last_seen.rs last_seen_iso_8601_local_is_published_with_an_offset"],
            29: [A, "definition_less_device_skips_message_and_publishes_last_seen"],
            30: [S, "command messages are ignored"],
            31: [A, "elapsed_is_added_from_the_second_message_onwards"],
            32: [A, "unsupported_cluster_publishes_last_seen_only"],
            33: [CDB, "SP600 per-version payloads live in the converter DB"],
            34: [C, "exposes_changed event on converter announce"],
        },
    },
};

const report = JSON.parse(fs.readFileSync(reportPath, "utf8"));

// Preserve curated classifications when regenerating: the checked-in map is
// refined as Rust tests land (a case moves from `code` to `asserted` with a
// test name), so a plain regeneration must not reset it. Delete a row to fall
// back to the class configured above.
const curated = new Map();
const curatedSummary = new Map();
const curatedPath = fs.existsSync(outPath) ? outPath : "docs/evidence/extension-test-cases.md";
if (fs.existsSync(curatedPath)) {
    const previous = fs.readFileSync(curatedPath, "utf8");
    let section = null;
    for (const line of previous.split("\n")) {
        const header = line.match(/^## (.+\.test\.ts)$/);
        if (header) {
            section = header[1];
            continue;
        }
        if (!section) continue;
        const row = line.match(/^\|\s*(\d+)\s*\|.*\|\s*`([a-z-]+)`\s*\|\s*(.*?)\s*\|$/);
        if (row) {
            curated.set(`${section}#${row[1]}`, { klass: row[2], evidence: row[3] });
        }
    }
    for (const line of previous.split("\n")) {
        const row = line.match(/^\|\s*([a-zA-Z]+\.test\.ts)\s*\|.*\|\s*(.*?)\s*\|$/);
        if (row && !row[1].startsWith("|---")) {
            curatedSummary.set(row[1], row[2]);
        }
    }
}

const ORDER = Object.keys(CASES);
const rows = [];
const summary = [];

for (const file of ORDER) {
    const config = CASES[file];
    const result = report.testResults.find((entry) => entry.name.endsWith(file));
    if (!result) {
        throw new Error(`missing ${file} in ${reportPath}`);
    }
    const counts = {};
    for (const [index, assertion] of result.assertionResults.entries()) {
        const oneBased = index + 1;
        const curatedRow = curated.get(`${file}#${oneBased}`);
        const resolved = curatedRow
            ? [curatedRow.klass, curatedRow.evidence]
            : config.map?.[oneBased] ?? config.default;
        const [klass, evidence] = resolved;
        counts[klass] = (counts[klass] ?? 0) + 1;
        rows.push({
            file,
            index: oneBased,
            title: assertion.title.replace(/\|/g, "\\|"),
            klass,
            evidence: evidence ?? "",
            rust: config.rust,
        });
    }
    summary.push({ file, total: result.assertionResults.length, counts, rust: config.rust });
}

const lines = [];
lines.push("# Extension per-case coverage (upstream test/extensions → Rust)");
lines.push("");
lines.push(
    "Generated by `tools/oracle/map-extension-cases.mjs` from the pinned vitest report.",
    "Regenerate after every upstream bump:",
);
lines.push("");
lines.push("```bash");
lines.push("cd .upstream/zigbee2mqtt");
lines.push(
    "node node_modules/vitest/vitest.mjs run --config ./test/vitest.config.mts \\",
);
lines.push("  --testTimeout=60000 --reporter=json --outputFile=/tmp/upstream_ext.json \\");
lines.push("  test/extensions");
lines.push("cd ../..");
lines.push(
    "node tools/oracle/map-extension-cases.mjs /tmp/upstream_ext.json docs/evidence/extension-test-cases.md",
);
lines.push("```");
lines.push("");
lines.push(
    "Existing classifications and evidence are preserved on regeneration: a case is",
    "reclassified only by editing its row (delete it to fall back to the defaults",
    "in `tools/oracle/map-extension-cases.mjs`). `tools/docs/check-parity-maps.mjs`",
    "recounts every class from these rows and fails when a summary row disagrees.",
);
lines.push("");
lines.push("Coverage classes:");
lines.push("");
lines.push("| Class | Meaning |");
lines.push("|---|---|");
lines.push("| `asserted` | a named Rust test asserts the same observable behaviour |");
lines.push("| `slice` | a broader Rust test covers part of the behaviour |");
lines.push("| `code` | ported and reachable, no dedicated Rust assertion yet |");
lines.push("| `converter-db` | depends on `zigbee-herdsman-converters` definitions, excluded from R1 (Q4) |");
lines.push("| `adapter` | needs a live coordinator/adapter, HIL pending |");
lines.push("| `static` | reserved for package-level asset checks that are not covered by a Rust test (currently empty: the Windfront/packaging tests in `crates/z2m-rs/tests/frontend.rs` cover them) |");
lines.push("| `omitted` | approved OMITTED (AGENTS §5 Q5) |");
lines.push("");
lines.push("## Summary");
lines.push("");
lines.push("| Upstream file | Cases | asserted | slice | code | converter-db | adapter | static | omitted | Rust tests |");
lines.push("|---|---:|---:|---:|---:|---:|---:|---:|---:|---|");
for (const entry of summary) {
    const cell = (klass) => entry.counts[klass] ?? 0;
    lines.push(
        `| ${entry.file} | ${entry.total} | ${cell(A)} | ${cell(S)} | ${cell(C)} | ${cell(CDB)} | ${cell(AD)} | ${cell(ST)} | ${cell(OM)} | ${curatedSummary.get(entry.file) ?? entry.rust ?? "—"} |`,
    );
}
lines.push("");

for (const file of ORDER) {
    const fileRows = rows.filter((row) => row.file === file);
    lines.push(`## ${file}`);
    lines.push("");
    lines.push("| # | Upstream case | Class | Evidence / reason |");
    lines.push("|---:|---|---|---|");
    for (const row of fileRows) {
        lines.push(`| ${row.index} | ${row.title} | \`${row.klass}\` | ${row.evidence} |`);
    }
    lines.push("");
}

fs.writeFileSync(outPath, lines.join("\n"));
const totals = rows.reduce((acc, row) => {
    acc[row.klass] = (acc[row.klass] ?? 0) + 1;
    return acc;
}, {});
console.log(`wrote ${outPath}: ${rows.length} cases`, totals);
