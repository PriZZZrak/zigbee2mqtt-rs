"""`compare --external`: the herdsman side comes from a zigbee2mqtt external converter."""

from pathlib import Path

import pytest
from conftest import needs_node

from rhaiport.commands.compare import CompareError, Device, hc_definition
from rhaiport.paths import JS

EXTERNAL = JS / "test" / "fixtures" / "external-cjs.js"


@needs_node
def test_external_definitions_replace_herdsmans():
    own = Device(external=EXTERNAL)
    assert hc_definition("ACME-1", own)["model"] == "ACME-1"
    with pytest.raises(CompareError, match="'SNZB-02LD' not found in"):
        hc_definition("SNZB-02LD", own)
    # a process of its own: herdsman's definitions are still there
    assert hc_definition("SNZB-02LD", Device())["model"] == "SNZB-02LD"


@needs_node
def test_a_file_that_does_not_load_is_an_error(tmp_path: Path):
    broken = tmp_path / "broken.js"
    broken.write_text("module.exports = [];")
    with pytest.raises(CompareError, match="exports no definition"):
        hc_definition("X", Device(external=broken))
