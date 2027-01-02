extends Node3D
## Everyone about: a Figure for each person, and a plain box for each bot.

## The player's blade has come to someone.
signal met(id: int)

## The color schemes of each kind of person: the first, and how many.
const PEOPLE := {"player": [0, 3], "zombie": [3, 3], "skeleton": [3, 3]}
const FOES: Array[String] = ["zombie", "skeleton"]
const TALL := 1.7
const BOTS := {
	"bot": {color = Color(0.95, 0.72, 0.2), tall = 0.7, wide = 0.28},
	"wild-bot": {color = Color(0.8, 0.3, 0.75), tall = 0.7, wide = 0.28},
}
## How fast a bot is brought along to where it is said to be, at the least.
const PACE := 3.2
const JUMP := 3.0
## How far off its middle a blade still meets a body, and seconds that one goes on to as it comes through.
const TOUCH := 0.45
const THROUGH := 0.1
const STRIKES := 1.9
const NOBODY := -2
const FLASH := 0.12
const TURNING := 14.0
## How closely a person keeps to where they are said to be. Less rounds their corners off more.
const FOLLOW := 9.0
## The most pictures of people made in one frame.
const PAINT := 48

var bodies: Dictionary[int, Node3D] = {}
var me: Node3D
var was := Vector3.ZERO
## Blows the server has told of, which are not seen to land yet.
var coming: Array[Dictionary] = []
## Whom the player's blow under way is for, or -1 if for nobody, and whom the last one met.
var aimed := NOBODY
var through := 0.0
var felt := NOBODY
var cast := Figures.new()
var paint := Figure.paint_for(cast)
var dark := Figure.shadow_for(cast)


func show_all(others: Array, foot: Vector3, dt: float) -> void:
	cast.collect()
	if not me:
		me = _body("player", "", 0)
		me.show_hidden(Figure.hidden_for(cast))
		cast.keep_close(me.layer)
		me.position = foot
		was = foot
	if foot.distance_to(was) > 0.005:
		_turn(me, atan2(foot.x - was.x, foot.z - was.z), 1.0)
	me.position = foot
	was = foot
	var here: Dictionary[int, bool] = {}
	for one: Dictionary in others:
		if one.kind not in PEOPLE and one.kind not in BOTS:
			continue
		here[one.id] = true
		var body: Node3D = bodies.get(one.id)
		if body and body.get_meta("kind") != one.kind:
			body.queue_free()
			body = null
		if not body:
			body = _body(one.kind, one.name, one.id)
			body.position = one.foot
			bodies[one.id] = body
		var off: float = body.position.distance_to(one.foot)
		if off > JUMP:
			body.position = one.foot
		elif body is Figure:
			var went: Vector3 = (one.foot - body.position) * (1.0 - exp(-FOLLOW * dt))
			body.position += went
			body.yaw = atan2(went.x, went.z) if off > 0.25 else one.yaw
		else:
			body.position = body.position.move_toward(one.foot, maxf(PACE, off * 6.0) * dt)
			_turn(body, one.yaw, minf(dt * TURNING, 1.0))
	for id: int in bodies.keys():
		if id not in here:
			if not (bodies[id] is Figure and (bodies[id].fallen or bodies[id].doomed)):
				bodies[id].queue_free()
			bodies.erase(id)
	if aimed != NOBODY and me.lands() <= 0.0:
		_meet()
		through += dt
		if through > THROUGH:
			aimed = NOBODY
	var due := coming
	coming = []
	for one: Dictionary in due:
		one.wait -= dt
		if one.wait > 0.0:
			coming.append(one)
		else:
			_land(one)
	# Once everyone has made their step, or their pictures would be a moment behind where they are.
	cast.paint.call_deferred(PAINT)


func clear() -> void:
	for body: Node3D in bodies.values():
		body.queue_free()
	bodies.clear()
	for one: Dictionary in coming:
		if is_instance_valid(one.body):
			one.body.queue_free()
	coming.clear()
	aimed = NOBODY
	felt = NOBODY
	if me:
		me.queue_free()
		me = null


func change_me() -> void:
	if me:
		me.male = not me.male


func in_reach(id: int, reach: float) -> bool:
	if not me or id not in bodies:
		return false
	var off := bodies[id].position - me.position
	return absf(off.y) < TownMap.storey_height() * 0.5 and Vector2(off.x, off.z).length() < reach and TownMap.sees(me.position, bodies[id].position)


## How far the player's blade is from someone's middle.
func _off_blade(id: int) -> float:
	var tip := me.cast.tip(me.layer) as Vector3
	var blade := Vector2(tip.x, tip.z)
	var off := bodies[id].position - me.position
	var to := Vector2(off.x, off.z)
	return to.distance_to(Geometry2D.get_closest_point_to_segment(to, Vector2.ZERO, blade))


## The blade meets whom the blow is for if it is at them, or else whoever it is nearest to.
func _meet() -> void:
	var at := -1
	var near := TOUCH
	for id: int in bodies:
		var body := bodies[id]
		if body.get_meta("kind") not in FOES or body.doomed or not in_reach(id, STRIKES):
			continue
		var off := 0.0 if id == aimed and _off_blade(id) < TOUCH else _off_blade(id)
		if off < near:
			near = off
			at = id
	if at < 0:
		return
	aimed = NOBODY
	felt = at
	me.bite()
	bodies[at].hit(bodies[at].position - me.position)
	met.emit(at)


func nearest(kinds: Array, to: Vector3, reach: float) -> int:
	var found := -1
	for id: int in bodies:
		var body := bodies[id]
		if absf(body.position.y - to.y) >= TownMap.storey_height() * 0.5:
			continue
		var off := Vector2(body.position.x - to.x, body.position.z - to.z).length()
		if body is Figure and body.doomed:
			continue
		if body.get_meta("kind") in kinds and off < reach:
			reach = off
			found = id
	return found


## Whom a blow would go to: the nearest who can be struck, or else the nearest about.
func foe(reach: float) -> int:
	if not me:
		return -1
	var found := -1
	var near := reach
	for id: int in bodies:
		var body := bodies[id]
		if body.get_meta("kind") not in FOES or body.doomed or not in_reach(id, near):
			continue
		near = Vector2(body.position.x - me.position.x, body.position.z - me.position.z).length()
		found = id
	return found if found >= 0 else nearest(FOES, me.position, reach)


func struck(blow: Dictionary) -> void:
	var from: Node3D = me if blow.mine else bodies.get(blow.attacker)
	var body: Node3D = me if blow.me else bodies.get(blow.target)
	if from is Figure and not blow.mine:
		from.strike(body)
	if not body:
		return
	if body is Figure and blow.died and not blow.me:
		body.doomed = true
	blow.body = body
	blow.from = from
	blow.wait = from.lands() if from is Figure else 0.0
	# They were seen to take it when the blade met them.
	blow.felt = blow.mine and blow.target == felt
	if blow.felt:
		felt = NOBODY
	coming.append(blow)


## What blows that are not seen to land yet have taken from the player.
func owed() -> int:
	var sum := 0
	for one: Dictionary in coming:
		sum += one.dmg if one.me else 0
	return sum


func _land(blow: Dictionary) -> void:
	if not is_instance_valid(blow.body):
		return
	var body: Node3D = blow.body
	if not blow.felt and is_instance_valid(blow.from) and blow.from is Figure:
		blow.from.bite()
	if body is Figure:
		var way := Vector3.ZERO
		if is_instance_valid(blow.from):
			way = body.position - blow.from.position
		if not blow.felt:
			body.hit(way)
		if blow.died and not blow.me:
			body.fall()
	else:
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


## Whether the player is in a blow.
func striking() -> bool:
	return me != null and me.faces > 0.0


## Strikes at someone, or at nobody and the way of `to`.
func swing(at: int, to := Vector3.INF) -> void:
	if not me:
		return
	if at < 0 and to.is_finite():
		me.yaw = atan2(to.x - me.position.x, to.z - me.position.z)
	me.strike(bodies.get(at))
	aimed = at
	through = 0.0


func _turn(body: Node3D, yaw: float, much: float) -> void:
	if body is Figure:
		body.yaw = lerp_angle(body.yaw, yaw, much)
	else:
		body.rotation.y = lerp_angle(body.rotation.y, yaw, much)


func _body(kind: String, called: String, id: int) -> Node3D:
	var body: Node3D
	var tall := TALL
	if kind in PEOPLE:
		var schemes: Array = PEOPLE[kind]
		var which: int = {"player": Figures.OPERATIVE, "zombie": Figures.ZOMBIE, "skeleton": Figures.SKELETON}[kind]
		body = Figure.make(cast, paint, dark, which, schemes[0] + posmod(id, schemes[1]))
		# The server does not know this of anyone yet, so others are as their number has it.
		body.male = floori(id / 3.0) % 2 == 1
	else:
		tall = BOTS[kind].tall
		body = _bot(BOTS[kind])
	body.set_meta("kind", kind)
	if called:
		var label := Label3D.new()
		label.text = called
		label.billboard = BaseMaterial3D.BILLBOARD_ENABLED
		label.font_size = 40
		label.outline_size = 12
		label.position.y = tall + 0.4
		body.add_child(label)
	add_child(body)
	return body


func _bot(look: Dictionary) -> Node3D:
	var skin := StandardMaterial3D.new()
	skin.albedo_color = look.color
	skin.roughness = 0.8
	var body := Node3D.new()
	body.set_meta("skin", skin)
	for part: Array in [
		[Vector3(look.wide * 2.0, look.tall * 0.6, look.tall * 1.2), Vector3(0, look.tall / 2.0, 0)],
		[Vector3(0.16, 0.14, 0.2), Vector3(0, look.tall * 0.82, look.wide + 0.08)],
	]:
		var box := BoxMesh.new()
		box.size = part[0]
		var shape := MeshInstance3D.new()
		shape.mesh = box
		shape.material_override = skin
		shape.position = part[1]
		body.add_child(shape)
	return body
