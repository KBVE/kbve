extends RefCounted
## The models of `../../game/public/models` that `../models.sh` has put in `models/`, made ready once for all who are copies of them.

const MODELS := "res://models/%s.glb"
const BONES := "root/Skeleton3D"
const ONCE := ["Death", "GoToRest", "Howl", "Bite", "JumpBite", "GetHitFront", "roll", "leap_back", "leap_left", "leap_right"]
## Each blow's clip, with the seconds in it at which the arm is furthest back, straight ahead and past, as `../../game/src/swing.ts` has them.
const BLOWS := {
	"sword_a": [0.17, 0.235, 0.3],
	"sword_b": [0.18, 0.245, 0.31],
	"sword_c": [0.61, 0.685, 0.75],
	"punch_a": [0.13, 0.19, 0.25],
	"punch_b": [0.15, 0.23, 0.31],
}
const PAST := 0.75
## What the name of a blow that follows another ends in.
const QUICK := " quick"
const MANE := preload("res://mane.gdshader")

static var _made := {}
static var _bones := {}


## Whether the models are here: a checkout without LFS has none.
static func here() -> bool:
	return ["character", "fights", "rolls", "skeleton", "wolf", "horse"].all(
		func(name: String) -> bool: return ResourceLoader.exists(MODELS % name))


static func person(shape: String) -> Node3D:
	var figure: Node3D = load(MODELS % "character").instantiate()
	var rig: Skeleton3D = figure.get_node(BONES)
	for hidden: String in ["arms", "legs"]:
		rig.get_node(hidden).free()
	var body: MeshInstance3D = rig.get_node("body")
	var outline: MeshInstance3D = rig.get_node("outline")
	if shape == "skeleton":
		for part: MeshInstance3D in [body, outline]:
			part.mesh = _bone(part.name)
	_shade(body, outline)
	_matte(body.mesh)
	var player: AnimationPlayer = figure.get_node("AnimationPlayer")
	player.remove_animation_library("")
	player.add_animation_library("", _people(rig))
	return figure


static func beast(name: String) -> Node3D:
	var figure: Node3D = load(MODELS % name).instantiate()
	var player: AnimationPlayer = figure.get_node("AnimationPlayer")
	for clip: String in player.get_animation_list():
		_loops(player.get_animation(clip), clip)
	for part: MeshInstance3D in figure.find_children("*", "MeshInstance3D", true, false):
		if part.name == "mane":
			part.material_override = _hair(part.mesh)
		else:
			_matte(part.mesh)
	return figure


## The models do not say how much like metal they are, which glTF takes for wholly.
static func _matte(mesh: Mesh) -> void:
	for i in mesh.get_surface_count():
		var paint: BaseMaterial3D = mesh.surface_get_material(i)
		paint.metallic = 0.0
		paint.roughness = 0.9


static func _hair(mesh: Mesh) -> ShaderMaterial:
	if "hair" not in _made:
		_made.hair = ShaderMaterial.new()
		_made.hair.shader = MANE
		_made.hair.set_shader_parameter("sheet", mesh.surface_get_material(0).albedo_texture)
	return _made.hair


## The outline is what throws the body's shadow.
static func _shade(body: MeshInstance3D, outline: MeshInstance3D) -> void:
	body.cast_shadow = GeometryInstance3D.SHADOW_CASTING_SETTING_OFF
	outline.cast_shadow = GeometryInstance3D.SHADOW_CASTING_SETTING_SHADOWS_ONLY


## The skeleton's parts are numbered as the character's bones are.
static func _bone(part: String) -> Mesh:
	if _bones.is_empty():
		var dead: Node = load(MODELS % "skeleton").instantiate()
		for name: String in ["body", "outline"]:
			_bones[name] = dead.get_node(name).mesh
		dead.free()
	return _bones[part]


static func _people(rig: Skeleton3D) -> AnimationLibrary:
	if "people" in _made:
		return _made.people
	var all := AnimationLibrary.new()
	for file: String in ["character", "fights", "rolls"]:
		var of: Node = load(MODELS % file).instantiate()
		var player: AnimationPlayer = of.get_node("AnimationPlayer")
		for name: String in player.get_animation_list():
			# The character's own jog is first, as the page finds it.
			if all.has_animation(name):
				continue
			var clip := player.get_animation(name)
			if file != "character":
				clip = _rigged(clip, of, rig)
			_loops(clip, name)
			if name in BLOWS:
				var quick: Animation = clip.duplicate(true)
				_paced(quick, BLOWS[name], ZoneLink.blow().w)
				all.add_animation(name + QUICK, quick)
				_paced(clip, BLOWS[name], 1.0)
			all.add_animation(name, clip)
		of.free()
	_made.people = all
	return all


static func _loops(clip: Animation, name: String) -> void:
	clip.loop_mode = Animation.LOOP_NONE if name in ONCE or name in BLOWS else Animation.LOOP_LINEAR


## A clip of loose bones, made one of `rig`'s. A bone that is still all through has no track, and stands as its own file has it and not as the rig does.
static func _rigged(from: Animation, of: Node, rig: Skeleton3D) -> Animation:
	var clip: Animation = from.duplicate(true)
	var tracked := {}
	for i in clip.get_track_count():
		var bone := String(clip.track_get_path(i)).get_file()
		tracked["%s %d" % [bone, clip.track_get_type(i)]] = true
		clip.track_set_path(i, NodePath("%s:%s" % [BONES, bone]))
	for node: Node in of.find_children("*", "Node3D", true, false):
		if rig.find_bone(node.name) < 0:
			continue
		var stands := {
			Animation.TYPE_POSITION_3D: node.position,
			Animation.TYPE_ROTATION_3D: node.quaternion,
			Animation.TYPE_SCALE_3D: node.scale,
		}
		for type: int in stands:
			if "%s %d" % [node.name, type] in tracked:
				continue
			var i := clip.add_track(type)
			clip.track_set_path(i, NodePath("%s:%s" % [BONES, node.name]))
			clip.track_insert_key(i, 0.0, stands[type])
	return clip


## Has a blow last as long as the zone says it does, slow to be seen coming and quick to land; `quick` is how many times as fast it comes.
static func _paced(clip: Animation, at: Array, quick: float) -> void:
	var blow := ZoneLink.blow()
	var was := [0.0, at[0], at[1], at[2], clip.length]
	var comes := blow.x * blow.y / quick
	var past := comes + blow.x * (PAST - blow.y)
	var now := [0.0, comes, comes + blow.x * (blow.z - blow.y), past, past + clip.length - at[2]]
	for i in clip.get_track_count():
		var keys := []
		for k in clip.track_get_key_count(i):
			keys.append([_moved(clip.track_get_key_time(i, k), was, now), clip.track_get_key_value(i, k)])
		# All at once: one moved alone could pass the next.
		for k in range(keys.size() - 1, -1, -1):
			clip.track_remove_key(i, k)
		for key: Array in keys:
			clip.track_insert_key(i, key[0], key[1])
	clip.length = now[-1]


static func _moved(t: float, was: Array, now: Array) -> float:
	for i in range(1, was.size()):
		if t <= was[i]:
			return remap(t, was[i - 1], was[i], now[i - 1], now[i])
	return now[-1]
