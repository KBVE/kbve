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
const STRIKE_REACH := 1.7
## A blow asked for while another is under way is struck if it is not longer ago than this.
const REMEMBERED := 0.35
const TALK_REACH := 2.9
const CLICK_REACH := 1.2

var server := "ws://127.0.0.1:7985/ws"
var alone := OS.has_feature("web")
var called := "Operator %d" % (randi() % 1000)
var rested := 0.0
## How many metres high a view is asked for.
var view := 7.0
## Whom to strike and where, and how long that is still asked for.
var asked := -1
var asked_at := Vector3.INF
var asking := 0.0
var last_floor := 0
var save_path := ""

@onready var link: TownLink = $Link
@onready var town: Node3D = $Town
@onready var crowd: Node3D = $Crowd
@onready var eye: Camera3D = $Eye
@onready var hud: CanvasLayer = $Hud


func _ready() -> void:
	for arg: String in OS.get_cmdline_user_args():
		if arg.begins_with("--server="):
			server = arg.trim_prefix("--server=")
			alone = false
		elif arg == "--alone":
			alone = true
		elif arg.begins_with("--name="):
			called = arg.trim_prefix("--name=")
	if get_tree().has_meta("opsz_name"):
		called = String(get_tree().get_meta("opsz_name"))
		server = String(get_tree().get_meta("opsz_server"))
		alone = bool(get_tree().get_meta("opsz_alone"))
	eye.rotation = Vector3(TILT, TURN, 0)
	get_viewport().scaling_3d_mode = Viewport.SCALING_3D_MODE_NEAREST
	link.joined.connect(func(_slot: int) -> void: hud.say(""))
	link.parted.connect(_parted)
	link.struck.connect(crowd.struck)
	crowd.met.connect(link.strike)
	link.duelled.connect(hud.duel)
	link.mustered.connect(hud.muster)
	link.noted.connect(func(_ok: bool, text: String) -> void: hud.note(text))
	link.saved.connect(_save_game)
	hud.chose.connect(link.use_move)
	hud.overrode.connect(link.override_bot)
	hud.ran.connect(link.run_off)
	_join()


func _join() -> void:
	if alone:
		save_path = "user://opsz-%s.json" % called.sha256_text()
		var json := FileAccess.get_file_as_string(save_path) if FileAccess.file_exists(save_path) else ""
		link.play_alone(called, randi(), json)
		return
	hud.say("Joining the town...")
	if not link.join(server, called):
		_parted("That address cannot be joined.", false)


func _save_game(json: String) -> void:
	if save_path.is_empty():
		return
	var file := FileAccess.open(save_path, FileAccess.WRITE)
	if file == null:
		push_error("Character could not be saved: %s" % error_string(FileAccess.get_open_error()))
		return
	file.store_string(json)
	file.flush()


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
	# Nobody runs through a blow, or they would be past whom they strike before it lands.
	link.steer(keys.rotated(-TURN), Input.is_physical_key_pressed(KEY_SHIFT) and not crowd.striking())
	var foot := link.foot()
	var floor := link.floor()
	if floor != last_floor:
		last_floor = floor
		hud.note("Upstairs" if floor > 0 else "Basement" if floor < 0 else "Ground floor")
	_strike_when_rested(dt)
	crowd.show_all(link.others(), foot, dt)
	_look(foot)
	town.open_around(foot, eye)
	var left := link.health()
	hud.health(Vector2i(mini(left.x + crowd.owed(), left.y), left.y))


func _unhandled_input(event: InputEvent) -> void:
	if event is InputEventMouseButton and event.pressed:
		match event.button_index:
			MOUSE_BUTTON_WHEEL_UP:
				_zoom(_high(_times() + 1))
			MOUSE_BUTTON_WHEEL_DOWN:
				_zoom(_high(_times() - 1))
			MOUSE_BUTTON_LEFT:
				_click(event.position)
	# A trackpad's pinch, and two fingers up or down it.
	elif event is InputEventMagnifyGesture:
		_zoom(view / event.factor)
	elif event is InputEventPanGesture:
		_zoom(view * exp(event.delta.y * SCROLL))
	elif event is InputEventKey and event.pressed and not event.echo:
		match event.physical_keycode:
			KEY_SPACE:
				strike(crowd.foe(STRIKE_REACH), Vector3.INF)
			KEY_B:
				crowd.change_me()
			KEY_E:
				challenge(crowd.nearest(["wild-bot"], link.foot(), TALK_REACH))


func _zoom(size: float) -> void:
	view = clampf(size, NEAREST, FURTHEST)


## How many metres a view is high in which a pixel of the art is so many of the screen's.
func _high(times: int) -> float:
	return get_window().size.y / maxf(times, 1.0) / Figures.pixels_per_metre()


## The whole number of the screen's pixels to one of the art's that is nearest to the view asked for.
func _times() -> int:
	return maxi(roundi(_high(1) / view), 1)


## Draws the world in pixels as large as the art's, and keeps the camera on their grid so that
## nothing that stands still shimmers.
func _look(foot: Vector3) -> void:
	var screen := get_window().size
	var times := _times()
	var pixels := screen / times
	get_viewport().scaling_3d_scale = minf((pixels.y + 0.5) / screen.y, 1.0)
	var metre := Figures.pixels_per_metre()
	eye.size = pixels.y / metre
	# The middle of an odd number of pixels is the middle of one, and not its edge.
	var odd := Vector2(pixels.x % 2, pixels.y % 2) * 0.5 / metre
	eye.position = Figure.snap(foot, eye.basis) + eye.basis * Vector3(odd.x, odd.y, BACK)


func _click(at: Vector2) -> void:
	var ground: Variant = Plane(Vector3.UP, link.foot().y + 0.6).intersects_ray(
		eye.project_ray_origin(at), eye.project_ray_normal(at)
	)
	if ground == null:
		return
	var bot: int = crowd.nearest(["wild-bot"], ground, CLICK_REACH)
	if bot >= 0:
		challenge(bot)
	else:
		strike(crowd.nearest(crowd.FOES, ground, CLICK_REACH), ground)


## Strikes at someone, or if at nobody then the way of `at`, as soon as the last blow is over.
func strike(id: int, at: Vector3) -> void:
	asked = id
	asked_at = at
	asking = REMEMBERED


func _strike_when_rested(dt: float) -> void:
	asking -= dt
	if asking <= 0.0 or rested < STRIKE_EVERY:
		return
	asking = 0.0
	rested = 0.0
	crowd.swing(asked, asked_at)


func challenge(id: int) -> void:
	if id >= 0:
		link.challenge(id)
