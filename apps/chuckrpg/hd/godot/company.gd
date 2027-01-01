extends Node3D
## A body for each other player, whoever goes with them, and each foe and creature the zone tells of.

const Figures := preload("res://figures.gd")
const Person := preload("res://person.gd")
const Wolf := preload("res://wolf.gd")

const TINTS := {"player": Color.STEEL_BLUE, "ally": Color.CORNFLOWER_BLUE, "villager": Color.TAN, "wolf": Color.DIM_GRAY}
const FOE := Color.INDIAN_RED
const CATCHES := 12.0
const JUMPS := 6.0
## Further than this between two messages nobody went, in metres: they were put there.
const PUT := 4.0
## How near a dead wolf lies to be the one a companion was raised from, in metres, as `LAY` in `../../game/src/risen.ts`.
const LAY := 1.6
## For how long after it is first seen that body may still be told of, in seconds.
const LATE := 1.0
## In bed, or in a house that is not drawn yet.
const UNSEEN := ["abed", "hide"]

var bodies := {}

var _ways := {}
## Where the last message had each, and when that was.
var _feet := {}
var _heard := 0.0
## Where each raised wolf was first seen, and for how long its body is still looked for.
var _rose := {}
## The dead wolves that were raised, with the `begun` of that death and who was raised from them: the zone goes on telling of them,
## and does so again of one that was out of sight.
var _taken := {}

@onready var link: ZoneLink = $"../Link"
@onready var _modelled := Figures.here()


func _process(dt: float) -> void:
	_shows(link.others(), link.heard(), dt)


## `heard` is when `all` was so, in the zone's seconds.
func _shows(all: Array[Dictionary], heard: float, dt: float) -> void:
	var here := {}
	_raises(all, dt)
	var since := heard - _heard
	_heard = heard
	for one: Dictionary in all:
		here[one.key] = true
		var fresh: bool = one.key not in bodies
		if fresh:
			bodies[one.key] = _body()
			_ways[one.key] = Vector3.ZERO
		var body: Node3D = bodies[one.key]
		_looks(body, one)
		var near := 1.0 - exp(-CATCHES * dt)
		if fresh or body.position.distance_to(one.foot) > JUMPS:
			near = 1.0
		var was := body.position
		body.position = was.lerp(one.foot, near)
		body.rotation.y = lerp_angle(body.rotation.y, one.yaw, near)
		body.visible = one.does not in UNSEEN and not _takes(one)
		var way: Vector3 = Vector3.ZERO if near == 1.0 else (body.position - was) / maxf(dt, 1e-3)
		_ways[one.key] = _ways[one.key].lerp(way, near)
		if since > 0.0:
			var step: Vector3 = one.foot - _feet.get(one.key, one.foot)
			one.step_way = step / since if step.length() < PUT else Vector3.ZERO
			_feet[one.key] = one.foot
		if _modelled:
			body.get_node("Figure").follow(one, _ways[one.key], dt)
		else:
			body.rotation.x = -PI / 2 if one.dead else 0.0
	for key: String in bodies.keys():
		if key not in here:
			bodies[key].queue_free()
			bodies.erase(key)
			_ways.erase(key)
			_feet.erase(key)
	for key: String in _rose.keys():
		if key not in here:
			_rose.erase(key)


## Finds for each raised wolf the body it got up from, near where it was first seen.
func _raises(all: Array[Dictionary], dt: float) -> void:
	for one in all:
		if one.key in _taken and not _takes(one):
			_taken.erase(one.key)
	for one in all:
		if one.kind != "ally" or one.shape != "wolf":
			continue
		var rose: Dictionary = _rose.get_or_add(one.key, {"foot": one.foot, "left": LATE})
		if rose.left <= 0.0 or _taken.values().any(func(took: Dictionary) -> bool: return took.by == one.key):
			continue
		rose.left -= dt
		var best := LAY
		var of := {}
		for lies in all:
			var far := Vector2(lies.foot.x - rose.foot.x, lies.foot.z - rose.foot.z).length()
			if lies.kind == "wolf" and lies.dead and far < best and lies.key not in _taken:
				best = far
				of = lies
		if of:
			_taken[of.key] = {"begun": of.begun, "by": one.key}
			rose.left = 0.0


## Whether it is a body that somebody was raised from.
func _takes(one: Dictionary) -> bool:
	return one.key in _taken and _taken[one.key].begun == one.begun


func _body() -> Node3D:
	var body := Node3D.new()
	var label := Label3D.new()
	label.name = "Name"
	label.billboard = BaseMaterial3D.BILLBOARD_ENABLED
	label.position.y = 2.1
	label.pixel_size = 0.004
	body.add_child(label)
	add_child(body)
	return body


## A name or whose body it is may be heard after they are first seen.
func _looks(body: Node3D, one: Dictionary) -> void:
	body.get_node("Name").text = one.name
	if body.get_meta("shape", "") == one.shape:
		return
	body.set_meta("shape", one.shape)
	if body.has_node("Figure"):
		body.get_node("Figure").free()
	var figure: Node3D
	if not _modelled:
		figure = _plain(one)
	elif one.shape == "wolf":
		figure = Wolf.new()
	else:
		figure = Person.new(one.shape)
	figure.name = "Figure"
	body.add_child(figure)


func _plain(one: Dictionary) -> Node3D:
	var body := Node3D.new()
	var paint := StandardMaterial3D.new()
	paint.albedo_color = TINTS.get(one.kind, FOE)
	var trunk := MeshInstance3D.new()
	trunk.mesh = CapsuleMesh.new()
	trunk.mesh.radius = 0.28
	trunk.mesh.height = 0.8 if one.shape == "wolf" else 1.75
	trunk.mesh.material = paint
	trunk.position.y = trunk.mesh.height / 2
	body.add_child(trunk)
	# Which way it faces: +z at a yaw of 0.
	var nose := MeshInstance3D.new()
	nose.mesh = BoxMesh.new()
	nose.mesh.size = Vector3(0.12, 0.12, 0.3)
	nose.mesh.material = paint
	nose.position = Vector3(0, trunk.mesh.height * 0.85, 0.3)
	body.add_child(nose)
	return body
