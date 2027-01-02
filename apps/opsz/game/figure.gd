class_name Figure
extends Node3D
## A person, as a flat picture that stands where they do.
##
## The picture is upright above their feet and lies along the ground below them, which the
## camera cannot tell from one that faces it. So walls hide it, and it hides others, as a body would.

const TURN := PI / 4
const TILT := PI / 6
const FADE := 0.16
## The way the light of main.tscn's Sun goes.
const SUN := Vector3(0.3164, -0.7513, -0.5792)
const LIE := 5.0
const SINK := 1.5
## How much nearer the camera a picture is than they are, for a curb not to hide their feet.
const BEFORE := 0.35
## How long they face whom they strike.
const FACES := 0.42

static var _shape: ArrayMesh
static var _shade: ArrayMesh

var yaw := 0.0
var layer := -1
var fallen := false
## Dead by a blow that is yet to land.
var doomed := false
## Whom they strike, or else the way they do, and for how long they face there.
var foe: Node3D
var toward := 0.0
var faces := 0.0
var male := false:
	set(value):
		male = value
		cast.set_male(layer, male)
var cast: Figures
var skin := MeshInstance3D.new()
var shade := MeshInstance3D.new()


static func make(among: Figures, paint: ShaderMaterial, dark: ShaderMaterial, look: int, scheme: int) -> Figure:
	var it := Figure.new()
	it.cast = among
	it.layer = among.enter(look)
	it.skin.visible = it.layer >= 0
	it.skin.mesh = _card()
	it.skin.material_override = paint
	it.skin.cast_shadow = GeometryInstance3D.SHADOW_CASTING_SETTING_OFF
	it.skin.rotation.y = TURN
	it.skin.set_instance_shader_parameter("layer", maxi(it.layer, 0))
	it.skin.set_instance_shader_parameter("scheme", scheme)
	it.add_child(it.skin)
	it.shade.mesh = _laid()
	it.shade.visible = it.skin.visible
	it.shade.material_override = dark
	it.shade.cast_shadow = GeometryInstance3D.SHADOW_CASTING_SETTING_OFF
	it.shade.set_instance_shader_parameter("layer", maxi(it.layer, 0))
	it.add_child(it.shade)
	return it


static func paint_for(among: Figures) -> ShaderMaterial:
	var paint := ShaderMaterial.new()
	paint.shader = preload("res://figure.gdshader")
	paint.set_shader_parameter("layers", among.layers())
	paint.set_shader_parameter("palette", ImageTexture.create_from_image(Figures.palette()))
	paint.set_shader_parameter("faces", ImageTexture.create_from_image(Figures.face_palette()))
	paint.set_shader_parameter("side", Figures.face_side())
	paint.set_shader_parameter("finer", Figures.finer())
	paint.set_shader_parameter("cell", Figures.cell())
	return paint


static func shadow_for(among: Figures) -> ShaderMaterial:
	var dark := ShaderMaterial.new()
	dark.shader = preload("res://shadow.gdshader")
	dark.set_shader_parameter("layers", among.layers())
	dark.set_shader_parameter("cell", Figures.cell())
	dark.set_shader_parameter("foot", Figures.foot())
	dark.set_shader_parameter("ground", _ground())
	dark.set_shader_parameter("sun", SUN)
	dark.set_shader_parameter("metre", Vector2(cos(TILT), 1.0) * Figures.pixels_per_metre())
	return dark


static func hidden_for(among: Figures) -> ShaderMaterial:
	var glow := ShaderMaterial.new()
	glow.shader = preload("res://hidden.gdshader")
	glow.render_priority = 1
	glow.set_shader_parameter("layers", among.layers())
	glow.set_shader_parameter("cell", Figures.cell())
	return glow


func show_hidden(glow: ShaderMaterial) -> void:
	var trace := MeshInstance3D.new()
	trace.mesh = _card()
	trace.material_override = glow
	trace.cast_shadow = GeometryInstance3D.SHADOW_CASTING_SETTING_OFF
	trace.set_instance_shader_parameter("layer", maxi(layer, 0))
	skin.add_child(trace)


## The nearest place to `at` on the grid of the picture, whose pixels are as large as the art's.
static func snap(at: Vector3, view: Basis) -> Vector3:
	var metre := Figures.pixels_per_metre()
	var off := Vector2(at.dot(view.x), at.dot(view.y))
	var by := (off * metre).round() / metre - off
	return at + view.x * by.x + view.y * by.y


func strike(at: Node3D) -> void:
	foe = at
	toward = yaw
	faces = FACES
	cast.strike(layer)


func lands() -> float:
	return cast.lands(layer)


func bite() -> void:
	cast.bite(layer)


## Takes a blow that pushes them `way`.
func hit(way: Vector3) -> void:
	cast.hit(layer, way)
	var fade := create_tween()
	fade.tween_method(
		func(much: float) -> void: skin.set_instance_shader_parameter("flash", much), 0.9, 0.0, FADE
	)


## Falls, lies a while, and is gone.
func fall() -> void:
	if fallen:
		return
	fallen = true
	cast.fall(layer)
	# Whoever lies down has hardly any height to cast a shadow with.
	var fade := create_tween()
	fade.tween_method(
		func(much: float) -> void: shade.set_instance_shader_parameter("much", much), 1.0, 0.25, Figures.fall_time()
	)
	var end := create_tween()
	end.tween_interval(Figures.fall_time() + LIE)
	end.tween_property(self, "position:y", -1.0, SINK)
	end.tween_callback(queue_free)


func _process(dt: float) -> void:
	var eye := get_viewport().get_camera_3d()
	var seen := not eye or eye.is_position_in_frustum(position) or eye.is_position_in_frustum(position + Vector3.UP * 1.8)
	faces -= dt
	if faces > 0.0 and is_instance_valid(foe):
		var off := foe.position - position
		if Vector2(off.x, off.z).length() > 0.05:
			toward = atan2(off.x, off.z)
	cast.step(layer, dt, position, toward if faces > 0.0 else yaw, seen)
	var at := cast.stood(layer)
	at.y = position.y
	skin.visible = cast.pictured(layer)
	shade.visible = skin.visible
	shade.position = at - position
	if eye:
		skin.position = snap(at, eye.basis) - position + eye.basis.z * BEFORE
	if seen:
		shade.set_instance_shader_parameter("soles", cast.soles(layer))


func _exit_tree() -> void:
	cast.leave(layer)


## The ground a pixel to the right in the picture goes over, and then a pixel down. Of each, how high a
## body would have to be for its shadow to come as far along the light, and then how far it is across it.
static func _ground() -> Vector4:
	var away := Vector3(SUN.x, 0, SUN.z) / -SUN.y
	var across := Vector3(-away.z, 0, away.x).normalized()
	var right := Vector3(cos(TURN), 0, -sin(TURN))
	var down := Vector3(sin(TURN), 0, cos(TURN)) / sin(TILT)
	var along := away / away.length_squared() * cos(TILT)
	return Vector4(right.dot(along), right.dot(across), down.dot(along), down.dot(across))


## All the room that a shadow may fall in: as far along the light as a picture is high, and as high.
static func _laid() -> ArrayMesh:
	if _shade:
		return _shade
	var cell := Figures.cell()
	var foot := Figures.foot()
	var metre := Figures.pixels_per_metre()
	var away := Vector3(SUN.x, 0, SUN.z) / -SUN.y
	var across := Vector3(-away.z, 0, away.x).normalized()
	var top := foot.y / metre / cos(TILT)
	var near := (cell.y - foot.y) / metre / cos(TILT)
	var box := BoxMesh.new()
	box.size = Vector3(cell.x / metre, top + 0.1, (top + near) * away.length())
	var middle := away * (top - near) / 2.0 + Vector3.UP * (top - 0.1) / 2.0
	middle += across * (cell.x / 2.0 - foot.x) / metre
	var make_it := SurfaceTool.new()
	make_it.append_from(box, 0, Transform3D(Basis(Vector3.UP.cross(away.normalized()), Vector3.UP, away.normalized()), middle))
	_shade = make_it.commit()
	return _shade


static func _card() -> ArrayMesh:
	if _shape:
		return _shape
	var cell := Figures.cell()
	var foot := Figures.foot()
	var metre := Figures.pixels_per_metre()
	var left := -foot.x / metre
	var right := (cell.x - foot.x) / metre
	var top := foot.y / metre / cos(TILT)
	var near := (cell.y - foot.y) / metre / sin(TILT)
	var split := foot.y / cell.y
	# Off the ground, and as much nearer as leaves it where it is in the picture.
	var lift := Vector3(0, 0.02, 0.02 / tan(TILT))
	var make_it := SurfaceTool.new()
	make_it.begin(Mesh.PRIMITIVE_TRIANGLE_STRIP)
	for edge: Array in [[top, 0.0, 0.0], [0.0, 0.0, split], [0.0, near, 1.0]]:
		for side: Array in [[left, 0.0], [right, 1.0]]:
			make_it.set_uv(Vector2(side[1], edge[2]))
			make_it.add_vertex(Vector3(side[0], edge[0], edge[1]) + lift)
	_shape = make_it.commit()
	return _shape
