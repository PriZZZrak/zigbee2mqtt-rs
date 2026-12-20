# Devices

What a simulated device answers and does on its own. It behaves the same behind every stick.

Sources: the [Zigbee Specification](https://csa-iot.org/wp-content/uploads/2023/04/05-3474-23-csg-zigbee-specification-compressed.pdf)
(05-3474-23) for ZDO and the Zigbee Cluster Library (07-5123,
[on request](https://csa-iot.org/developer-resource/specifications-download-request/)) for ZCL. Cluster, command and
attribute IDs were compared with the tables of [zigbee-herdsman](https://github.com/Koenkk/zigbee-herdsman/tree/master/src/zspec).
Code: `src/device/`.

## ZDO

ZDO is spoken on endpoint 0 with the profile 0x0000. A request starts with a sequence number; the cluster of its
response is the request's with bit 15 set.

| Request | Cluster | Answer |
|---|---|---|
| NWK_addr, IEEE_addr | 0x0000, 0x0001 | the other address |
| Node_Desc, Power_Desc | 0x0002, 0x0003 | router or end device, mains or battery |
| Simple_Desc, Active_EP, Match_Desc | 0x0004 to 0x0006 | from its endpoints |
| Bind, Unbind | 0x0021, 0x0022 | a table of 32 bindings; a full one refuses, and removing an unknown one is "no entry" |
| Mgmt_Lqi, Mgmt_Rtg | 0x0031, 0x0032 | see [network.md](network.md#tables) |
| Mgmt_Bind | 0x0033 | 3 bindings per answer |
| Mgmt_Leave | 0x0034 | it leaves, or rejoins when asked to |
| Mgmt_Permit_Joining | 0x0036 | a router opens |

Other requests get no answer. To a broadcast only the device that is looked for answers.

## ZCL frames

```
frame control (1) | manufacturer code (2, if flagged) | sequence (1) | command (1) | payload
```

A command is global (the same in every cluster) or specific to a cluster.

* An error is always answered with a default response. Success is, unless the frame's "disable default
  response" bit is set or the command has a response of its own.
* Nothing is answered to a group frame or a broadcast.
* A missing cluster is `UNSUPPORTED_CLUSTER`, a command the cluster doesn't have `UNSUP_COMMAND`, a payload that
  ends too early `MALFORMED_COMMAND`.
* An endpoint the device doesn't have stays silent.

| Global command | Behaviour |
|---|---|
| Read attributes | a missing one is `UNSUPPORTED_ATTRIBUTE`, also when its manufacturer code is missing |
| Write attributes, undivided, without response | the type has to match. Every attribute the device has can be written; read-only ones aren't marked |
| Configure reporting, read its configuration | see below |
| Discover attributes | yes |

## Reporting

A report goes to whatever the cluster is bound to: the coordinator, another device or a group. Without a binding
nobody gets it, as on a real device.

| `ReportTiming` | When |
|---|---|
| `EveryChange` (default) | at every change of a configured attribute, at once. Tests needn't wait |
| `AsConfigured` | not before the minimum interval, for a change of at least the reportable change, and in any case at the maximum interval |

A maximum interval of 0xFFFF ends the reporting.

## Clusters

| Cluster | What it does |
|---|---|
| Identify | counts down; answers a query while it identifies |
| Groups | 16 entries, with names |
| Scenes | 16 entries: stores and recalls the state of the other clusters, copies, the enhanced commands |
| On/Off | on, off, toggle, with effect, on with timed off |
| Level Control | moves over the transition time, switches on and off in the "with on/off" commands, ignores commands while off unless its options say otherwise |
| Color Control | hue and saturation, xy, color temperature, color loop. It doesn't convert one into the others, only the color mode changes |
| Window Covering | travels at its speed (`travel_time`); 0 % is open |
| Thermostat | moves the setpoints, keeps the weekly schedule. It doesn't heat: a test sets the temperature |
| Door Lock | lock, unlock, toggle |
| Poll Control | checks in (`check_in`, or at its interval with `AsConfigured`), and stays awake when the host asks for it |
| IAS Zone | asks to be enrolled once its CIE address is written; an enrolled zone sends its status changes |
| IAS WD | accepts a warning and a squawk |
| OTA Upgrade (client) | asks for the image after a notify, downloads it in blocks of 48 bytes and runs the new version; a test can make it reject the finished image with a status |
| Tuya 0xEF00 | datapoints: writing, querying and reporting them, the MCU version |
| any other | attributes only |

A value that moves is calculated when somebody looks at it, so reading a lamp halfway through a transition gives the
value halfway.

`SimDevice::on_command` goes before all of this: the test gets the command and the attributes, and answers. The
attributes it changes are reported. That is the way to simulate a manufacturer's own cluster.
