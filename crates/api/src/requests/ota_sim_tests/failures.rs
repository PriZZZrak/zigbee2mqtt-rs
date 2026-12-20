//! Updates that fail: each gives zigbee2mqtt's error, leaves the device with its old firmware
//! and the update `available` (or `scheduled`), and can be started again. On a paused clock:
//! herdsman waits a minute for the device's query and an hour for a block request of this one.

use std::time::Duration;

use serde_json::Value as Json;
use tokio::time::Instant;
use zigbee_sim::Fault;

use super::*;
use crate::error::ApiError;

const OTA_CLUSTER: u16 = 0x0019;
const IMAGE_NOTIFY: u8 = 0x00;
const IMAGE_BLOCK_RESPONSE: u8 = 0x05;
const INVALID_IMAGE: u8 = 0x96;

/// A request, with the error text of the bridge's response (the device is called `plug`).
async fn request(s: &Setup, name: &str, payload: Json) -> Result<Json, String> {
    let name = format!("device/ota_update/{name}");
    let response = ota_test_request(&s.ota, IEEE, &name, &payload).await;
    response.map_err(|e| ApiError::ota(e, "plug", "plug".into()).to_string())
}

/// The update with a block every 10 seconds: the 9 blocks take long enough for a progress, which
/// is published every 30 seconds.
async fn update(s: &Setup) -> Result<Json, String> {
    let payload =
        json!({"id": IEEE, "url": "ota/index.json", "image_block_response_delay": 10_000});
    request(s, "update", payload).await
}

/// After a failure: the old firmware, `state` without a progress.
fn assert_not_updated(s: &Setup, state: &str) {
    let firmware = installed(&s.sim, DEVICE);
    assert_eq!((firmware.file_version, firmware.image), (0x1000, vec![]));
    let update = s.c.state(IEEE)["update"].clone();
    assert_eq!(update["state"], state, "{update}");
    for key in ["progress", "remaining"] {
        assert!(update.get(key).is_none(), "{key}: {update}");
    }
}

async fn assert_updates_now(s: &Setup) {
    let rebooted = reboot_after_install(s);
    let response = update(s).await.expect("the repeated update succeeds");
    assert_eq!(response["to"]["file_version"], 0x2000);
    rebooted.await.unwrap();
    assert_eq!(installed(&s.sim, DEVICE).image, s.file);
    assert_eq!(s.c.state(IEEE)["update"]["state"], "idle");
    let _ = std::fs::remove_dir_all(&s.dir);
}

#[tokio::test(start_paused = true)]
async fn aborted_update() {
    let s = setup("znp-ota-abort").await;
    let nothing = request(&s, "update/abort", json!({"id": IEEE})).await;
    assert_eq!(
        nothing.unwrap_err(),
        "No OTA in progress to abort for device 'plug'"
    );

    let abort = async {
        let updating = || {
            let state = s.c.state(IEEE);
            (state.get("update")?["progress"].as_f64()? > 0.0).then_some(())
        };
        wait_for(80, updating).await.expect("blocks are sent");
        // one update at a time
        assert_eq!(
            update(&s).await.unwrap_err(),
            "OTA update or check for update already in progress for 'plug'"
        );
        request(&s, "update/abort", json!({"id": IEEE})).await
    };
    let (updated, aborted) = tokio::join!(update(&s), abort);
    assert_eq!(aborted, Ok(json!({"id": IEEE})));
    assert_eq!(
        updated.unwrap_err(),
        "OTA update of 'plug' failed (OTA for device 0x00124b00aaaa0001 was aborted)"
    );
    assert_not_updated(&s, "available");
    assert_updates_now(&s).await;
}

/// The device stops asking for blocks (its battery is empty, it moved out of range).
#[tokio::test(start_paused = true)]
async fn device_goes_silent_during_the_update() {
    let s = setup("znp-ota-silent").await;
    s.sim.inject(
        (Fault::NoAnswer.to(SimIeee(DEVICE)).cluster(OTA_CLUSTER))
            .command(IMAGE_BLOCK_RESPONSE)
            .after(3),
    );
    let started = Instant::now();
    let error = update(&s).await.unwrap_err();
    assert!(
        error.starts_with(
            "OTA update of 'plug' failed (Device 0x00124b00aaaa0001 did not start/finish \
             firmware download after being notified. ("
        ),
        "{error}"
    );
    // herdsman's `requestTimeout` of SONOFF's image type 8199
    assert!(started.elapsed() >= Duration::from_secs(3600));
    assert_not_updated(&s, "available");
    assert_updates_now(&s).await;
}

/// The device doesn't answer the image notify with a query.
#[tokio::test(start_paused = true)]
async fn device_does_not_answer_the_notify() {
    let s = setup("znp-ota-notify").await;
    s.sim
        .inject((Fault::NoAnswer.to(SimIeee(DEVICE)).cluster(OTA_CLUSTER)).command(IMAGE_NOTIFY));
    let started = Instant::now();
    let error = update(&s).await.unwrap_err();
    assert_eq!(
        error,
        "OTA update of 'plug' failed (Device didn't respond to OTA request)"
    );
    assert!(started.elapsed() >= Duration::from_secs(60));
    assert_eq!(installed(&s.sim, DEVICE).file_version, 0x1000);
    assert_updates_now(&s).await;
}

fn rejecting() -> SimDevice {
    let mut device = zbminir2(DEVICE);
    let firmware = device.firmware.as_mut().expect("zbminir2 has firmware");
    firmware.reject_next = Some(INVALID_IMAGE);
    device
}

/// The device downloads the image completely but refuses to install it.
#[tokio::test(start_paused = true)]
async fn device_rejects_the_image() {
    let s = setup_with("znp-ota-reject", rejecting()).await;
    assert_eq!(
        update(&s).await.unwrap_err(),
        "OTA update of 'plug' failed (OTA update of 0x00124b00aaaa0001 failed with reason: \
         INVALID_IMAGE)"
    );
    assert_not_updated(&s, "available");
    assert_updates_now(&s).await;
}

/// A scheduled update that failed stays scheduled: the device's next query starts it again.
#[tokio::test(start_paused = true)]
async fn failed_scheduled_update_stays_scheduled() {
    let s = setup_with("znp-ota-reject-scheduled", rejecting()).await;
    let index = json!({"id": IEEE, "url": "ota/index.json"});
    request(&s, "schedule", index).await.unwrap();
    let state = || s.c.state(IEEE)["update"]["state"].clone();
    query_next_image(&s.sim);
    wait_for(60, || (state() == "updating").then_some(()))
        .await
        .expect("the query starts the update");
    wait_for(600, || (state() != "updating").then_some(()))
        .await
        .expect("the update ends");
    assert_not_updated(&s, "scheduled");
    assert!(s.c.zigbee().device(IEEE).unwrap().scheduled_ota.is_some());

    let rebooted = reboot_after_install(&s);
    query_next_image(&s.sim);
    rebooted.await.unwrap();
    wait_for(60, || (state() == "idle").then_some(()))
        .await
        .expect("the second update succeeds");
    assert!(s.c.zigbee().device(IEEE).unwrap().scheduled_ota.is_none());
    let _ = std::fs::remove_dir_all(&s.dir);
}
