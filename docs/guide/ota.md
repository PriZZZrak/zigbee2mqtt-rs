---
description: "Over-the-air firmware updates of Zigbee devices with zigbee2mqtt-rs, from the web UI or the zigbee2mqtt bridge API, using the same OTA index as zigbee2mqtt."
---

# OTA updates

Like zigbee2mqtt (zigbee-herdsman's OTA server): the frontend's OTA page or
`bridge/request/device/ota_update/check` / `.../update` / `.../schedule` / `.../unschedule` (`/downgrade`,
`.../update/abort`).

* Devices whose definition has `ota: true` (e.g. ZBMINIR2, SNZB-02LD, Nous DZ, SP-EUC01): `check` asks the device for its version
  (Image Notify), looks the image up in the [zigbee-OTA](https://github.com/Koenkk/zigbee-OTA) index and publishes
  `update: {state, installed_version, latest_version, latest_source, latest_release_notes}` in the device state;
  `update` downloads the image (HTTPS, SHA-512 verified), transfers it block by block with progress / remaining
  time, waits for the device to restart and re-interviews it. Requests may name an index or image (`url`, URL or path
  relative to the data directory) or carry the image (`hex: {data, file_name}`), and override
  `image_block_request_timeout`, `image_block_response_delay`, `default_maximum_data_size`.
* Own index: `ota.zigbee_ota_override_index_location` (URL, absolute path or relative to the data directory), its
  entries win over zigbee-OTA; local images may omit `imageType` / `manufacturerCode` / `fileVersion`, they are read
  from the file:
  ```json
  [{"url": "ota/my_firmware.ota", "releaseNotes": "..."}]
  ```
* Scheduled updates (`ota_update/schedule`) run on the device's next Query Next Image Request and stay in
  `database.db` (`scheduledOta`) until an update succeeds or `unschedule` cancels them.
* Otherwise updates never start on their own. Queries devices send by themselves are answered with "no image
  available"; `ota.disable_automatic_update_check: false` additionally checks for an update
  then (at most every `update_check_interval` minutes), it is `true` by default here (zigbee2mqtt: `false`).
* Herdsman's vendor quirks are included (block sizes for Insta / dresden elektronik / Legrand, longer timeouts for
  Bosch / Legrand / SONOFF). Tested against a simulated device only so far.
