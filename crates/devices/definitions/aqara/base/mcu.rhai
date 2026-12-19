// The frames of the Aqara devices whose MCU speaks through attribute 0xfff1 of manuSpecificLumi
// (the pet feeder C1 and the toilet T1): [0, 2, sequence, attribute (4 bytes), length, value ..].
// Scripts use it with `import "mcu";`.

const ATTRIBUTE = 0xfff1;

// The attribute and the value's bytes of a message, () without (or with a too short) frame
fn received(msg) {
    let frame = msg.data["65521"];
    if frame == () || frame.len() < 8 { return (); }
    #{ attribute: frame.read_int32_be(3), value: frame.extract(8, frame[7]) }
}

// `sendAttr(attrCode, value, length)`: `value` is a number of `length` bytes, or the bytes
fn send(meta, attribute, value, length) {
    let sequence = (store_get(meta, "mcu_sequence", 0) + 1) % 256;
    store_put(meta, "mcu_sequence", sequence + 1);
    let frame = buffer::from([0x00, 0x02, sequence, 0, 0, 0, 0, 0]);
    frame.write_int32_be(attribute, 3);
    frame.write_uint8(length, 7);
    let bytes = value;
    if type_of(value) != "array" {
        bytes = buffer::alloc(length);
        if length == 1 { bytes.write_uint8(value, 0); } else { bytes.write_uint32_be(value, 0); }
    }
    zcl::write("manuSpecificLumi", global::ATTRIBUTE, "octet_str", frame + bytes, #{ manufacturer_code: lumi::MANUFACTURER_CODE })
}
