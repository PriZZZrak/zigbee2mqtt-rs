As in zigbee2mqtt, `overload_protection` is decoded from the raw frame at fixed offsets, which
fit read responses (the read after setting it); a report would be read one byte off.
