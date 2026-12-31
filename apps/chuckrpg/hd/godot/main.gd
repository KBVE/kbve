extends Node3D

const EYE := 1.6
const TURN := 0.0025
const LEAN := 1.5
const AGAIN := 3.0

var zone := "ws://127.0.0.1:7211/ws"
var called := "HD"

@onready var link: ZoneLink = $Link
@onready var eyes: Camera3D = $Eyes
@onready var word: Label = $Word


func _ready() -> void:
	for arg in OS.get_cmdline_user_args():
		if arg.begins_with("--zone="):
			zone = arg.trim_prefix("--zone=")
		elif arg.begins_with("--name="):
			called = arg.trim_prefix("--name=")
	eyes.position = Vector3(13, 12, 52)
	link.joined.connect(func(_player: int) -> void: word.text = "")
	link.parted.connect(_parted)
	_join()


func _join() -> void:
	word.text = "Joining the valley..."
	if not link.join(zone, called):
		_parted("That address cannot be joined.", false)


func _parted(why: String, again: bool) -> void:
	word.text = why
	if again:
		get_tree().create_timer(AGAIN).timeout.connect(_join)


func _unhandled_input(event: InputEvent) -> void:
	if event is InputEventMouseButton and event.pressed:
		Input.mouse_mode = Input.MOUSE_MODE_CAPTURED
	elif event.is_action_pressed("ui_cancel"):
		Input.mouse_mode = Input.MOUSE_MODE_VISIBLE
	elif event is InputEventMouseMotion and Input.mouse_mode == Input.MOUSE_MODE_CAPTURED:
		eyes.rotation.y = wrapf(eyes.rotation.y - event.relative.x * TURN, -PI, PI)
		eyes.rotation.x = clampf(eyes.rotation.x - event.relative.y * TURN, -LEAN, LEAN)


func _process(_dt: float) -> void:
	if not link.placed():
		return
	var keys := Vector2(
		float(Input.is_physical_key_pressed(KEY_D)) - float(Input.is_physical_key_pressed(KEY_A)),
		float(Input.is_physical_key_pressed(KEY_S)) - float(Input.is_physical_key_pressed(KEY_W))
	)
	# A camera looks along -z; the zone's yaw is from +z.
	var way := keys.rotated(-eyes.rotation.y)
	link.steer(way, eyes.rotation.y + PI, eyes.rotation.x, Input.is_physical_key_pressed(KEY_SPACE))
	eyes.position = link.foot() + Vector3.UP * EYE
