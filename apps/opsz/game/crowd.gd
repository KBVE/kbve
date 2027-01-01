extends Node3D
## A plain body for everyone about.

const LOOKS := {
	"player": {color = Color(0.3, 0.55, 0.85), tall = 1.7, wide = 0.3},
	"zombie": {color = Color(0.42, 0.55, 0.32), tall = 1.6, wide = 0.3},
	"bot": {color = Color(0.95, 0.72, 0.2), tall = 0.7, wide = 0.28},
	"wild-bot": {color = Color(0.8, 0.3, 0.75), tall = 0.7, wide = 0.28},
}
## The server tells of whole tiles at a walk, so a body is brought along at about that pace.
const PACE := 3.2
const JUMP := 3.0
const FLASH := 0.12

var bodies: Dictionary[int, Node3D] = {}
var me: Node3D
var was := Vector3.ZERO


func show_all(others: Array, foot: Vector3, dt: float) -> void:
	if not me:
		me = _body("player", "")
		me.position = foot
		was = foot
	if foot.distance_to(was) > 0.005:
		me.rotation.y = atan2(foot.x - was.x, foot.z - was.z)
	me.position = foot
	was = foot
	var here: Dictionary[int, bool] = {}
	for one: Dictionary in others:
		if one.kind not in LOOKS:
			continue
		here[one.id] = true
		var body: Node3D = bodies.get(one.id)
		if body and body.get_meta("kind") != one.kind:
			body.queue_free()
			body = null
		if not body:
			body = _body(one.kind, one.name)
			body.position = one.foot
			bodies[one.id] = body
		var off: float = body.position.distance_to(one.foot)
		if off > JUMP:
			body.position = one.foot
		else:
			body.position = body.position.move_toward(one.foot, maxf(PACE, off * 6.0) * dt)
		body.rotation.y = lerp_angle(body.rotation.y, one.yaw, minf(dt * 12.0, 1.0))
	for id: int in bodies.keys():
		if id not in here:
			bodies[id].queue_free()
			bodies.erase(id)


func clear() -> void:
	for body: Node3D in bodies.values():
		body.queue_free()
	bodies.clear()
	if me:
		me.queue_free()
		me = null


func nearest(kind: String, to: Vector3, reach: float) -> int:
	var found := -1
	for id: int in bodies:
		var body := bodies[id]
		var off := Vector2(body.position.x - to.x, body.position.z - to.z).length()
		if body.get_meta("kind") == kind and off < reach:
			reach = off
			found = id
	return found


func struck(blow: Dictionary) -> void:
	var body: Node3D = me if blow.me else bodies.get(blow.target)
	if not body:
		return
	var skin: StandardMaterial3D = body.get_meta("skin")
	skin.emission_enabled = true
	skin.emission = Color(1, 0.2, 0.1)
	var fade := body.create_tween()
	fade.tween_property(skin, "emission_energy_multiplier", 0.0, FLASH).from(2.0)
	var word := Label3D.new()
	word.text = str(blow.dmg)
	word.billboard = BaseMaterial3D.BILLBOARD_ENABLED
	word.font_size = 64
	word.outline_size = 16
	word.no_depth_test = true
	word.position = body.position + Vector3.UP * 2.0
	add_child(word)
	var rise := word.create_tween()
	rise.tween_property(word, "position:y", word.position.y + 0.8, 0.5)
	rise.tween_callback(word.queue_free)


func swing() -> void:
	if me:
		var lunge: Node3D = me.get_child(0)
		var go := lunge.create_tween()
		go.tween_property(lunge, "position:z", 0.35, 0.07)
		go.tween_property(lunge, "position:z", 0.0, 0.12)


func _body(kind: String, called: String) -> Node3D:
	var look: Dictionary = LOOKS[kind]
	var skin := StandardMaterial3D.new()
	skin.albedo_color = look.color
	skin.roughness = 0.8
	var body := Node3D.new()
	body.set_meta("kind", kind)
	body.set_meta("skin", skin)
	var figure := Node3D.new()
	body.add_child(figure)
	var trunk := MeshInstance3D.new()
	if kind in ["bot", "wild-bot"]:
		var hull := BoxMesh.new()
		hull.size = Vector3(look.wide * 2.0, look.tall * 0.6, look.tall * 1.2)
		trunk.mesh = hull
	else:
		var flesh := CapsuleMesh.new()
		flesh.radius = look.wide
		flesh.height = look.tall
		trunk.mesh = flesh
	trunk.position.y = look.tall / 2.0
	trunk.material_override = skin
	figure.add_child(trunk)
	var nose := MeshInstance3D.new()
	var snout := BoxMesh.new()
	snout.size = Vector3(0.16, 0.14, 0.2)
	nose.mesh = snout
	nose.material_override = skin
	nose.position = Vector3(0, look.tall * 0.82, look.wide + 0.08)
	figure.add_child(nose)
	if called:
		var label := Label3D.new()
		label.text = called
		label.billboard = BaseMaterial3D.BILLBOARD_ENABLED
		label.font_size = 40
		label.outline_size = 12
		label.position.y = look.tall + 0.4
		body.add_child(label)
	add_child(body)
	return body
