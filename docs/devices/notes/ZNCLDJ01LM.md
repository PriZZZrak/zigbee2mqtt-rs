`automatic_calibration` polls the curtain's status every 500 ms until it has reached each end,
as in zigbee2mqtt. If one of these reads fails, the calibration stops there; zigbee2mqtt's
calibration also never continues, but its request never ends either.
