The custom cluster's commands `setLanguage` (0x011b), `setUnitOfTemperature` (0x011c) and
`getTime` (0x011d) are left out: a ZCL command ID is one byte, so they can't be sent (herdsman
fails on them too) and nothing in the definition uses them.
