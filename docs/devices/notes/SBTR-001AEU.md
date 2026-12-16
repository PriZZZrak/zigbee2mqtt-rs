The valve sleeps, so settings, `external_temperature` and `external_occupancy` are queued and
delivered when it wakes up, then confirmed from what it reports, as in zigbee2mqtt. zigbee2mqtt
keeps these queues in `database.db`; zigbee2mqtt-rs keeps them in memory, so a value still
waiting for the valve is dropped when zigbee2mqtt-rs restarts. Set it again after a restart if
the valve didn't take it.
