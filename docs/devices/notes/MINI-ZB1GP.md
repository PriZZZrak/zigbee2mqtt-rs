Like zigbee2mqtt, `power_protector` reports aren't decoded and `/get` fails: the definition's
custom cluster has no `localFastSceneConfiguration` attribute (zigbee2mqtt sends an empty read).
