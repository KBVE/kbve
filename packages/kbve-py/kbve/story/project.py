"""What a game tells kbve.story about itself: a ``story.toml`` naming where its
characters' exports, looks, presets and gear are, where drawings are kept and
where the game loads them from, and the shots it draws.

    sprites = "../../../target/mygame-sprites"   # drawings kept between runs
    exports = "../../../target/mygame-fbx"       # <character>/face.fbx and the rest
    game = "../game/assets"                      # models/<character>/gear, gear/textures,
                                                 # and story/cast, where sets are put
    looks = "looks.json"                         # each character's hair, rest, outfit
    presets = "expressions.json"                 # every face, as rig controls
    acting = "acting.json"                       # each emotion's pace and body
    clips = "clips"                              # faces acted through, one json each
    source = "../source/metahuman/{name}"        # Maps/ and head.dna, {name} the
    prefix = "mygame-"                           # character's ref without this
    rig = "../../../target/openriglogic/build"   # OpenRigLogic, built by rig_script
    rig_script = "openriglogic.sh"
    performed = "../../../target/mygame-performed"  # perform's pages and reels
    faces = "../../../target/mygame-faces"          # the faces draft page

    [shots.bust]
    mode = "portrait"                            # what portrait.py is told
    size = 1024
    seen = ["head", "torso"]                     # the slots the shot shows
    staged = "bust"                              # the game's name for the shot

Paths are relative to the file. Environment overrides keep RentEarth's names
(RENTEARTH_DNA, RENTEARTH_DCC, RENTEARTH_HAIR_COLOR, RENTEARTH_ADOPT), which
portrait.py reads too.
"""
import os
import tomllib


class Project:
    def __init__(self, path):
        with open(path, "rb") as f:
            told = tomllib.load(f)
        self.file = os.path.abspath(path)
        self.home = os.path.dirname(self.file)

        def at(key, default=None):
            value = told.get(key, default)
            return os.path.abspath(os.path.join(self.home, value)) if value is not None else None

        self.sprites = at("sprites")
        self.exports = at("exports")
        self.game = at("game")
        self.looks = at("looks")
        self.presets = at("presets")
        self.acting = at("acting")
        self.clips = at("clips", "clips")
        self.rig = at("rig")
        self.rig_script = at("rig_script")
        self.target = at("target", os.path.dirname(self.sprites))
        self.performed = at("performed") or os.path.join(self.target, "story-performed")
        self.faces = at("faces") or os.path.join(self.target, "story-faces")
        self.source = os.path.join(self.home, told["source"])
        self.prefix = told.get("prefix", "")
        self.shots = told.get("shots", {})

    def source_of(self, who):
        """The character's MetaHuman source: its Maps and its DNA."""
        return os.path.abspath(self.source.format(name=who.removeprefix(self.prefix)))

    def gear_of(self, who):
        return os.path.join(self.game, "models", who, "gear")

    def cast(self):
        """Where sets are put for the game."""
        return os.path.join(self.game, "story", "cast")


_current = None


def use(path):
    """The project every kbve.story module reads from, from now on."""
    global _current
    _current = Project(path)
    return _current


def current():
    if _current is None:
        raise RuntimeError("kbve.story: no project; call kbve.story.project.use(<story.toml>) first")
    return _current
