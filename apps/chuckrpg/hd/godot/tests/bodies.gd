extends SceneTree
## Bodies do what the zone tells of them, with nothing drawn. `--posed=<file>` keeps the triangles they end in.

const Figures := preload("res://figures.gd")
const Person := preload("res://person.gd")
const Wolf := preload("res://wolf.gd")
const Company := preload("res://company.gd")
const STEP := 1.0 / 60.0

var posed := {}


func _initialize() -> void:
	_run.call_deferred()


func _run() -> void:
	if not Figures.here():
		print("NO MODELS")
		return quit()
	var why := _people()
	if not why:
		why = _wolves()
	if not why:
		why = _looks()
	for arg in OS.get_cmdline_user_args():
		if arg.begins_with("--posed="):
			FileAccess.open(arg.trim_prefix("--posed="), FileAccess.WRITE).store_string(JSON.stringify(posed))
	if why:
		printerr("FAILED: " + why)
	else:
		print("BODIES")
	quit(1 if why else 0)


func _one(with: Dictionary) -> Dictionary:
	var one := {
		"rides": false, "aloft": false, "dead": false, "wards": false, "armed": true, "blows": 0,
		"step": 0, "quick": false, "act": "", "acts": 0, "hurts": 0, "does": "", "begun": 0, "yaw": 0.0, "shape": "person", "kind": "player", "name": "", "foot": Vector3.ZERO,
	}
	one.merge(with, true)
	return one


func _people() -> String:
	var man := Person.new("person")
	root.add_child(man)
	_goes(man, _one({}), Vector3.ZERO, 1.0)
	var head := _bone(man, "head")
	if absf(head.y - 1.6) > 0.15 or absf(_bone(man, "foot_l").y) > 0.25:
		return "nobody stands: head at %s" % head
	_keep("stands", man)
	_goes(man, _one({}), Vector3(0, 0, 1.6), 1.0)
	if man.does != "walk" or _swings(man, "foot_l", Vector3(0, 0, 1.6)) < 0.3:
		return "a walk does not move the feet"
	_keep("walks", man)
	_goes(man, _one({}), Vector3(0, 0, 5.0), 1.0)
	if man.does != "jog":
		return "nobody jogs"
	_keep("jogs", man)
	_goes(man, _one({}), Vector3(0, 0, -1.6), 1.0)
	if man.does != "step_back":
		return "nobody steps back"
	_goes(man, _one({}), Vector3(1.6, 0, 0), 1.0)
	if man.does != "step_left":
		return "nobody steps aside to the left"
	_goes(man, _one({}), Vector3.ZERO, 1.0)
	var before := _bone(man, "hand_r")
	var blow := ZoneLink.blow()
	_goes(man, _one({"blows": 1}), Vector3.ZERO, blow.x * blow.z)
	if man.struck != "sword_a" or _bone(man, "hand_r").distance_to(before) < 0.3:
		return "a blow does not move the hand"
	if _bone(man, "hand_r").z < 0.3:
		return "a blow is not straight ahead when it lands: %s" % _bone(man, "hand_r")
	_keep("strikes", man)
	for quick: bool in [false, true]:
		var clip := "sword_b" + (Figures.QUICK if quick else "")
		var lands := blow.x * (blow.y / (blow.w if quick else 1.0) + blow.z - blow.y)
		var ahead := _reaches(man, clip)
		if absf(ahead - lands) > 0.12:
			return "%s is furthest ahead after %.2f s and lands after %.2f" % [clip, ahead, lands]
	_goes(man, _one({"blows": 2, "step": 1, "quick": true}), Vector3.ZERO, 0.1)
	if man.struck != "sword_b" + Figures.QUICK:
		return "a foe's second blow is %s" % man.struck
	_goes(man, _one({"blows": 1}), Vector3.ZERO, 0.1)
	_goes(man, _one({"blows": 1}), Vector3.ZERO, 6.0)
	if man.does != "idle":
		return "nobody lowers their guard"
	var acts := 0
	for pair: Array in [[Vector3(-4, 0, 0), "leap_right"], [Vector3(4, 0, -4), "leap_back"], [Vector3(4, 0, 4), "roll"], [Vector3.ZERO, "leap_back"]]:
		acts += 1
		_goes(man, _one({"blows": 1, "acts": acts, "act": "roll"}), Vector3.ZERO, STEP)
		_goes(man, _one({"blows": 1, "acts": acts, "act": "roll", "step_way": pair[0]}), Vector3.ZERO, STEP)
		if man.struck != pair[1]:
			return "a roll toward %s is a %s" % [pair[0], man.struck]
	_goes(man, _one({"blows": 1, "acts": acts}), Vector3.ZERO, 1.0)
	acts += 1
	_goes(man, _one({"blows": 1, "acts": acts, "act": "roll"}), Vector3.ZERO, STEP)
	_goes(man, _one({"blows": 1, "acts": acts, "act": "roll", "step_way": Vector3(2, 0, 4)}), Vector3.ZERO, STEP)
	man.rotation.y = 1.0
	_goes(man, _one({"blows": 1, "acts": acts, "yaw": 1.0}), Vector3.ZERO, 0.3)
	if absf(_faces(man) - atan2(2, 4)) > 0.05:
		return "one who looks round while they roll turns with it"
	man.rotation.y = 0.0
	_goes(man, _one({"blows": 1, "acts": acts}), Vector3.ZERO, 1.0)
	acts = 1
	_goes(man, _one({"blows": 1, "acts": 1, "rides": true}), Vector3(0, 0, 6.0), 2.0)
	var mount: Node3D = man._mount
	if mount.does != "Gallop" or _bone(man, "pelvis").distance_to(mount.saddle()) > 0.05:
		return "a rider is not in the saddle"
	man.rotation.y = 1.2
	_goes(man, _one({"blows": 1, "acts": 1, "rides": true, "yaw": 1.2}), Vector3(0, 0, 6.0), 1.0)
	if absf(_faces(man)) > 0.05:
		return "a rider who looks aside sits askew, by %.2f" % _faces(man)
	man.rotation.y = 0.0
	for part: MeshInstance3D in man.find_children("*", "MeshInstance3D", true, false):
		var paint := part.get_active_material(0)
		if part.name != "outline" and (paint.metallic > 0.0 if paint is BaseMaterial3D else part.name != "mane"):
			return "%s is painted as metal" % part.name
	_keep("rides", man)
	_goes(man, _one({"blows": 1, "acts": 1}), Vector3.ZERO, 1.0)
	if man._mount or absf(_bone(man, "head").y - head.y) > 0.1:
		return "a rider does not get off"
	var dead := Person.new("skeleton")
	root.add_child(dead)
	_goes(dead, _one({"wards": true}), Vector3.ZERO, 1.0)
	if dead.does != "guard":
		return "a skeleton does not stand on guard"
	_keep("bones", dead)
	_goes(dead, _one({"dead": true}), Vector3.ZERO, 0.5)
	if _bone(dead, "head").y > 0.5:
		return "the dead stand"
	return ""


func _wolves() -> String:
	var wolf := Wolf.new()
	root.add_child(wolf)
	for pair: Array in [["idle", "IdleBreathe", 0.0], ["walk", "Walk", 1.1], ["hunt", "Run", 5.0], ["hunt", "IdleAggressive", 0.0], ["bite", "Bite", 0.0]]:
		_goes(wolf, _one({"does": pair[0], "begun": hash(pair[1])}), Vector3(0, 0, pair[2]), 0.6)
		if wolf.does != pair[1]:
			return "a wolf's %s is %s" % [pair[0], wolf.does]
		if pair[1] == "Run":
			_keep("wolf", wolf)
	_goes(wolf, _one({"does": "dead", "dead": true, "begun": 9}), Vector3.ZERO, 3.0)
	if wolf.does != "Death" or _bone(wolf, "Wolf_-Head").y > 0.45:
		return "a dead wolf stands"
	var raised := Wolf.new()
	root.add_child(raised)
	_goes(raised, _one({"blows": 4}), Vector3.ZERO, 0.2)
	if raised.does != "IdleBreathe":
		return "a raised wolf first seen %s" % raised.does
	for pair: Array in [[0, "Bite"], [1, "JumpBite"]]:
		_goes(raised, _one({"blows": 5 + pair[0], "step": pair[0]}), Vector3.ZERO, 0.2)
		if raised.does != pair[1]:
			return "a raised wolf's bite is %s" % raised.does
		_goes(raised, _one({"blows": 5 + pair[0], "step": pair[0]}), Vector3.ZERO, 1.5)
		if raised.does != "IdleBreathe":
			return "a raised wolf bites on: %s" % raised.does
	return ""


func _looks() -> String:
	var link := ZoneLink.new()
	link.name = "Link"
	root.add_child(link)
	var company := Company.new()
	company.set_process(false)
	root.add_child(company)
	var body: Node3D = company._body()
	company._looks(body, _one({"name": ""}))
	company._looks(body, _one({"name": "ann", "shape": "wolf"}))
	if not body.get_node("Figure") is Wolf or body.get_node("Name").text != "ann":
		return "a look or a name heard late is not shown"
	for late: int in [0, 1]:
		var kind := _dodges(company, "dodger %d" % late, late)
		if kind != "roll":
			return "a roll ahead from a stand, %d messages after it is told of, is a %s" % [late, kind]
	for first: String in ["dead", "raised"]:
		var why := _rises(first)
		if why:
			return "with the %s wolf told of first, %s" % [first, why]
	return ""


## What is wrong with how a wolf is seen that somebody raises beside another dead one.
func _rises(first: String) -> String:
	var company := Company.new()
	company.set_process(false)
	root.add_child(company)
	var lies := _one({"key": "lies", "kind": "wolf", "shape": "wolf", "does": "dead", "dead": true, "begun": 3, "foot": Vector3(0.5, 0, 0)})
	var other: Dictionary = lies.merged({"key": "other", "foot": Vector3(-1, 0, 0)}, true)
	var raised := _one({"key": "raised", "kind": "ally", "shape": "wolf"})
	var both: Array[Dictionary] = [lies, other]
	var alone: Array[Dictionary] = [raised]
	var all: Array[Dictionary] = [lies, other, raised]
	company._shows(both if first == "dead" else alone, 0.0, STEP)
	for i in 3:
		company._shows(all, 0.0, STEP)
	if company.bodies.lies.visible or not company.bodies.raised.visible:
		return "it is seen twice"
	if not company.bodies.other.visible:
		return "the other dead one is gone"
	raised.foot = Vector3(30, 0, 0)
	for i in 120:
		company._shows(all, 0.0, STEP)
	if company.bodies.lies.visible or not company.bodies.other.visible:
		return "it is not right once it has walked off"
	company._shows(both, 0.0, STEP)
	if company.bodies.lies.visible:
		return "its body is back once it is gone"
	var none: Array[Dictionary] = []
	company._shows(none, 0.0, STEP)
	raised.foot = other.foot
	company._shows(all, 0.0, STEP)
	if company.bodies.lies.visible or not company.bodies.other.visible:
		return "it takes another body when it is seen again"
	lies.merge({"does": "idle", "dead": false, "begun": 4}, true)
	company._shows(all, 0.0, STEP)
	if not company.bodies.lies.visible:
		return "a new wolf in its place is not seen"
	return ""


## What is seen of one who stands and then rolls ahead, whose feet move so many messages after that is told of.
func _dodges(company: Node3D, key: String, late: int) -> String:
	for i in 40:
		var message := i / 4
		var gone := maxi(0, message - 5 - late + 1)
		var one := _one({"key": key, "name": "", "foot": Vector3(0, 0, gone * 0.3), "acts": int(message >= 5), "act": "roll"})
		var all: Array[Dictionary] = [one]
		company._shows(all, company._heard + (1.0 / 15.0 if i % 4 == 0 else 0.0), STEP)
	return company.bodies[key].get_node("Figure").struck


## Which way the figure is turned, whatever its clip does.
func _faces(man: Node3D) -> float:
	return man._figure.global_rotation.y


## When in a clip the right hand is furthest ahead of the hips, in seconds.
func _reaches(man: Node3D, clip: String) -> float:
	var player: AnimationPlayer = man.find_children("*", "AnimationPlayer", true, false)[0]
	var tree: AnimationTree = man.find_children("*", "AnimationTree", true, false)[0]
	tree.active = false
	player.play(clip)
	var best := [-INF, 0.0]
	for i in 120:
		player.seek(i * STEP, true)
		var ahead := (_bone(man, "hand_r") - _bone(man, "pelvis")).z
		if i * STEP < ZoneLink.blow().x and ahead > best[0]:
			best = [ahead, i * STEP]
	player.stop()
	tree.active = true
	return best[1]


func _goes(body: Node3D, one: Dictionary, way: Vector3, long: float) -> void:
	for i in ceili(long / STEP):
		_step(body, one, way)


func _step(body: Node3D, one: Dictionary, way: Vector3) -> void:
	body.follow(one, way, STEP)
	for mixer: AnimationMixer in body.find_children("*", "AnimationMixer", true, false):
		# A tree's own player only holds its clips.
		if mixer.active and not (mixer is AnimationPlayer and mixer.get_parent().has_node("AnimationTree")):
			mixer.callback_mode_process = AnimationMixer.ANIMATION_CALLBACK_MODE_PROCESS_MANUAL
			mixer.advance(STEP)


## How far a bone goes to and fro along z in a second.
func _swings(body: Node3D, bone: String, way: Vector3) -> float:
	var all: Array[float] = []
	for i in 60:
		_step(body, _one({}), way)
		all.append(_bone(body, bone).z)
	return all.max() - all.min()


func _rig(body: Node3D) -> Skeleton3D:
	return body.find_children("*", "Skeleton3D", true, false)[0]


func _bone(body: Node3D, name: String) -> Vector3:
	var rig := _rig(body)
	return rig.global_transform * rig.get_bone_global_pose(rig.find_bone(name)).origin


func _keep(name: String, body: Node3D) -> void:
	var corners := []
	for mesh: MeshInstance3D in body.find_children("*", "MeshInstance3D", true, false):
		if mesh.name == "outline":
			continue
		var rig: Skeleton3D = mesh.get_parent()
		var binds: Array[Transform3D] = []
		for i in mesh.skin.get_bind_count():
			var bone := mesh.skin.get_bind_bone(i)
			if bone < 0:
				bone = rig.find_bone(mesh.skin.get_bind_name(i))
			binds.append(rig.global_transform * rig.get_bone_global_pose(bone) * mesh.skin.get_bind_pose(i))
		var of := mesh.mesh.surface_get_arrays(0)
		var points: PackedVector3Array = of[Mesh.ARRAY_VERTEX]
		var uvs: PackedVector2Array = of[Mesh.ARRAY_TEX_UV]
		var wide: int = of[Mesh.ARRAY_BONES].size() / points.size()
		for i: int in of[Mesh.ARRAY_INDEX]:
			var at := Vector3.ZERO
			for k in wide:
				at += binds[of[Mesh.ARRAY_BONES][i * wide + k]] * points[i] * of[Mesh.ARRAY_WEIGHTS][i * wide + k]
			corners.append_array([at.x, at.y, at.z, uvs[i].x, uvs[i].y, mesh.name])
	posed[name] = corners
