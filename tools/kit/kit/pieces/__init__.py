"""Every piece in the kit by name, each a function that builds its parts
about its own origin, and the ones the game lays flat."""

from .bridge import BRIDGE, BRIDGE_FLAT
from .city import CITY, CITY_FLAT
from .harbour import HARBOUR, HARBOUR_FLAT
from .house import HOUSE, HOUSE_FLAT
from .paving import PAVING, PAVING_FLAT
from .port import PORT, PORT_FLAT
from .rotation import ROTATION, ROTATION_FLAT
from .tower import TOWER, TOWER_FLAT
from .village import VILLAGE, VILLAGE_FLAT

PIECES = {}
FLAT = []
for family, flat in ((TOWER, TOWER_FLAT), (HOUSE, HOUSE_FLAT), (VILLAGE, VILLAGE_FLAT), (CITY, CITY_FLAT), (BRIDGE, BRIDGE_FLAT), (PAVING, PAVING_FLAT), (PORT, PORT_FLAT), (HARBOUR, HARBOUR_FLAT), (ROTATION, ROTATION_FLAT)):
    clash = set(PIECES) & set(family)
    assert not clash, f"two families build {sorted(clash)}"
    PIECES.update(family)
    FLAT += flat
