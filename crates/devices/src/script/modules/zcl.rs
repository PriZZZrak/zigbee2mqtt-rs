//! `zcl::*`: device actions (read / write / command / bind / report / save_attributes / ...).

use rhai::{Array, Dynamic, FuncRegistration, Map, Module};
use serde_json::Value as Json;

use crate::ClusterSide;
use crate::action::TimeEpoch;
use crate::extends::{MEASUREMENT_REPORTING, configure_for_reading, configure_for_reporting};
use crate::script::RhaiResult;
use crate::script::convert::endpoint_names;
use crate::script::convert::{
    attr_name, cast_all, err, flag, opt_endpoint, opt_u8, opt_u16, strict_bytes, to_json,
};
use crate::script::extend_fns::{access_value, reporting_config};
use crate::{
    Action, Answer, CommandKey, CommandPayload, DeviceField, Payload, ZclAction, ZclCommand,
    ZclOptions,
};
use protocol::zcl::{self, SendPolicy};

/// `zcl::command(cluster, command, payload)`: herdsman's `endpoint.command(..)`. The command is
/// a name or a numeric ID, of herdsman's cluster table or of a custom cluster of the device; the
/// payload is a map of the command's parameters (encoded like herdsman does when it is sent) or
/// the encoded bytes (clusters the table doesn't know, raw frames).
fn command_payload(
    command: &Dynamic,
    payload: &Dynamic,
) -> RhaiResult<(CommandKey, CommandPayload)> {
    let key = match command.as_int() {
        Ok(id) => CommandKey::Id(u8::try_from(id).map_err(|_| "command id out of range")?),
        Err(_) => CommandKey::Name(command.to_string()),
    };
    if payload.is_map() {
        let Json::Object(params) = to_json(payload) else {
            return err("payload must be a map of parameters or an array of bytes");
        };
        return Ok((key, CommandPayload::Params(params)));
    }
    let Some(array) = payload.read_lock::<Array>() else {
        return err("payload must be a map of parameters or an array of bytes");
    };
    Ok((key, CommandPayload::Bytes(strict_bytes(&array, "payload")?)))
}

/// herdsman's request options in the options map: `profile: 0xc001` (`{profileId}`),
/// `send_policy: "immediate"` (`{sendPolicy}`), `disable_recovery: true`
/// (`{disableRecovery}`), `src_endpoint: 110` (`{srcEndpoint}`), `manufacturer_code: ()`
/// (`{manufacturerCode: null}`: no manufacturer code, not even the cluster's). With none of them the action goes as it is.
fn with_options(action: ZclAction, opts: &Map) -> RhaiResult<Action> {
    let send_policy = match opts.get("send_policy") {
        None => None,
        Some(p) => Some(
            p.clone()
                .into_immutable_string()
                .map_err(|t| format!("send_policy must be a string, got {t}"))?
                .parse::<SendPolicy>()?,
        ),
    };
    let options = ZclOptions {
        profile: opt_u16(opts, "profile"),
        send_policy,
        disable_recovery: opts
            .get("disable_recovery")
            .and_then(|v| v.as_bool().ok())
            .unwrap_or(false),
        src_endpoint: opt_u8(opts, "src_endpoint"),
        // `manufacturer_code: ()` (herdsman's `null`); a missing key is no option
        no_manufacturer_code: opts.get("manufacturer_code").is_some_and(Dynamic::is_unit),
    };
    if options == ZclOptions::default() {
        return Ok(Action::Zcl(action));
    }
    Ok(Action::WithOptions {
        options,
        action: Box::new(action),
    })
}

pub(in crate::script) fn zcl_module() -> Module {
    let mut m = Module::new();
    super::read_then::register(&mut m);
    fn read(cluster: &str, attrs: Array, opts: &Map) -> RhaiResult<Action> {
        with_options(
            ZclAction::read(cluster, attrs.iter().map(attr_name))
                .endpoint(opt_endpoint(opts))
                .manufacturer(opt_u16(opts, "manufacturer_code")),
            opts,
        )
    }
    fn write(
        cluster: &str,
        attr: Dynamic,
        data_type: &str,
        value: Dynamic,
        opts: &Map,
    ) -> RhaiResult<Action> {
        let dt = zcl::data_type_from_name(data_type)
            .ok_or_else(|| format!("unknown data type '{data_type}'"))?;
        with_options(
            ZclAction::write(cluster, vec![(attr_name(&attr), Some(dt), to_json(&value))])
                .endpoint(opt_endpoint(opts))
                .manufacturer(opt_u16(opts, "manufacturer_code"))
                .disable_response(flag(opts, "disable_response", false))
                .disable_default_response(flag(opts, "disable_default_response", false)),
            opts,
        )
    }
    // `ep.write(cluster, {a: 1, b: 2})`: `[[name, value], ..]` in herdsman's order, each also
    // `[name, type, value]`; without a type the cluster's
    fn write_all(cluster: &str, attributes: Array, opts: &Map) -> RhaiResult<Action> {
        let attributes = attributes
            .into_iter()
            .map(|entry| {
                let entry = entry
                    .into_array()
                    .map_err(|_| "write: each attribute is [name, value] or [name, type, value]")?;
                match entry.as_slice() {
                    [name, value] => Ok((attr_name(name), None, to_json(value))),
                    [name, t, value] => {
                        let t = t.to_string();
                        let dt = zcl::data_type_from_name(&t)
                            .ok_or_else(|| format!("unknown data type '{t}'"))?;
                        Ok((attr_name(name), Some(dt), to_json(value)))
                    }
                    _ => {
                        Err("write: each attribute is [name, value] or [name, type, value]".into())
                    }
                }
            })
            .collect::<RhaiResult<Vec<_>>>()?;
        with_options(
            ZclAction::write(cluster, attributes)
                .endpoint(opt_endpoint(opts))
                .manufacturer(opt_u16(opts, "manufacturer_code"))
                .disable_response(flag(opts, "disable_response", false))
                .disable_default_response(flag(opts, "disable_default_response", false)),
            opts,
        )
    }
    fn command(cluster: &str, cmd: Dynamic, payload: Dynamic, opts: &Map) -> RhaiResult<Action> {
        let (command, payload) = command_payload(&cmd, &payload)?;
        with_options(
            ZclAction::Command(ZclCommand {
                endpoint: opt_endpoint(opts),
                manufacturer_code: opt_u16(opts, "manufacturer_code"),
                disable_response: flag(opts, "disable_response", false),
                disable_default_response: flag(opts, "disable_default_response", false),
                ..ZclCommand::with(cluster, command, payload)
            }),
            opts,
        )
    }
    // herdsman `endpoint.commandResponse(cluster, command, payload, opts, tsn)`: a command of
    // the cluster's `commandsResponse` (`tsn` in the options: the answered command's
    // `msg.tsn`), sent server to client with the cluster's manufacturer code, not waited for
    fn command_response(
        cluster: &str,
        cmd: Dynamic,
        payload: Dynamic,
        opts: &Map,
    ) -> RhaiResult<Action> {
        let (command, payload) = command_payload(&cmd, &payload)?;
        with_options(
            ZclAction::Response {
                endpoint: opt_endpoint(opts),
                cluster: cluster.into(),
                answer: Answer::Command {
                    command,
                    payload,
                    tsn: opt_u8(opts, "tsn"),
                },
            },
            opts,
        )
    }
    fn save_attributes(cluster: &str, data: &Dynamic, opts: &Map) -> RhaiResult<Action> {
        let Json::Object(data) = to_json(data) else {
            return err("save_attributes: data must be a map");
        };
        Ok(Action::Zcl(ZclAction::SaveAttributes {
            endpoint: opt_endpoint(opts),
            cluster: cluster.into(),
            data,
        }))
    }
    FuncRegistration::new("read")
        .set_into_module(&mut m, |c: &str, a: Array| read(c, a, &Map::new()));
    FuncRegistration::new("read")
        .set_into_module(&mut m, |c: &str, a: Array, o: Map| read(c, a, &o));
    FuncRegistration::new("write")
        .set_into_module(&mut m, |c: &str, a: Dynamic, t: &str, v: Dynamic| {
            write(c, a, t, v, &Map::new())
        });
    FuncRegistration::new("write").set_into_module(
        &mut m,
        |c: &str, a: Dynamic, t: &str, v: Dynamic, o: Map| write(c, a, t, v, &o),
    );
    FuncRegistration::new("write")
        .set_into_module(&mut m, |c: &str, a: Array| write_all(c, a, &Map::new()));
    FuncRegistration::new("write")
        .set_into_module(&mut m, |c: &str, a: Array, o: Map| write_all(c, a, &o));
    FuncRegistration::new("command").set_into_module(&mut m, |c: &str, cmd: Dynamic| {
        command(c, cmd, Dynamic::from_map(Map::new()), &Map::new())
    });
    FuncRegistration::new("command")
        .set_into_module(&mut m, |c: &str, cmd: Dynamic, p: Dynamic| {
            command(c, cmd, p, &Map::new())
        });
    FuncRegistration::new("command")
        .set_into_module(&mut m, |c: &str, cmd: Dynamic, p: Dynamic, o: Map| {
            command(c, cmd, p, &o)
        });
    FuncRegistration::new("command_response")
        .set_into_module(&mut m, |c: &str, cmd: Dynamic, p: Dynamic| {
            command_response(c, cmd, p, &Map::new())
        });
    FuncRegistration::new("command_response")
        .set_into_module(&mut m, |c: &str, cmd: Dynamic, p: Dynamic, o: Map| {
            command_response(c, cmd, p, &o)
        });
    // m.setupConfigureForReporting(cluster, attribute, {config, access, endpointNames}): bind +
    // report (+ read with GET) on the named endpoints, else on every endpoint with the cluster;
    // without a config or GET herdsman has no configure step: a step doing nothing
    FuncRegistration::new("setup_reporting").set_into_module(
        &mut m,
        |args: Map| -> RhaiResult<Action> {
            let text = |k: &str| {
                args.get(k)
                    .map(ToString::to_string)
                    .ok_or(format!("setup_reporting: missing '{k}'"))
            };
            let (cluster, attribute) = (text("cluster")?, text("attribute")?);
            let config = match args.get("config") {
                Some(c) if c.is_map() => Some(reporting_config(Some(c), MEASUREMENT_REPORTING)?),
                _ => None,
            };
            let access = access_value(args.get("access"), 0)?;
            Ok(configure_for_reporting(
                &cluster,
                &attribute,
                config,
                access,
                endpoint_names(&args).as_deref(),
            )
            .unwrap_or(Action::ForEachEndpoint {
                endpoints: crate::EndpointSelector::Ids(vec![]),
                actions: vec![],
            }))
        },
    );
    // m.setupConfigureForReading(cluster, attributes, endpointNames, {manufacturerCode}): a read
    // on the named endpoints, else on every endpoint with the input cluster
    fn setup_reading(cluster: &str, attributes: Array, opts: &Map) -> Action {
        let names: Vec<String> = attributes.iter().map(attr_name).collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        configure_for_reading(
            cluster,
            &names,
            endpoint_names(opts).as_deref(),
            opt_u16(opts, "manufacturer_code"),
        )
    }
    FuncRegistration::new("setup_reading")
        .set_into_module(&mut m, |cluster: &str, attributes: Array| {
            setup_reading(cluster, attributes, &Map::new())
        });
    FuncRegistration::new("setup_reading")
        .set_into_module(&mut m, |cluster: &str, attributes: Array, opts: Map| {
            setup_reading(cluster, attributes, &opts)
        });
    // `for (const id of ids) { const ep = device.getEndpoint(id); if (ep) { ...actions } }`
    FuncRegistration::new("for_endpoints").set_into_module(
        &mut m,
        |ids: Array, actions: Array| -> RhaiResult<Action> {
            let ids = ids
                .iter()
                .map(|i| {
                    i.as_int()
                        .ok()
                        .and_then(|i| u8::try_from(i).ok())
                        .ok_or("for_endpoints: endpoint IDs must be numbers")
                })
                .collect::<Result<_, _>>()?;
            let actions = cast_all(actions, "Action").map_err(|e| e.to_string())?;
            Ok(Action::ForEachEndpoint {
                endpoints: crate::EndpointSelector::Ids(ids),
                actions,
            })
        },
    );
    // a read that fails with `error` unless the device answers `attribute` = `value`
    FuncRegistration::new("expect_read").set_into_module(
        &mut m,
        |read: Action, attribute: &str, value: Dynamic, error: &str| -> RhaiResult<Action> {
            let Action::Zcl(action @ ZclAction::Read { .. }) = read else {
                return err("expect_read: the first argument must be zcl::read(..)");
            };
            Ok(Action::ExpectRead {
                action: Box::new(action),
                attribute: attribute.into(),
                value: to_json(&value),
                error: error.into(),
            })
        },
    );
    // `try { await ... } catch { }`: a failure is only logged
    // herdsman `setTimeout(() => publish(..))` / timers kept in `globalStore`
    FuncRegistration::new("timer").set_into_module(
        &mut m,
        |key: &str, ms: i64, a: Action| -> RhaiResult<Action> {
            Ok(Action::Timer {
                key: key.into(),
                ms: u64::try_from(ms).map_err(|_| "timer: ms must not be negative")?,
                action: Box::new(a),
            })
        },
    );
    // `if (<device predicate>) { ...actions } else { ...otherwise }`
    FuncRegistration::new("if_device").set_into_module(&mut m, |c: Map, actions: Array| {
        if_device(&c, actions, Array::new())
    });
    FuncRegistration::new("if_device")
        .set_into_module(&mut m, |c: Map, actions: Array, otherwise: Array| {
            if_device(&c, actions, otherwise)
        });
    // `try { ...actions } catch { ...fallback }`: the first failure skips the rest and runs
    // the fallback
    fn attempt(actions: Array, fallback: Array) -> RhaiResult<Action> {
        Ok(Action::Try {
            actions: cast_all(actions, "Action").map_err(|e| e.to_string())?,
            fallback: cast_all(fallback, "Action").map_err(|e| e.to_string())?,
        })
    }
    FuncRegistration::new("attempt")
        .set_into_module(&mut m, |actions: Array| attempt(actions, Array::new()));
    FuncRegistration::new("attempt").set_into_module(&mut m, attempt);
    // `utils.ignoreErrors(func, ["UNSUPPORTED_ATTRIBUTE", ..])`: a ZCL status named in
    // `statuses` skips the rest of `actions` and isn't an error
    FuncRegistration::new("ignore_status").set_into_module(
        &mut m,
        |actions: Array, statuses: Array| -> RhaiResult<Action> {
            let on_status = statuses
                .into_iter()
                .map(|s| {
                    let name = s.to_string();
                    (0..=u8::MAX)
                        .find(|&c| zcl::status::status_name(c) == name)
                        .map(|c| (c, vec![]))
                        .ok_or_else(|| format!("ignore_status: unknown ZCL status {name}").into())
                })
                .collect::<RhaiResult<_>>()?;
            Ok(Action::OnStatus {
                actions: cast_all(actions, "Action").map_err(|e| e.to_string())?,
                on_status,
            })
        },
    );
    FuncRegistration::new("cancel_timers")
        .set_into_module(&mut m, |key: &str| Action::CancelTimers { key: key.into() });
    fn payload(p: Map, name: &str) -> RhaiResult<Payload> {
        match to_json(&Dynamic::from_map(p)) {
            serde_json::Value::Object(map) => Ok(map),
            _ => Err(format!("{name}: expected a map").into()),
        }
    }
    FuncRegistration::new("publish_state")
        .set_into_module(&mut m, |p: Map| -> RhaiResult<Action> {
            payload(p, "publish_state").map(Action::PublishState)
        });
    // `publish(..)` in a converter: from a responder, published before the converters' payload
    // of the same message
    FuncRegistration::new("publish_before")
        .set_into_module(&mut m, |p: Map| -> RhaiResult<Action> {
            payload(p, "publish_before").map(Action::PublishBefore)
        });
    FuncRegistration::new("optional")
        .set_into_module(&mut m, |a: Action| Action::Optional(Box::new(a)));
    // `throw new Error(message)` after the actions before it ran (a converter that publishes or
    // sends first, then fails)
    FuncRegistration::new("fail")
        .set_into_module(&mut m, |message: &str| Action::Fail(message.to_string()));
    // `await utils.sleep(ms)`: the next action waits
    FuncRegistration::new("wait").set_into_module(&mut m, |ms: i64| Action::Wait {
        ms: u64::try_from(ms).unwrap_or(0),
    });
    // `m.writeTimeDaily({endpointId})`'s poll: genTime `time` = the local time since 2000
    FuncRegistration::new("write_local_time").set_into_module(
        &mut m,
        |endpoint: i64| -> RhaiResult<Action> {
            let endpoint = u8::try_from(endpoint).map_err(|_| "write_local_time: bad endpoint")?;
            Ok(Action::write_time_daily(endpoint))
        },
    );
    // zcl::write(cluster, attribute, type, <the local time since 2000 when it runs>, options);
    // `epoch: 1970` in the options counts from 1970 (`Date.now() / 1000`)
    FuncRegistration::new("write_local_time").set_into_module(
        &mut m,
        |c: &str, a: Dynamic, t: &str, mut o: Map| -> RhaiResult<Action> {
            let epoch = match o.remove("epoch").map(|e| e.as_int()) {
                None | Some(Ok(2000)) => TimeEpoch::Y2000,
                Some(Ok(1970)) => TimeEpoch::Unix,
                Some(_) => return Err("write_local_time: epoch must be 1970 or 2000".into()),
            };
            let write = write(c, a, t, Dynamic::from_int(0), &o)?;
            Ok(Action::WriteLocalTime(Box::new(write), epoch))
        },
    );
    // `setTimeout(.., ms)`: `a` runs later, not waited for
    FuncRegistration::new("delayed").set_into_module(&mut m, |ms: i64, a: Action| {
        Action::Delayed {
            ms: u64::try_from(ms).unwrap_or(0),
            action: Box::new(a),
        }
    });
    for (name, side) in [
        ("attach_input_cluster", ClusterSide::Input),
        ("attach_output_cluster", ClusterSide::Output),
    ] {
        FuncRegistration::new(name).set_into_module(
            &mut m,
            move |c: &str, o: Map| -> RhaiResult<Action> {
                Ok(Action::AttachCluster {
                    endpoint: opt_endpoint(&o).ok_or(format!("{name}: missing endpoint"))?,
                    cluster: c.into(),
                    side,
                })
            },
        );
    }
    FuncRegistration::new("ensure_ias_enrollment").set_into_module(
        &mut m,
        |endpoint: i64| -> RhaiResult<Action> {
            u8::try_from(endpoint)
                .map(|endpoint| Action::EnsureIasEnrollment { endpoint })
                .map_err(|_| format!("invalid endpoint {endpoint}").into())
        },
    );
    FuncRegistration::new("set_power_source").set_into_module(&mut m, |p: &str| {
        Action::set_device_field(DeviceField::PowerSource, p)
    });
    // `device.modelID = ..; device.save()`
    FuncRegistration::new("set_model_id").set_into_module(&mut m, |id: &str| {
        Action::set_device_field(DeviceField::ModelId, id)
    });
    // `meta.deviceExposesChanged()`
    FuncRegistration::new("exposes_changed").set_into_module(&mut m, || Action::ExposesChanged);
    // `device.meta[key] = value; device.save()`
    FuncRegistration::new("set_device_meta").set_into_module(&mut m, |key: &str, v: Dynamic| {
        Action::set_device_field(DeviceField::Meta(key.into()), to_json(&v))
    });
    // `if (device.powerSource === "Unknown") { device.powerSource = ..; device.save(); }`
    FuncRegistration::new("set_power_source_when_unknown").set_into_module(&mut m, |p: &str| {
        crate::extends::set_power_source_when_unknown(p)
    });
    FuncRegistration::new("save_attributes").set_into_module(&mut m, |c: &str, d: Dynamic| {
        save_attributes(c, &d, &Map::new())
    });
    FuncRegistration::new("save_attributes")
        .set_into_module(&mut m, |c: &str, d: Dynamic, o: Map| {
            save_attributes(c, &d, &o)
        });
    FuncRegistration::new("bind").set_into_module(&mut m, |c: &str| {
        Action::Zcl(ZclAction::Bind {
            endpoint: None,
            cluster: c.into(),
            to: None,
        })
    });
    FuncRegistration::new("bind").set_into_module(&mut m, |c: &str, o: Map| {
        Action::Zcl(ZclAction::Bind {
            endpoint: opt_endpoint(&o),
            cluster: c.into(),
            to: None,
        })
    });
    FuncRegistration::new("unbind_if_bound").set_into_module(&mut m, |c: &str, o: Map| {
        Action::Zcl(ZclAction::Unbind {
            endpoint: opt_endpoint(&o),
            cluster: c.into(),
        })
    });
    // `zcl::report(cluster, attribute, min, max, change[, options])`; the attribute is a name, an
    // ID, or herdsman's `{ID, type}` as `#{ id, type: "uint16" }` (sent with that data type)
    fn report(
        c: &str,
        a: &Dynamic,
        min: i64,
        max: i64,
        change: &Dynamic,
        o: &Map,
    ) -> RhaiResult<Action> {
        let (attribute, data_type) = match a.read_lock::<Map>() {
            Some(m) => {
                let id = m.get("id").ok_or("report: the attribute map needs an id")?;
                let name = m.get("type").map(ToString::to_string).unwrap_or_default();
                let dt = zcl::data_type_from_name(&name)
                    .ok_or_else(|| format!("report: unknown data type '{name}'"))?;
                (attr_name(id), Some(dt))
            }
            None => (attr_name(a), None),
        };
        Ok(Action::Zcl(ZclAction::ConfigureReporting {
            endpoint: opt_endpoint(o),
            cluster: c.into(),
            attribute,
            min: u16::try_from(min).map_err(|_| "min out of range")?,
            max: u16::try_from(max).map_err(|_| "max out of range")?,
            change: to_json(change),
            data_type,
        }))
    }
    FuncRegistration::new("report").set_into_module(
        &mut m,
        |c: &str, a: Dynamic, min: i64, max: i64, change: Dynamic| {
            report(c, &a, min, max, &change, &Map::new())
        },
    );
    FuncRegistration::new("report").set_into_module(
        &mut m,
        |c: &str, a: Dynamic, min: i64, max: i64, change: Dynamic, o: Map| {
            report(c, &a, min, max, &change, &o)
        },
    );
    m
}

/// `#{ manufacturer_name: [..], app_version: [..], sw_build_id: [..] }` of `zcl::if_device`.
pub(in crate::script) fn device_condition(c: &Map) -> RhaiResult<crate::DeviceCondition> {
    const KEYS: [&str; 10] = [
        "manufacturer_name",
        "app_version",
        "sw_build_id",
        "endpoint",
        "input_cluster",
        "power_source",
        "type",
        "all",
        "any",
        "not",
    ];
    if let Some(k) = c.keys().find(|k| !KEYS.contains(&k.as_str())) {
        return Err(format!("device condition: unknown key '{k}' (expected {KEYS:?})").into());
    }
    let list = |k: &str| -> Vec<Dynamic> {
        c.get(k)
            .and_then(|v| v.clone().into_array().ok())
            .unwrap_or_default()
    };
    let app_versions = list("app_version")
        .iter()
        .map(|v| {
            v.as_int()
                .ok()
                .and_then(|v| u64::try_from(v).ok())
                .ok_or("if_device: app_version must be numbers")
        })
        .collect::<Result<_, _>>()?;
    let any = list("any")
        .into_iter()
        .map(|v| {
            let m = v
                .try_cast::<Map>()
                .ok_or("device condition: 'any' must hold condition maps")?;
            device_condition(&m)
        })
        .collect::<RhaiResult<_>>()?;
    let number = |v: &Dynamic, what: &str| -> RhaiResult<i64> {
        v.as_int()
            .map_err(|_| format!("device condition: {what} must be numbers").into())
    };
    let endpoints = list("endpoint")
        .iter()
        .map(|v| Ok(u8::try_from(number(v, "endpoint")?).map_err(|e| e.to_string())?))
        .collect::<RhaiResult<_>>()?;
    // `input_cluster: [[endpoint, cluster], ..]`
    let input_clusters = list("input_cluster")
        .into_iter()
        .map(|pair| {
            let pair = pair.into_array().unwrap_or_default();
            let [ep, cluster] = pair.as_slice() else {
                return Err(
                    "device condition: input_cluster holds [endpoint, cluster] pairs".into(),
                );
            };
            let ep = u8::try_from(number(ep, "input_cluster")?).map_err(|e| e.to_string())?;
            let cluster =
                u16::try_from(number(cluster, "input_cluster")?).map_err(|e| e.to_string())?;
            Ok((ep, cluster))
        })
        .collect::<RhaiResult<_>>()?;
    let flag = |k: &str| c.get(k).and_then(|v| v.as_bool().ok()).unwrap_or(false);
    Ok(crate::DeviceCondition {
        manufacturer_names: list("manufacturer_name")
            .iter()
            .map(ToString::to_string)
            .collect(),
        app_versions,
        sw_build_ids: list("sw_build_id")
            .iter()
            .map(ToString::to_string)
            .collect(),
        endpoints,
        input_clusters,
        power_sources: list("power_source")
            .iter()
            .map(ToString::to_string)
            .collect(),
        device_types: (list("type").iter())
            .map(|t| {
                t.to_string()
                    .parse()
                    .map_err(|e| format!("device condition: {e}"))
            })
            .collect::<Result<_, _>>()?,
        all: flag("all"),
        any,
        not: flag("not"),
    })
}

fn if_device(c: &Map, actions: Array, otherwise: Array) -> RhaiResult<Action> {
    Ok(Action::IfDevice {
        condition: device_condition(c)?,
        actions: cast_all(actions, "Action").map_err(|e| e.to_string())?,
        otherwise: cast_all(otherwise, "Action").map_err(|e| e.to_string())?,
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::DeviceStore;

    fn eval(script: &str) -> Result<Action, String> {
        let (engine, _) = crate::script::engine(Arc::new(DeviceStore::default()));
        engine.eval::<Action>(script).map_err(|e| e.to_string())
    }

    /// `await utils.sleep(ms)` is a pause the next action waits for; `setTimeout` isn't.
    #[test]
    fn wait_and_delayed() {
        assert_eq!(eval("zcl::wait(500)"), Ok(Action::Wait { ms: 500 }));
        let delayed = eval(r#"zcl::delayed(100, zcl::read("genOnOff", ["onOff"]))"#).unwrap();
        assert!(matches!(delayed, Action::Delayed { ms: 100, .. }));
        assert_eq!(
            eval("zcl::write_local_time(1)"),
            Ok(Action::write_time_daily(1))
        );
        let sinope = r#"zcl::write_local_time("genTime", "time", "uint32", #{endpoint: 2})"#;
        let write = ZclAction::write(
            "genTime",
            vec![("time".into(), Some(0x23), serde_json::json!(0))],
        );
        assert_eq!(
            eval(sinope),
            Ok(Action::WriteLocalTime(
                Box::new(write.endpoint(2).into()),
                TimeEpoch::Y2000
            ))
        );
        let unix =
            r#"zcl::write_local_time("genTime", "time", "uint32", #{endpoint: 1, epoch: 1970})"#;
        assert!(matches!(
            eval(unix),
            Ok(Action::WriteLocalTime(_, TimeEpoch::Unix))
        ));
    }

    /// `try { .. } catch { .. }`: Centralite 4257050-RZHAC saves the divisors when reading them
    /// fails.
    #[test]
    fn attempt_with_fallback() {
        let read = r#"zcl::read("haElectricalMeasurement", ["acPowerDivisor"])"#;
        let save = r#"zcl::save_attributes("haElectricalMeasurement", #{ acPowerDivisor: 10 }, #{ endpoint: 1 })"#;
        let Ok(Action::Try { actions, fallback }) =
            eval(&format!("zcl::attempt([{read}], [{save}])"))
        else {
            panic!("expected a Try");
        };
        assert_eq!(
            (actions, fallback),
            (vec![eval(read).unwrap()], vec![eval(save).unwrap()])
        );
        assert!(matches!(
            eval(&format!("zcl::attempt([{read}])")),
            Ok(Action::Try { fallback, .. }) if fallback.is_empty()
        ));
    }

    /// herdsman's `setupConfigureForReporting` without `config` or GET returns no configure
    /// step: a step that runs on no endpoint.
    #[test]
    fn setup_reporting_without_config_or_get_does_nothing() {
        assert_eq!(
            eval(r#"zcl::setup_reporting(#{ cluster: "genOnOff", attribute: "onOff", access: "STATE" })"#)
                .unwrap(),
            Action::ForEachEndpoint {
                endpoints: crate::EndpointSelector::Ids(vec![]),
                actions: vec![],
            }
        );
    }

    /// A command by name keeps its parameters; they are encoded with the device's clusters when
    /// it is sent ([`ZclCommand::encode`]).
    #[test]
    fn commands_by_name_take_their_parameters() {
        let command = |script: &str| match eval(script) {
            Ok(Action::Zcl(ZclAction::Command(c))) => c,
            other => panic!("not a command: {other:?}"),
        };
        let encoded = |c: &ZclCommand| {
            let clusters = zcl::Clusters::default();
            let id = clusters.resolve_cluster(&c.cluster).unwrap_or_default();
            c.encode(&clusters, id)
                .map(|(id, payload, _)| (id, payload))
        };
        let level = command(
            r#"zcl::command("genLevelCtrl", "moveToLevel", #{ level: 100, transtime: 5 })"#,
        );
        assert_eq!(
            Action::Zcl(ZclAction::Command(level.clone())),
            Action::Zcl(ZclAction::named_command(
                "genLevelCtrl",
                "moveToLevel",
                serde_json::json!({"level": 100, "transtime": 5})
            ))
        );
        assert_eq!(encoded(&level).unwrap(), (0, vec![100, 5, 0]));
        let toggle = command(r#"zcl::command("genOnOff", "toggle")"#);
        assert_eq!(encoded(&toggle).unwrap(), (2, vec![]));
        // encoded bytes: by name, or by ID for clusters herdsman's table doesn't know
        assert_eq!(
            eval(r#"zcl::command("genOnOff", "onWithTimedOff", [0, 1, 0, 0, 0], #{ disable_response: true })"#)
                .unwrap(),
            Action::Zcl(ZclAction::Command(ZclCommand {
                disable_response: true,
                ..ZclCommand::with(
                    "genOnOff",
                    CommandKey::Name("onWithTimedOff".into()),
                    CommandPayload::Bytes(vec![0, 1, 0, 0, 0])
                )
            }))
        );
        assert_eq!(
            eval(r#"zcl::command("customClusterSonoff", 0x0f, [1])"#).unwrap(),
            Action::Zcl(ZclAction::command("customClusterSonoff", 0x0f, vec![1]))
        );
        let missing = command(r#"zcl::command("genLevelCtrl", "moveToLevel", #{ level: 1 })"#);
        assert_eq!(
            encoded(&missing).unwrap_err().to_string(),
            "Parameter 'transtime' is missing",
            "herdsman's error"
        );
    }
    /// herdsman `commandResponse(cluster, command, payload, {}, tsn)`: a response command
    /// looked up among the cluster's `commandsResponse` when it is sent.
    #[test]
    fn command_responses_go_by_name() {
        let script = r#"zcl::command_response("ssIasAce", "getPanelStatusRsp",
            #{ panelstatus: 4, secondsremain: 30, audiblenotif: 1, alarmstatus: 0 },
            #{ tsn: 42, endpoint: 1 })"#;
        let Ok(Action::Zcl(ZclAction::Response {
            endpoint: Some(1),
            cluster,
            answer:
                Answer::Command {
                    command,
                    payload,
                    tsn: Some(42),
                },
        })) = eval(script)
        else {
            panic!("not a response command");
        };
        let clusters = zcl::Clusters::default();
        let encode =
            |command| crate::encode_response(&clusters, &cluster, 0x0501, command, &payload);
        assert_eq!(encode(&command).unwrap(), (0x05, vec![4, 30, 1, 0]));
        // a client to server command of the cluster isn't a response: herdsman's error
        assert_eq!(
            encode(&CommandKey::Name("arm".into()))
                .unwrap_err()
                .to_string(),
            "Status 'UNSUP_COMMAND' response ssIasAce:arm"
        );
    }

    /// herdsman's `{sendPolicy}`, `{disableRecovery}` and `{profileId}` options: attached to the
    /// action; without them the action goes as it is.
    #[test]
    fn request_options_wrap_the_action() {
        let read = ZclAction::read("genPowerCfg", ["batteryVoltage"]);
        assert_eq!(
            eval(r#"zcl::read("genPowerCfg", ["batteryVoltage"], #{ send_policy: "queue" })"#)
                .unwrap(),
            Action::WithOptions {
                options: ZclOptions::send_policy(SendPolicy::Queue),
                action: Box::new(read.clone()),
            }
        );
        let script = r#"zcl::read("genPowerCfg", ["batteryVoltage"],
            #{ send_policy: "immediate", disable_recovery: true, profile: 0xc001, src_endpoint: 110 })"#;
        assert_eq!(
            eval(script).unwrap(),
            Action::WithOptions {
                options: ZclOptions {
                    profile: Some(0xc001),
                    send_policy: Some(SendPolicy::Immediate),
                    disable_recovery: true,
                    src_endpoint: Some(110),
                    no_manufacturer_code: false,
                },
                action: Box::new(read.clone()),
            }
        );
        let write =
            r#"zcl::write("genTime", "time", "UINT32", 1, #{ send_policy: "keep-command" })"#;
        assert!(matches!(
            eval(write).unwrap(),
            Action::WithOptions { options, .. } if options.send_policy == Some(SendPolicy::KeepCommand)
        ));
        assert_eq!(
            eval(r#"zcl::read("genPowerCfg", ["batteryVoltage"], #{ endpoint: 1 })"#).unwrap(),
            Action::Zcl(read.endpoint(1))
        );
        let unknown = eval(r#"zcl::read("genBasic", ["zclVersion"], #{ send_policy: "later" })"#);
        assert!(
            unknown.unwrap_err().contains("unknown send policy 'later'"),
            "an unknown policy is an error"
        );
        let not_text = eval(r#"zcl::command("genOnOff", "on", #{}, #{ send_policy: 1 })"#);
        assert!(
            not_text
                .unwrap_err()
                .contains("send_policy must be a string")
        );
    }
}
