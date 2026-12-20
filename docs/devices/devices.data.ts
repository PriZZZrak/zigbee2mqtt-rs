// The device list (devices/index.md): what it shows and searches of each device.
import path from 'node:path'
import { readDevices } from './render'

export interface ListedDevice {
  slug: string
  vendor: string
  model: string
  description: string
  state: string
  verified: string
  date: string
  /** a device zigbee2mqtt doesn't have */
  own: boolean
  /** white labels: "vendor model" */
  also: string[]
}

declare const data: ListedDevice[]
export { data }

const dir = path.dirname(new URL(import.meta.url).pathname)

export default {
  watch: ['./devices.json'],
  load(): ListedDevice[] {
    return readDevices(dir).map((d) => ({
      slug: d.slug,
      vendor: d.vendor,
      model: d.model,
      description: d.description,
      state: d.state,
      verified: d.verified,
      date: d.date,
      own: d.origin !== undefined,
      also: d.white_label.map((w) => `${w.vendor} ${w.model}`),
    }))
  },
}
