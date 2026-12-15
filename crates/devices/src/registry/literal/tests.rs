use super::*;

fn index(source: &str) -> String {
    index_json(source).unwrap()
}

fn reason(source: &str) -> String {
    index_json(source).unwrap_err().reason
}

#[test]
fn index_fields_are_read_and_the_rest_skipped() {
    let script = r#"
        // a comment with device(#{ model: "no" })
        /* nested /* block */ comment */
        import "local";
        fn helper(device) { device.model }
        const NAME = "x";
        device(#{
            zigbee_model: ["A", "Bé\x41\"\n"],
            model: "M",
            vendor: NAME,
            description: `multi ${ helper(#{ a: "}" }) } line`,
            fingerprint: [#{ model_id: "A", manufacturer_name: "_TZ", priority: -1,
                             endpoints: [#{ id: 1, profile_id: 0x0104, input_clusters: [0, 1_000] }] }],
            from_zigbee: [#{ cluster: "genOnOff", types: ["attributeReport"],
                             convert: |msg, meta| if msg.data.x > 1.5 { #{ state: "ON" } } else { () } }],
            exposes: |device, options| [e::numeric("x", access::STATE)],
            white_label: [
                #{ vendor: NAME, model: "W1" },
                #{ model: "W2", fingerprint: [#{ model_id: "A", manufacturer_name: "_W" }], },
            ],
            "ota": true,
        });
    "#;
    assert_eq!(
        index(script),
        r#"[{"zigbee_model":["A","BéA\"\u000a"],"model":"M","fingerprint":[{"model_id":"A","manufacturer_name":"_TZ","priority":-1,"endpoints":[{"id":1,"profile_id":260,"input_clusters":[0,1000]}]}],"white_label":[{},{"fingerprint":[{"model_id":"A","manufacturer_name":"_W"}]}]}]"#
    );
}

#[test]
fn every_top_level_call_is_indexed() {
    let script =
        r#"device(#{ model: "A", fn_like: |a, b| a + b }); device(#{ model: "B", }); let x = 1;"#;
    assert_eq!(index(script), r#"[{"model":"A"},{"model":"B"}]"#);
    assert_eq!(index("fn f() {} // nothing"), "[]");
    // not the device function
    assert_eq!(
        index(r#"zcl::if_device(#{}); x.device(1); m::device(2);"#),
        "[]"
    );
}

#[test]
fn computed_index_fields_are_not_literal() {
    let not_literal = "is not a literal";
    assert!(reason(r#"device(#{ model: NAME });"#).contains(not_literal));
    assert!(reason(r#"device(#{ fingerprint: [f("A")] });"#).contains(not_literal));
    assert!(reason(r#"device(#{ zigbee_model: ["A"] + more });"#).contains("after a literal"));
    assert!(reason(r#"device(#{ fingerprint: [].map(|m| m) });"#).contains("after a literal"));
    assert!(reason(r#"device(#{ white_label: labels() });"#).contains("white_label"));
    assert!(reason(r#"device(#{ white_label: [wl("A")] });"#).contains("white label"));
    assert!(reason(r#"device(#{ model: `M` });"#).contains(not_literal));
    assert!(
        reason(
            r#"device(#{ model: "a\
        b" });"#
        )
        .contains("escape")
    );
    assert!(reason(r#"device(defs);"#).contains("map literal"));
    assert!(reason(r#"device(#{ model: "A" }, 1);"#).contains("argument"));
    assert!(reason(r#"fn f() { device(#{ model: "A" }) }"#).contains("inside"));
    assert!(reason(r#"for m in ["A"] { device(#{ model: m }) }"#).contains("inside"));
    assert!(reason(r#"device(#{ model: "A" "#).contains("unbalanced"));
}

#[test]
fn strings_and_comments_hide_brackets() {
    let script = "let a = \"}{\"; let b = '}'; let c = #\"}\"\"#; let d = `${ \"`\" }`; // }\n\
                  device(#{ model: \"M\" });";
    assert_eq!(index(script), r#"[{"model":"M"}]"#);
}

#[test]
fn numbers_and_lines() {
    let script =
        "device(#{ fingerprint: [#{ app_version: 0b101, priority: -0x10, x: 1.5e2, y: 2.0 }] });";
    assert_eq!(
        index(script),
        r#"[{"fingerprint":[{"app_version":5,"priority":-16,"x":150.0,"y":2.0}]}]"#
    );
    let source = "\n\ndevice(#{ model: m });";
    let err = index_json(source).unwrap_err();
    assert_eq!(err.line(source), 3);
}

/// The bundled index's Rust (`build.rs`) of a script's text, or why it fails the build.
fn rust(source: &str) -> std::result::Result<Vec<rust::Entry>, String> {
    rust::entries(&definitions(source).unwrap(), 7)
}

#[test]
fn definitions_are_written_as_static_index_entries() {
    let script = r#"
        device(#{ model: "M", zigbee_model: ["Ab"], white_label: [#{ model: "W" },
            #{ model: "V", fingerprint: [#{ manufacturer_name: "_V" }] }] });
        device(#{ model: "N", fingerprint: [
            #{ model_id: "TS0601", manufacturer_name: "_TZE", type: "EndDevice", priority: -1,
               ieee_addr: "^0x00000000005.....$", sw_build_id: "1.0", manufacturer_id: 4447,
               endpoints: [#{ id: 1, profile_id: 0x0104, input_clusters: [0, 6] }] },
            #{ manufacturer_name: "_X" }] });
    "#;
    let entries = rust(script).unwrap();
    assert_eq!(
        entries[0].code,
        "IndexEntry{script:ScriptRef::Bundled(7),source:Source::Native,position:0,model:B(\"M\"),\
         zigbee_model:B(&[B(\"Ab\")]),fingerprint:B(&[]),white_label:B(&[B(&[]),\
         B(&[F{manufacturer_name:Some(B(\"_V\")),..F::EMPTY}])])}"
    );
    assert_eq!(
        entries[1].code,
        "IndexEntry{script:ScriptRef::Bundled(7),source:Source::Native,position:1,model:B(\"N\"),\
         zigbee_model:B(&[]),fingerprint:B(&[F{model_id:Some(B(\"TS0601\")),\
         manufacturer_name:Some(B(\"_TZE\")),device_type:Some(DeviceType::EndDevice),priority:-1,\
         ieee_addr:Some(IeeePattern::from_static(\"^0x00000000005.....$\")),\
         software_build_id:Some(B(\"1.0\")),manufacturer_id:Some(4447),\
         endpoints:Some(B(&[E{id:Some(1),profile_id:Some(260),input_clusters:Some(B(&[0, 6])),\
         ..E::EMPTY}])),..F::EMPTY},F{manufacturer_name:Some(B(\"_X\")),..F::EMPTY}]),\
         white_label:B(&[])}"
    );
    // the model index: zigbee models and fingerprints' modelIDs, lower case, "null" without one
    assert_eq!(entries[0].models, ["ab"]);
    assert_eq!(entries[1].models, ["ts0601", "null"]);
}

#[test]
fn fields_herdsman_has_not_fail_the_build() {
    let fails = |script: &str| rust(script).unwrap_err();
    assert!(fails(r#"device(#{ zigbee_model: ["A"] })"#).contains("model is missing"));
    assert!(fails(r#"device(#{ model: 1 })"#).contains("not a string"));
    let fingerprint = |f: &str| {
        fails(&format!(
            "device(#{{ model: \"M\", fingerprint: [#{{ {f} }}] }})"
        ))
    };
    assert!(fingerprint(r#"modelID: "A""#).contains("no field 'modelID'"));
    assert!(fingerprint(r#"model_id: "A", model_id: "B""#).contains("twice"));
    assert!(fingerprint("manufacturer_id: 65536").contains("out of range"));
    assert!(fingerprint("app_version: -1").contains("out of range"));
    assert!(fingerprint("app_version: 1.0").contains("not an integer"));
    assert!(fingerprint(r#"type: "end device""#).contains("not a device type"));
    assert!(fingerprint("endpoints: [#{ cluster: 6 }]").contains("no field 'cluster'"));
    assert!(fingerprint("endpoints: [#{ input_clusters: [70000] }]").contains("cluster ID"));
}
