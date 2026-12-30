"""The commands that run kbve.story's scripts: the portrait renderer inside
Blender, and the rig evaluator in the interpreter OpenRigLogic was built for.
"""
from pathlib import Path

from kbve.blender.cli import find_blender

HERE = Path(__file__).resolve().parent
PORTRAIT = HERE / "portrait.py"
EXPRESSIONS = HERE / "expressions.py"


def portrait(src, out, gear="", looks="", maps="", blender=None):
    """``blender`` drawing the MetaHuman exported to ``src`` into ``out``, as
    portrait.py's environment asks."""
    cmd = [find_blender(blender), "-b", "--factory-startup", "--python-exit-code", "1",
           "-P", str(PORTRAIT), "--", str(src), str(out)]
    for flag, value in (("--gear", gear), ("--looks", looks), ("--maps", maps)):
        if value:
            cmd += [flag, str(value)]
    return cmd
