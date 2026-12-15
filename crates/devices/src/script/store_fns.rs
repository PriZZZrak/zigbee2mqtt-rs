//! `store_get` / `store_put` / `store_clear`: herdsman-converters' `globalStore` for scripts.

use std::collections::HashMap;
use std::sync::Arc;

use rhai::{Dynamic, Engine, FuncRegistration, Map};

use super::RhaiResult;
use crate::{DeviceStore, StoreScope};
use protocol::types::Ieee;

/// The values scripts keep, per scope.
type ScriptValues = HashMap<String, Dynamic>;
const KEY: &str = "script";

/// herdsman `getEntityKey(entity)`: a converter's `meta` or a device map (`meta.device`) is
/// the device, a string its IEEE address or a scope of its own (`"salusIt600"`).
fn scope(entity: &Dynamic) -> RhaiResult<StoreScope> {
    if let Some(text) = entity.read_lock::<rhai::ImmutableString>() {
        return Ok(Ieee::parse_exact(&text)
            .map_or_else(|| StoreScope::Named(text.to_string()), StoreScope::Device));
    }
    let device = entity
        .read_lock::<Map>()
        .and_then(|m| match m.get("device") {
            Some(d) => d.read_lock::<Map>()?.get("ieee_address").cloned(),
            None => m.get("ieee_address").cloned(),
        });
    device
        .and_then(|ieee| ieee.into_immutable_string().ok())
        .and_then(|ieee| ieee.parse::<Ieee>().ok())
        .map(StoreScope::Device)
        .ok_or_else(|| "Invalid entity type: a meta, a device or a string".into())
}

pub(super) fn register(engine: &mut Engine, store: &Arc<DeviceStore>) {
    let get = |store: Arc<DeviceStore>| {
        move |entity: Dynamic, key: &str, fallback: Dynamic| -> RhaiResult<Dynamic> {
            let scope = scope(&entity)?;
            Ok(store
                .get_in(&scope, KEY, |v: &ScriptValues| v.get(key).cloned())
                .flatten()
                .unwrap_or(fallback))
        }
    };
    let s = get(store.clone());
    FuncRegistration::new("store_get")
        .with_volatility(true)
        .register_into_engine(engine, move |entity: Dynamic, key: &str| {
            s(entity, key, Dynamic::UNIT)
        });
    FuncRegistration::new("store_get")
        .with_volatility(true)
        .register_into_engine(engine, get(store.clone()));
    let s = store.clone();
    FuncRegistration::new("store_put")
        .with_purity(false)
        .with_volatility(true)
        .register_into_engine(
            engine,
            move |entity: Dynamic, key: &str, value: Dynamic| -> RhaiResult<()> {
                let scope = scope(&entity)?;
                s.with_in(&scope, KEY, |v: &mut ScriptValues| {
                    v.insert(key.into(), value.flatten());
                });
                Ok(())
            },
        );
    let s = store.clone();
    FuncRegistration::new("store_clear")
        .with_purity(false)
        .with_volatility(true)
        .register_into_engine(
            engine,
            move |entity: Dynamic, key: &str| -> RhaiResult<()> {
                let scope = scope(&entity)?;
                s.with_in(&scope, KEY, |v: &mut ScriptValues| v.remove(key));
                Ok(())
            },
        );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// herdsman's `globalStore`: per device (a meta, the device or its IEEE address are the
    /// same entry) or per named scope; a missing value is the fallback, else `()`.
    #[test]
    fn values_are_kept_per_device_and_scope() {
        let store = Arc::new(DeviceStore::default());
        let (engine, _) = super::super::engine(store.clone());
        let run = |script: &str| engine.eval::<Dynamic>(script).unwrap();
        let script = r#"
            let meta = #{ device: #{ ieee_address: "0x0000000000000001" } };
            store_put(meta, "position", 42);
            store_put("salusIt600", "wiringCentre", #{ network_address: 0x1234 });
            [store_get(meta.device, "position"), store_get("0x0000000000000001", "position"),
             store_get("salusIt600", "wiringCentre").network_address,
             store_get(#{ device: #{ ieee_address: "0x0000000000000002" } }, "position"),
             store_get("other", "position", -1)]
        "#;
        assert_eq!(run(script).to_string(), "[42, 42, 4660, (), -1]");

        engine
            .run(r#"store_clear("0x0000000000000001", "position")"#)
            .unwrap();
        let script = r#"store_get(#{ ieee_address: "0x0000000000000001" }, "position")"#;
        assert!(run(script).is_unit());

        // a device that leaves forgets its values, a named scope keeps them
        engine
            .run(r#"store_put("0x0000000000000001", "x", 1)"#)
            .unwrap();
        store.clear(Ieee(1));
        assert!(run(r#"store_get("0x0000000000000001", "x")"#).is_unit());
        assert!(run(r#"store_get("salusIt600", "wiringCentre")"#).is_map());

        let e = engine.eval::<Dynamic>(r#"store_get(5, "x")"#).unwrap_err();
        assert!(e.to_string().contains("Invalid entity type"), "{e}");
    }
}
