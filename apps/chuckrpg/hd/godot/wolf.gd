extends Node3D
## A wolf, doing what the zone says it does.

const Figures := preload("res://figures.gd")

const CLIPS := {
	"idle": "IdleBreathe", "walk": "Walk", "home": "Walk", "rest": "GoToRest", "howl": "Howl",
	"bite": "Bite", "leap": "JumpBite", "shaken": "GetHitFront", "dead": "Death",
}
## How fast its feet go back in the clips, in metres a second, as `../../game/src/wolf.ts` has them.
const STRIDES := {"Walk": 1.11, "Run": 3.04}
const RUNS := 1.2
const STILL := 0.2

var does := ""

var _player: AnimationPlayer
var _begun := -1
var _blows := -1
var _bites := ""
var _anew := false


func _init() -> void:
	var figure := Figures.beast("wolf")
	add_child(figure)
	_player = figure.get_node("AnimationPlayer")


func follow(one: Dictionary, way: Vector3, _dt: float) -> void:
	var pace := Vector2(way.x, way.z).length()
	var clip: String = CLIPS.get(one.does, "")
	if one.dead:
		clip = "Death"
	elif one.does == "hunt":
		clip = "Run" if pace > RUNS else "IdleAggressive"
	elif not clip:
		clip = _raised(one, pace)
	var strides: float = clampf(pace / STRIDES[clip], 0.3, 1.8) if clip in STRIDES else 1.0
	if clip in Figures.ONCE:
		# Another of the same begins it again; one that lay dead already does not fall again.
		if clip != does or one.begun != _begun or _anew:
			_player.stop(true)
			_player.play(clip, 0.12)
			if clip == "Death" and not does:
				_player.seek(_player.current_animation_length, true)
		elif clip == "GoToRest" and not _player.is_playing():
			_player.play("Rest", 0.2)
	else:
		_player.play(clip, 0.25, strides)
	does = clip
	_begun = one.begun
	_blows = one.blows
	_anew = false


## One raised to go with a player bites as they strike, by its `blows`.
func _raised(one: Dictionary, pace: float) -> String:
	if one.blows != _blows and _blows >= 0:
		_bites = "JumpBite" if one.step else "Bite"
		_anew = true
	elif _bites and _player.current_animation != _bites:
		_bites = ""
	if _bites:
		return _bites
	return "IdleBreathe" if pace < STILL else "Walk" if pace < RUNS else "Run"
