extends Node3D
## Someone on two legs, or in the saddle, posed as what the zone tells of them.

const Figures := preload("res://figures.gd")
const Mount := preload("res://mount.gd")

## How far each clip goes in a second, in metres, as `../../game/src/legs.ts` and `swing.ts` have them.
const STRIDES := {"walk": 2.04, "jog": 4.09, "step_back": 1.07, "step_left": 0.64, "step_right": 0.64}
const STANDS := ["idle", "guard", "fall", "saddle"]
const JOGS := 3.0
const WALKS := 2.7
## Below how fast they stand, in metres a second.
const STILL := 0.3
const SWORD := ["sword_a", "sword_b", "sword_c"]
const BARE := ["punch_a", "punch_b"]
const TUMBLES := ["roll", "leap_back", "leap_left", "leap_right"]
const BLENDS := 0.2
## How long they stand on guard after a blow, in seconds.
const WARY := 4.0

var does := "idle"
var struck := ""

var _figure: Node3D
var _tree: AnimationTree
var _shot: AnimationNodeOneShot
var _mount: Node3D
var _blows := -1
var _acts := -1
var _begun := -1
var _wary := 0.0
var _rolls := 0.0
## The way they roll, wherever they look meanwhile; NAN for a leap, which goes as they stand.
var _faces := NAN
## Whether they roll, and it is not seen yet which way.
var _tumbles := false


func _init(shape: String) -> void:
	_figure = Figures.person(shape)
	add_child(_figure)
	_tree = AnimationTree.new()
	_tree.tree_root = _makes()
	_figure.add_child(_tree)
	_tree.anim_player = NodePath("../AnimationPlayer")
	_tree.active = true


## `way` is how they go, in metres a second, and `one.step_way`, there only with a new message, how they went since the one before.
func follow(one: Dictionary, way: Vector3, dt: float) -> void:
	_wary -= dt
	_rolls -= dt
	_tree.active = not one.dead
	_figure.rotation.x = -PI / 2 if one.dead else 0.0
	_ride(one, way, dt)
	if one.dead:
		return
	if one.blows != _blows and _blows >= 0:
		_strike(one)
	_blows = one.blows
	# The step after the message that tells of a roll is the first that is of it, as on the page.
	if _tumbles and "step_way" in one:
		_tumbles = false
		_tumble(one.step_way, one.yaw)
	if one.acts != _acts and _acts >= 0:
		if one.act == "mine":
			_strike(one)
		elif one.act == "roll":
			_tumbles = true
	_acts = one.acts
	if one.begun != _begun and _begun >= 0 and one.does == "blow":
		_strike(one)
	_begun = one.begun
	_goes(one, way)


func _goes(one: Dictionary, way: Vector3) -> void:
	var flat := Vector2(way.x, way.z)
	var pace := flat.length()
	var ahead := Vector2(sin(global_rotation.y), cos(global_rotation.y))
	var on := flat.dot(ahead) / pace if pace > STILL else 1.0
	var left := flat.dot(Vector2(ahead.y, -ahead.x))
	var goes := "guard" if one.wards or one.does == "guard" or _wary > 0.0 else "idle"
	if one.rides:
		goes = "saddle"
	elif one.aloft:
		goes = "fall"
	elif pace > STILL:
		goes = "walk"
		if on > 0.7 and pace > (WALKS if does == "jog" else JOGS):
			goes = "jog"
		elif on < -0.7:
			goes = "step_back"
		elif on < 0.7:
			goes = "step_left" if left > 0.0 else "step_right"
	if goes != does:
		does = goes
		_tree["parameters/goes/transition_request"] = goes
	if goes in STRIDES:
		_tree["parameters/pace %s/scale" % goes] = maxf(0.5, pace / STRIDES[goes])
	# On the move the legs keep walking under a blow.
	if _rolls <= 0.0:
		_shot.filter_enabled = pace > STILL or one.rides
	if _rolls > 0.0 and not is_nan(_faces):
		_figure.global_rotation.y = _faces
	elif not one.rides:
		_figure.rotation.y = 0.0


func _strike(one: Dictionary) -> void:
	var all: Array = SWORD if one.armed or one.does == "blow" else BARE
	_wary = WARY
	_fire(all[one.step % all.size()] + (Figures.QUICK if one.quick else ""))


## Ahead they turn to it and roll, back or aside they leap as they stand.
func _tumble(way: Vector3, yaw: float) -> void:
	var flat := Vector2(way.x, way.z)
	var off := wrapf(atan2(flat.x, flat.y) - yaw, -PI, PI) if flat.length() > 0.1 else PI
	var kind := "roll"
	if absf(off) >= PI * 0.75 - 1e-3:
		kind = "leap_back"
	elif absf(off) > PI / 4 + 1e-3:
		kind = "leap_left" if off > 0.0 else "leap_right"
	_shot.filter_enabled = false
	_rolls = 0.95
	_faces = yaw + off if kind == "roll" else NAN
	_fire(kind)


func _fire(clip: String) -> void:
	struck = clip
	_tree["parameters/which/transition_request"] = clip
	_tree["parameters/shot/request"] = AnimationNodeOneShot.ONE_SHOT_REQUEST_FIRE


func _ride(one: Dictionary, way: Vector3, dt: float) -> void:
	if one.rides and not _mount:
		_mount = Mount.new()
		add_child(_mount)
	elif not one.rides and _mount:
		_mount.queue_free()
		_mount = null
		_figure.position = Vector3.ZERO
	if not _mount:
		return
	_mount.follow(way, dt)
	_figure.global_rotation.y = _mount.global_rotation.y
	var rig: Skeleton3D = _figure.get_node(Figures.BONES)
	var hips := rig.global_transform * rig.get_bone_global_pose(rig.find_bone("pelvis")).origin
	_figure.global_position += _mount.saddle() - hips


func _makes() -> AnimationNodeBlendTree:
	var tree := AnimationNodeBlendTree.new()
	var goes := AnimationNodeTransition.new()
	goes.xfade_time = BLENDS
	tree.add_node("goes", goes)
	for name: String in STANDS + STRIDES.keys():
		var from := _clip(tree, name)
		if name in STRIDES:
			tree.add_node("pace " + name, AnimationNodeTimeScale.new())
			tree.connect_node("pace " + name, 0, from)
			from = "pace " + name
		_plug(tree, goes, "goes", name, from)
	var which := AnimationNodeTransition.new()
	tree.add_node("which", which)
	for name: String in SWORD + BARE + _quick(SWORD + BARE) + TUMBLES:
		_plug(tree, which, "which", name, _clip(tree, name))
	_shot = AnimationNodeOneShot.new()
	_shot.fadein_time = 0.1
	_shot.fadeout_time = 0.25
	var rig: Skeleton3D = _figure.get_node(Figures.BONES)
	for i in rig.get_bone_count():
		if _upper(rig, i):
			_shot.set_filter_path(NodePath("%s:%s" % [Figures.BONES, rig.get_bone_name(i)]), true)
	tree.add_node("shot", _shot)
	tree.connect_node("shot", 0, "goes")
	tree.connect_node("shot", 1, "which")
	tree.connect_node("output", 0, "shot")
	return tree


func _quick(all: Array) -> Array:
	return all.map(func(name: String) -> String: return name + Figures.QUICK)


func _upper(rig: Skeleton3D, bone: int) -> bool:
	while bone >= 0:
		if rig.get_bone_name(bone) == "spine_01":
			return true
		bone = rig.get_bone_parent(bone)
	return false


func _clip(tree: AnimationNodeBlendTree, name: String) -> String:
	var clip := AnimationNodeAnimation.new()
	clip.animation = name
	tree.add_node("clip " + name, clip)
	return "clip " + name


func _plug(tree: AnimationNodeBlendTree, into: AnimationNodeTransition, called: String, name: String, from: String) -> void:
	into.add_input(name)
	tree.connect_node(called, into.get_input_count() - 1, from)
