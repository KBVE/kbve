extends SceneTree
## Each kind of figure as Godot draws it, a picture of each into the folder given. Needs a screen or `xvfb-run`.

const Person := preload("res://person.gd")
const Wolf := preload("res://wolf.gd")
const STEP := 1.0 / 30.0
const SIZE := Vector2i(640, 640)

var into: String
var eye: Camera3D
var sun: DirectionalLight3D


func _initialize() -> void:
	into = OS.get_cmdline_user_args()[0]
	root.size = SIZE
	_run.call_deferred()


func _run() -> void:
	var scene: Node = load("res://main.tscn").instantiate()
	for name: String in ["Air", "Sun"]:
		var one := scene.get_node(name)
		scene.remove_child(one)
		one.owner = null
		root.add_child(one)
	sun = root.get_node("Sun")
	scene.free()
	var floor := MeshInstance3D.new()
	floor.mesh = PlaneMesh.new()
	floor.mesh.size = Vector2(60, 60)
	var grass := StandardMaterial3D.new()
	grass.albedo_color = Color(0.25, 0.36, 0.17)
	grass.roughness = 0.95
	floor.mesh.material = grass
	root.add_child(floor)
	eye = Camera3D.new()
	eye.fov = 40
	root.add_child(eye)
	var ahead := Vector3(0, 0, 1)
	for all: Array in [
		["stands", "person", {}, Vector3.ZERO, 1.0],
		["walks", "person", {}, ahead * 1.6, 1.3],
		["jogs", "person", {}, ahead * 5.0, 1.3],
		["guards", "person", {"wards": true}, Vector3.ZERO, 1.0],
		["strikes", "person", {"blows": 1}, Vector3.ZERO, 0.7],
		["rolls", "person", {"acts": 1, "act": "roll", "step_way": ahead * 4}, ahead * 4, 0.4],
		["rides", "person", {"rides": true}, ahead * 6.0, 1.5],
		["rides_looking_aside", "person", {"rides": true, "yaw": 1.2}, ahead * 6.0, 1.5],
		["lies", "person", {"dead": true}, Vector3.ZERO, 0.5],
		["skeleton", "skeleton", {}, ahead * 1.6, 1.3],
		["skeleton_lies", "skeleton", {"dead": true}, Vector3.ZERO, 0.5],
		["wolf", "wolf", {"does": "idle"}, Vector3.ZERO, 1.0],
		["wolf_runs", "wolf", {"does": "hunt"}, ahead * 5.0, 1.0],
		["wolf_raised", "wolf", {"blows": 1}, Vector3.ZERO, 0.4],
		["wolf_lies", "wolf", {"does": "dead", "dead": true, "begun": 2}, Vector3.ZERO, 3.0],
	]:
		await _draws(all)
	quit()


func _one(with: Dictionary) -> Dictionary:
	var one := {
		"rides": false, "aloft": false, "dead": false, "wards": false, "armed": true, "blows": 0, "step": 0,
		"quick": false, "act": "", "acts": 0, "hurts": 0, "does": "", "begun": 0, "yaw": 0.0,
	}
	one.merge(with, true)
	return one


func _draws(all: Array) -> void:
	var body: Node3D = Wolf.new() if all[1] == "wolf" else Person.new(all[1])
	root.add_child(body)
	var one := _one(all[2])
	body.rotation.y = one.yaw
	var before := _one({"yaw": one.yaw, "rides": one.rides})
	for i in 10:
		body.follow(before, Vector3.ZERO, STEP)
		_moves(body)
	for i in ceili(all[4] / STEP):
		body.follow(one, all[3], STEP)
		_moves(body)
	var far: float = 6.5 if one.rides else 2.9 if all[1] == "wolf" else 4.2
	var high: float = 1.1 if one.rides else 0.4 if all[1] == "wolf" or one.dead else 0.9
	var middle := Vector3(0, high, -0.8 if one.dead and all[1] != "wolf" else 0.0)
	eye.position = middle + Vector3(0.8, 0.35, 0.75).normalized() * far
	eye.look_at(middle)
	for light: String in ["", "_shade"]:
		sun.rotation = Vector3(-0.8, 0.6 if not light else 0.6 + PI, 0)
		for i in 4:
			await process_frame
		await RenderingServer.frame_post_draw
		root.get_texture().get_image().save_png(into.path_join(all[0] + light + ".png"))
	print("drew ", all[0])
	body.free()


## Its clips go on by hand, so that each picture is the same each time.
func _moves(body: Node3D) -> void:
	for mixer: AnimationMixer in body.find_children("*", "AnimationMixer", true, false):
		if mixer.active and not (mixer is AnimationPlayer and mixer.get_parent().has_node("AnimationTree")):
			mixer.callback_mode_process = AnimationMixer.ANIMATION_CALLBACK_MODE_PROCESS_MANUAL
			mixer.advance(STEP)
