import {mkdtempSync, writeFileSync} from "node:fs";
import {tmpdir} from "node:os";
import {join, resolve} from "node:path";
process.chdir(resolve(import.meta.dirname, "../../.upstream/zigbee2mqtt"));
export const dataDir = mkdtempSync(join(tmpdir(), "z2m-ha-oracle-"));
process.env.ZIGBEE2MQTT_DATA = dataDir;
writeFileSync(join(dataDir, "configuration.yaml"), [
    "homeassistant:", "  enabled: true", "mqtt:", "  base_topic: zigbee2mqtt",
    "advanced:", "  output: json", "  last_seen: disable", "  cache_state: true",
    "frontend:", "  enabled: false", "serial:", "  port: /dev/null", "",
].join("\n"));
