extends Node3D
## The horse under a rider.

const Figures := preload("res://figures.gd")

## How fast each gait is, and how fast its clip strides, in metres a second, as `../../game/src/horse.ts` has them.
const PACE := {"Walk": 1.24, "Trot": 1.88, "Canter": 4.0, "Gallop": 6.0}
const STRIDES := {"Walk": 1.24, "Trot": 1.88, "Canter": 1.88, "Gallop": 3.51}
const STILL := 0.3
const BLENDS := 0.35
const TURNS := 8.0
## How far a rider's hips are over the bone of its back, in metres.
const SADDLE := 0.27

var does := ""

var _figure: Node3D
var _player: AnimationPlayer
var _rig: Skeleton3D
var _back: int
var _yaw := NAN


func _init() -> void:
	_figure = Figures.beast("horse")
	add_child(_figure)
	_player = _figure.get_node("AnimationPlayer")
	_rig = _figure.find_children("*", "Skeleton3D", true, false)[0]
	_back = _rig.find_bone("spine_02_x")


## It goes the way it faces, wherever its rider looks.
func follow(way: Vector3, dt: float) -> void:
	var pace := Vector2(way.x, way.z).length()
	if is_nan(_yaw):
		_yaw = global_rotation.y
	if pace > 0.5:
		_yaw = lerp_angle(_yaw, atan2(way.x, way.z), 1.0 - exp(-TURNS * dt))
	global_rotation.y = _yaw
	does = _gait(pace)
	var strides: float = clampf(pace / STRIDES[does], 0.6, 1.7) if does in STRIDES else 1.0
	_player.play(does, BLENDS, strides)


func saddle() -> Vector3:
	return _rig.global_transform * _rig.get_bone_global_pose(_back).origin + Vector3.UP * SADDLE


func _gait(pace: float) -> String:
	if pace < STILL:
		return "Idle"
	for pair: Array in [["Walk", "Trot"], ["Trot", "Canter"], ["Canter", "Gallop"]]:
		if pace < (PACE[pair[0]] + PACE[pair[1]]) / 2:
			return pair[0]
	return "Gallop"
