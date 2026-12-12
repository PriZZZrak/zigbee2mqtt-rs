`rhaiport compare` can't check it automatically: herdsman's exposes function reads
`device.meta`, which its dummy device lacks. On a real device herdsman exposes the cover with tilt
unless `cover_tilt_enabled` (option or device meta) is false, as here.
