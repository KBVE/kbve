"""Comic story pictures for games: a character's faces drawn in Blender,
kept as patches of one another, acted between, and put where a game loads
them.

- ``project`` -- what a game tells it, in a ``story.toml``
- ``drawing`` -- what a picture is drawn from, and drawing only what changed
- ``cast`` -- every set a character can be seen in, published; ``kbve-story``
- ``held`` -- lids, mouths, reactions and clips over a still
- ``acting`` -- timelines, mouths and blinks; plain Python
- ``pictures`` -- formats, clear grounds, patches and reels; ``kbve-pictures``
- ``perform``, ``gallery`` -- pages to look a character over by
- ``portrait``, ``expressions`` -- run in Blender and by OpenRigLogic (``cli``)

Install with ``pip install 'kbve[story]'``; drawing needs Blender, a
MetaHuman export, and OpenRigLogic built for the system Python.
"""
