"""An environment without the variables moon gives a task.

A process started from a moon task inherits them, and MOON_WORKSPACE_ROOT then
sends every later `moon run` to that task's checkout, whatever the directory.
"""

# A person's setting, which moon itself never exports.
KEPT = ("MOON_CONCURRENCY",)


def without_moon(env):
    return {k: v for k, v in env.items() if k in KEPT or not k.startswith("MOON_")}
