extends Node3D

## The camera looks along this, half way round and 30 degrees down: two across to one up.
const TURN := PI / 4
const TILT := -PI / 6
const BACK := 40.0
const NEAREST := 3.5
const FURTHEST := 18.0
const SCROLL := 0.03
const AGAIN := 3.0
const STRIKE_EVERY := 0.45
const STRIKE_REACH := 1.9
const TALK_REACH := 2.9
const CLICK_REACH := 1.2

var server := "ws://127.0.0.1:7985/ws"
var called := "Operator %d" % (randi() % 1000)
var rested := 0.0

@onready var link: TownLink = $Link
@onready var town: Node3D = $Town
@onready var crowd: Node3D = $Crowd
@onready var eye: Camera3D = $Eye
@onready var hud: CanvasLayer = $Hud


func _ready() -> void:
	for arg: String in OS.get_cmdline_user_args():
		if arg.begins_with("--server="):
			server = arg.trim_prefix("--server=")
		elif arg.begins_with("--name="):
			called = arg.trim_prefix("--name=")
	eye.rotation = Vector3(TILT, TURN, 0)
	link.joined.connect(func(_slot: int) -> void: hud.say(""))
	link.parted.connect(_parted)
	link.struck.connect(crowd.struck)
	link.duelled.connect(hud.duel)
	link.mustered.connect(hud.muster)
	link.noted.connect(func(_ok: bool, text: String) -> void: hud.note(text))
	hud.chose.connect(link.use_move)
	hud.overrode.connect(link.override_bot)
	hud.ran.connect(link.run_off)
	_join()


func _join() -> void:
	hud.say("Joining the town...")
	if not link.join(server, called):
		_parted("That address cannot be joined.", false)


func _parted(why: String, again: bool) -> void:
	hud.say(why)
	hud.close_duel()
	crowd.clear()
	if again:
		get_tree().create_timer(AGAIN).timeout.connect(_join)


func _process(dt: float) -> void:
	rested += dt
	if not link.placed():
		return
	var keys := Vector2(
		float(Input.is_physical_key_pressed(KEY_D)) - float(Input.is_physical_key_pressed(KEY_A)),
		float(Input.is_physical_key_pressed(KEY_S)) - float(Input.is_physical_key_pressed(KEY_W))
	)
	link.steer(keys.rotated(-TURN), Input.is_physical_key_pressed(KEY_SHIFT))
	var foot := link.foot()
	crowd.show_all(link.others(), foot, dt)
	town.open_around(foot)
	eye.position = foot + eye.basis.z * BACK
	var left := link.health()
	hud.health(Vector2i(mini(left.x + crowd.owed(), left.y), left.y))


func _unhandled_input(event: InputEvent) -> void:
	if event is InputEventMouseButton and event.pressed:
		match event.button_index:
			MOUSE_BUTTON_WHEEL_UP:
				_zoom(eye.size - 0.75)
			MOUSE_BUTTON_WHEEL_DOWN:
				_zoom(eye.size + 0.75)
			MOUSE_BUTTON_LEFT:
				_click(event.position)
	# A trackpad's pinch, and two fingers up or down it.
	elif event is InputEventMagnifyGesture:
		_zoom(eye.size / event.factor)
	elif event is InputEventPanGesture:
		_zoom(eye.size * exp(event.delta.y * SCROLL))
	elif event is InputEventKey and event.pressed and not event.echo:
		match event.physical_keycode:
			KEY_SPACE:
				strike(crowd.nearest("zombie", link.foot(), STRIKE_REACH))
			KEY_B:
				crowd.change_me()
			KEY_E:
				challenge(crowd.nearest("wild-bot", link.foot(), TALK_REACH))


func _zoom(size: float) -> void:
	eye.size = clampf(size, NEAREST, FURTHEST)


func _click(at: Vector2) -> void:
	var ground: Variant = Plane(Vector3.UP, 0.6).intersects_ray(
		eye.project_ray_origin(at), eye.project_ray_normal(at)
	)
	if ground == null:
		return
	strike(crowd.nearest("zombie", ground, CLICK_REACH))
	challenge(crowd.nearest("wild-bot", ground, CLICK_REACH))


func strike(id: int) -> void:
	if id >= 0 and rested >= STRIKE_EVERY:
		rested = 0.0
		crowd.swing(id)
		link.strike(id)


func challenge(id: int) -> void:
	if id >= 0:
		link.challenge(id)
