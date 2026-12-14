//! `lumiIndicatorLight`: the RGB indicator light of the H2 plugs, endpoint 1 named "led".

use std::sync::Arc;

use serde_json::json;

use super::helpers::{lumi_read, lumi_write};
use crate::converters::{fz, read};
use crate::exposes::Expose;
use crate::light::{self, Color, LightMeta, Xy};
use crate::number::js_precision_round;
use crate::utils::{assert_number, assert_string};
use crate::{EndpointNames, Extend, FromZigbee, Meta, Payload, REPORT, SetResult, ToZigbee};

/// The corners of the indicator's gamut (measured: sRGB primaries).
const GAMUT: [Xy; 3] = [Xy(0.64, 0.33), Xy(0.3, 0.6), Xy(0.15, 0.06)];

/// `clampToIndicatorGamut`: the closest point inside the gamut (the light stays dark for colours
/// outside it).
pub(crate) fn clamp_to_indicator_gamut(xy: Xy) -> Xy {
    let mut closest = xy;
    let mut closest_distance = f64::INFINITY;
    for (i, p) in GAMUT.iter().enumerate() {
        let q = GAMUT[(i + 1) % GAMUT.len()];
        let (dx, dy) = (q.0 - p.0, q.1 - p.1);
        // only the edges the colour is outside of; none means it is inside the gamut
        if dx * (xy.1 - p.1) - dy * (xy.0 - p.0) >= 0.0 {
            continue;
        }
        let t = (((xy.0 - p.0) * dx + (xy.1 - p.1) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
        let c = Xy(
            js_precision_round(p.0 + t * dx, 4),
            js_precision_round(p.1 + t * dy, 4),
        );
        let distance = (c.0 - xy.0).powi(2) + (c.1 - xy.1).powi(2);
        if distance < closest_distance {
            closest = c;
            closest_distance = distance;
        }
    }
    closest
}

/// `withMultiEndpoint(model)`: `fz.brightness` and `fz.color_colortemp` postfix their properties
/// with the endpoint name (`_led`) only for `meta.multiEndpoint`, which the plug doesn't set.
fn with_multi_endpoint(converter: FromZigbee) -> FromZigbee {
    let Some(convert) = converter.native().cloned() else {
        return converter;
    };
    converter.with_convert(move |msg, meta| {
        let endpoints = EndpointNames {
            multi_endpoint: true,
            ..meta.endpoints.clone()
        };
        convert(
            msg,
            &Meta {
                endpoints: &endpoints,
                ..*meta
            },
        )
    })
}

/// `lumi.modernExtend.lumiIndicatorLight()`
pub fn indicator_light() -> Extend {
    let led = || Some(vec!["led".to_string()]);
    let state = fz(
        "manuSpecificLumi",
        REPORT,
        vec![],
        Arc::new(|msg, _| {
            let v = msg.data.get("515")?;
            let on = v.as_f64() == Some(1.0);
            Some(Payload::from_iter([(
                "state_led".into(),
                json!(if on { "ON" } else { "OFF" }),
            )]))
        }),
    );
    let set_state = ToZigbee::new(["state"])
        .with_endpoints(led())
        .on_set(|_, value, set| {
            let command = assert_string(value, Some("state"))?.to_uppercase();
            let on = if command == "TOGGLE" {
                set.meta.state.get("state_led").and_then(|v| v.as_str()) != Some("ON")
            } else {
                command == "ON"
            };
            Ok(SetResult {
                actions: vec![lumi_write(0x0203, 0x10, json!(u8::from(on)))],
                state: Payload::from_iter([("state".into(), json!(if on { "ON" } else { "OFF" }))]),
            })
        })
        .on_get(|_, _| Ok(vec![lumi_read(0x0203)]));
    let set_brightness = ToZigbee::new(["brightness"])
        .with_endpoints(led())
        .on_set(|_, value, set| {
            let level = assert_number(value, Some("brightness"))?;
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "clamped to 1..=254"
            )]
            let level = protocol::js::math_round(level).clamp(1.0, 254.0) as u8;
            Ok(SetResult {
                actions: vec![light::level_command(set, false, level, 0)],
                state: Payload::from_iter([("brightness".into(), json!(level))]),
            })
        })
        .on_get(|_, _| Ok(vec![read("genLevelCtrl", &["currentLevel"])]));
    let lm = LightMeta::default();
    let set_color = light::tz_color(lm, true, false)
        .with_endpoints(led())
        .on_set(move |_, value, set| {
            let xy = match Color::from_converter_arg(value)? {
                Color::Xy(xy) => xy,
                Color::Rgb(rgb) => rgb.gamma_corrected().to_xy(),
                Color::Hsv(hsv) => hsv.to_xy(),
            };
            let xy = clamp_to_indicator_gamut(xy);
            light::color_set(lm, &json!({"x": xy.0, "y": xy.1}), set)
        });
    Extend {
        endpoints: Some(EndpointNames {
            map: vec![("led".into(), 1)],
            ..Default::default()
        }),
        exposes: vec![
            Expose::light()
                .with_brightness()
                .with_color(&["xy"])
                .with_endpoint("led"),
        ],
        from_zigbee: vec![
            state,
            with_multi_endpoint(light::fz_level_brightness()),
            with_multi_endpoint(light::fz_color_colortemp()),
        ],
        to_zigbee: vec![set_state, set_brightness, set_color],
        ..Default::default()
    }
}
