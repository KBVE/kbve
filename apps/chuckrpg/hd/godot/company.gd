extends Node3D
## A plain body for each other player, foe and creature the zone tells of.

const TINTS := {"player": Color.STEEL_BLUE, "villager": Color.TAN, "wolf": Color.DIM_GRAY}
const FOE := Color.INDIAN_RED
const CATCHES := 12.0
const JUMPS := 6.0

var bodies := {}

@onready var link: ZoneLink = $"../Link"


func _process(dt: float) -> void:
	var here := {}
	for one: Dictionary in link.others():
		here[one.key] = true
		var fresh: bool = one.key not in bodies
		if fresh:
			bodies[one.key] = _body(one)
		var body: Node3D = bodies[one.key]
		var near := 1.0 - exp(-CATCHES * dt)
		if fresh or body.position.distance_to(one.foot) > JUMPS:
			near = 1.0
		body.position = body.position.lerp(one.foot, near)
		body.rotation.y = lerp_angle(body.rotation.y, one.yaw, near)
		body.rotation.x = -PI / 2 if one.dead else 0.0
	for key: String in bodies.keys():
		if key not in here:
			bodies[key].queue_free()
			bodies.erase(key)


func _body(one: Dictionary) -> Node3D:
	var low: bool = one.kind == "wolf"
	var body := Node3D.new()
	var paint := StandardMaterial3D.new()
	paint.albedo_color = TINTS.get(one.kind, FOE)
	var trunk := MeshInstance3D.new()
	trunk.mesh = CapsuleMesh.new()
	trunk.mesh.radius = 0.28
	trunk.mesh.height = 0.8 if low else 1.75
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
	if one.name:
		var label := Label3D.new()
		label.text = one.name
		label.billboard = BaseMaterial3D.BILLBOARD_ENABLED
		label.position.y = 2.1
		label.pixel_size = 0.004
		body.add_child(label)
	add_child(body)
	return body
