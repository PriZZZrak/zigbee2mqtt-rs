"""`status` ranks blockers by the definitions they block, alone and in total."""

from rhaiport.commands.status import library, ranked

LEFT = {
    "A": {"blockers": ["converter bosch.fz.a", "extend bosch.b"]},
    "B": {"blockers": ["converter bosch.fz.a", "local converter {...}"]},
    "C": {"blockers": ["local converter {...}"]},
}


def test_a_blocker_counts_alone_where_it_is_the_only_one():
    # by total, then by alone
    assert ranked(LEFT, lambda v: v["blockers"]) == [
        ("local converter {...}", 1, 2),
        ("converter bosch.fz.a", 0, 2),
        ("extend bosch.b", 0, 1),
    ]


def test_named_converters_and_extends_count_by_their_library():
    assert library("converter namron.fromZigbee.namron_hvac_user_interface") == "namron"
    assert library("extend MUTATED m.light") == "m"
    assert library("value converter tuya.valueConverter.x") == "tuya"
    assert library("local converter {...}") == "HAND"
    # A's two Bosch blockers are one library: Bosch alone blocks it
    assert ranked(LEFT, lambda v: map(library, v["blockers"])) == [("HAND", 1, 2), ("bosch", 1, 2)]
