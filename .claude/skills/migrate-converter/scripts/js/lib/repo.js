'use strict';
// Paths of this repository.
const path = require('node:path');

// scripts/js/lib of the migrate-converter skill (.claude/skills/migrate-converter)
const root = path.resolve(__dirname, '../../../../../..');

module.exports = {
  root,
  devices: path.join(root, 'crates/devices/definitions'),
  verified: path.join(root, 'docs/verified.yaml'),
  herdsmanClusters: path.join(
    root,
    'crates/protocol/src/zcl/herdsman_clusters.json',
  ),
};
