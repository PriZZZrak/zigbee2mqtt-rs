# deCONZ serial protocol

The protocol of dresden elektronik's ConBee and RaspBee. The simulator is a ConBee II with the firmware
0x26780700, which reports the protocol version 0x0108.

Source: [deCONZ Serial Protocol](https://deconz.phoscon.de/raspbian/deCONZ-Serial-Protocol-en.pdf), version 1.22.
Code: `src/deconz/`.

## Frames

Frames are separated by SLIP ([RFC 1055](https://www.rfc-editor.org/rfc/rfc1055)): 0xC0 ends a frame; inside one, 0xC0 is sent as
`DB DC` and 0xDB as `DB DD`.

```
command (1) | sequence (1) | status (1) | frame length (2) | payload | CRC (2)
```

Numbers are little endian. The length counts everything but the CRC, which is the two's complement of the sum
of those bytes. A response repeats the command and the sequence of its request.

| Command | ID |
|---|---|
| Confirm of a sent frame | 0x04 |
| Device state | 0x07 |
| Change the network state | 0x08 |
| Read, write a parameter | 0x0A, 0x0B |
| Version | 0x0D |
| Device state changed (sent by the stick) | 0x0E |
| Send a frame | 0x12 |
| Read a received frame | 0x17 |

| Status | Given for |
|---|---|
| 0x00 | success |
| 0x01 | nothing to read; a network that can't be started |
| 0x02 | busy: send the frame again later |
| 0x04 | an unknown command or parameter |
| 0x06 | no network |
| 0x07 | a value that doesn't fit |

## The host polls

Apart from "device state changed", the stick says nothing on its own. It queues what it received and what came of
the frames it sent. The device state tells the host what there is to fetch:

| Bits | Meaning |
|---|---|
| 0x03 | the network: 0 offline, 1 joining, 2 connected, 3 leaving |
| 0x04 | a confirm is waiting |
| 0x08 | a received frame is waiting |
| 0x20 | there is room for another frame to send |

Each response repeats it, so the host goes on reading until both bits are clear. The simulator always has room; a
busy stick is an injected fault. What waits is dropped when a host connects.

The confirm has the request number the host gave the frame, and a status: 0x00, 0xE9 (no acknowledgement) or 0xF0
(a sleeping device didn't ask for it in time).

## The network

The network is described by parameters. Written ones take effect when the stick goes offline and online again.

| Parameter | ID |
|---|---|
| IEEE address | 0x01 |
| PAN ID | 0x05 |
| Extended PAN ID of the running network | 0x08 |
| Coordinator (1) or router (0) | 0x09 |
| Channel mask | 0x0A |
| Extended PAN ID to use | 0x0B |
| Network key | 0x18 |
| Link key of a device | 0x19 |
| Channel of the running network | 0x1C |
| Permit join, in seconds | 0x21 |
| Protocol version | 0x22 |
| Network update ID | 0x24 |
| Frame counter | 0x27 |

Going online compares the PAN ID, the extended PAN ID and the network key with the stored network. If they are the
same, it is resumed. If not, the parameters form a new one and the devices of the old one are lost.

Two things here aren't in the document and follow zigbee-herdsman's deCONZ adapter: permit join (0x21), and the write
access to the IEEE address, which the document lists as read only.

## Joining

The stick reports neither joins nor leaves. The host learns of a device when its announce arrives. An install code
is turned into a key by the host and written as the device's link key.

## Left out

Joining as a router, the MAC poll and beacon indications, the watchdog (its parameter is stored, nothing more), the
bootloader, and Touchlink.
