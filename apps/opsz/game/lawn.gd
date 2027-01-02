class_name TownLawn
extends Node3D

const CHUNK := 8
const KINDS := 3
const TUFTS := 26
const FACING := PI / 4
const MARGIN := 0.07
const SEED := 4711

var paint := ShaderMaterial.new()


func grow(bare: Callable) -> void:
	paint.shader = preload("res://grass_wind.gdshader")
	var meshes: Array[ArrayMesh] = []
	for kind in KINDS:
		meshes.append(_tuft(kind))
	var thick := _noise(0.09, 1)
	var tall := _noise(0.16, 2)
	var size: Vector2i = TownMap.size()
	for top in range(0, size.y, CHUNK):
		for left in range(0, size.x, CHUNK):
			_chunk(Rect2i(left, top, CHUNK, CHUNK).intersection(Rect2i(Vector2i.ZERO, size)), meshes, thick, tall, bare)


func _noise(often: float, salt: int) -> FastNoiseLite:
	var noise := FastNoiseLite.new()
	noise.seed = SEED + salt
	noise.frequency = often
	noise.fractal_octaves = 3
	return noise


func _chunk(room: Rect2i, meshes: Array[ArrayMesh], thick: FastNoiseLite, tall: FastNoiseLite, bare: Callable) -> void:
	var dice := RandomNumberGenerator.new()
	dice.seed = hash(room.position) + SEED
	var places: Array[PackedFloat32Array] = []
	for kind in KINDS:
		places.append(PackedFloat32Array())
	var open: Dictionary[Vector2i, bool] = {}
	for i in room.get_area() * TUFTS:
		var at := Vector2(
			room.position.x - 0.5 + dice.randf() * room.size.x, room.position.y - 0.5 + dice.randf() * room.size.y
		)
		var chance := dice.randf()
		var turn := FACING + dice.randf_range(-0.6, 0.6)
		var wide := dice.randf_range(0.8, 1.25) * (-1.0 if dice.randf() < 0.5 else 1.0)
		var high := dice.randf_range(0.7, 1.2)
		if chance > 0.85 + thick.get_noise_2dv(at) * 1.1 or not _grows(at, open, bare):
			continue
		high *= lerpf(0.95, 2.2, smoothstep(-0.1, 0.45, tall.get_noise_2dv(at)))
		var c := cos(turn) * wide
		var s := sin(turn) * wide
		places[dice.randi() % KINDS].append_array([
			c, 0.0, s, at.x,
			0.0, high, 0.0, 0.0,
			-s, 0.0, c, at.y,
		])
	for kind in KINDS:
		if places[kind].is_empty():
			continue
		var many := MultiMesh.new()
		many.transform_format = MultiMesh.TRANSFORM_3D
		many.mesh = meshes[kind]
		many.instance_count = places[kind].size() / 12
		many.buffer = places[kind]
		var shown := MultiMeshInstance3D.new()
		shown.multimesh = many
		shown.cast_shadow = GeometryInstance3D.SHADOW_CASTING_SETTING_OFF
		add_child(shown)


func _grows(at: Vector2, open: Dictionary[Vector2i, bool], bare: Callable) -> bool:
	for off: Vector2 in [Vector2(-MARGIN, -MARGIN), Vector2(MARGIN, -MARGIN), Vector2(-MARGIN, MARGIN), Vector2(MARGIN, MARGIN)]:
		var tile := Vector2i((at + off).round())
		if tile not in open:
			open[tile] = TownMap.cell(tile) == 0 and not bare.call(tile)
		if not open[tile]:
			return false
	return true


func _tuft(kind: int) -> ArrayMesh:
	var dice := RandomNumberGenerator.new()
	dice.seed = SEED + kind * 13
	var make_it := SurfaceTool.new()
	make_it.begin(Mesh.PRIMITIVE_TRIANGLES)
	for blade in 7:
		var own := (blade + 0.5) / 7.0
		var root := Vector3((own - 0.5) * 0.2 + dice.randf_range(-0.02, 0.02), 0.0, dice.randf_range(-0.07, 0.07))
		var high := dice.randf_range(0.07, 0.15)
		var half := dice.randf_range(0.009, 0.014)
		var lean := (own - 0.5) * 0.09 + dice.randf_range(-0.035, 0.035)
		var middle := root + Vector3(lean * 0.35, high * 0.6, 0.0)
		var tip := root + Vector3(lean, high, 0.0)
		var side := Vector3(half, 0, 0)
		for point: Array in [
			[root - side, 0.0], [root + side, 0.0], [middle - side * 0.75, 0.6],
			[root + side, 0.0], [middle + side * 0.75, 0.6], [middle - side * 0.75, 0.6],
			[middle - side * 0.75, 0.6], [middle + side * 0.75, 0.6], [tip, 1.0],
		]:
			make_it.set_uv(Vector2(own, point[1]))
			make_it.add_vertex(point[0])
	make_it.set_material(paint)
	return make_it.commit()
