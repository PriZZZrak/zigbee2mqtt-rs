Deliberately differs from zigbee2mqtt on firmware 1.3.3, which reports datapoint 105 as 1
(battery good) / 0 (empty) rather than a percentage (zigbee2mqtt issue #33793): that firmware
publishes and exposes `battery_low` in place of `battery`.
