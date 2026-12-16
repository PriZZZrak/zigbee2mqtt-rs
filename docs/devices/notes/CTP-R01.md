Setting `operation_mode` is written when the cube next reports, as in zigbee2mqtt (give it a
throw, or press LINK once). zigbee2mqtt publishes the new mode with that report; zigbee2mqtt-rs
publishes it in a message of its own once the cube accepted it.
