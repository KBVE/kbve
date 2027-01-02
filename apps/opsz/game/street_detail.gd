extends Node3D
## Low scenery that never changes the server's walkable tiles.

const GRASS_WIND: Shader = preload("res://grass_wind.gdshader")

var grass_paint: ShaderMaterial
var flower_paints: Array[ShaderMaterial] = []
var link: TownLink

func _ready() -> void:
	var doors := _doors()
	_crossings(doors)
	_paths(doors)
	_grass()
	_flowers()
	_rocks()
	link = get_parent().get_node_or_null("Link") as TownLink
	set_process(link != null)


func _process(_dt: float) -> void:
	var at := link.foot() if link.placed() else Vector3(10000, 0, 10000)
	grass_paint.set_shader_parameter("player_at", at)
	for paint in flower_paints:
		paint.set_shader_parameter("player_at", at)


func _doors() -> Array[Dictionary]:
	var doors: Array[Dictionary] = []
	for lot: Rect2i in TownMap.houses():
		var last := lot.end - Vector2i.ONE
		for y: int in range(lot.position.y, lot.end.y):
			for x: int in range(lot.position.x, lot.end.x):
				var edge := x == lot.position.x or x == last.x or y == lot.position.y or y == last.y
				if edge and TownMap.cell(Vector2i(x, y)) == 3:
					var out := Vector2i.ZERO
					if y == lot.position.y:
						out = Vector2i.UP
					elif y == last.y:
						out = Vector2i.DOWN
					elif x == lot.position.x:
						out = Vector2i.LEFT
					else:
						out = Vector2i.RIGHT
					doors.append({at = Vector2i(x, y), out = out})
	return doors


func _crossings(doors: Array[Dictionary]) -> void:
	var stripe := BoxMesh.new()
	stripe.size = Vector3(0.31, 0.012, 3.5)
	var paint := StandardMaterial3D.new()
	paint.albedo_color = Color(0.68, 0.66, 0.59, 0.78)
	paint.transparency = BaseMaterial3D.TRANSPARENCY_ALPHA
	paint.roughness = 0.96
	stripe.material = paint
	var many := MultiMesh.new()
	many.transform_format = MultiMesh.TRANSFORM_3D
	many.mesh = stripe
	many.instance_count = doors.size() * 7
	var index := 0
	for door: Dictionary in doors:
		for bar: int in 7:
			var x: float = door.at.x + (bar - 3) * 0.53
			many.set_instance_transform(index, Transform3D(Basis.IDENTITY, Vector3(x, 0.014, 15.5)))
			index += 1
	var shown := MultiMeshInstance3D.new()
	shown.multimesh = many
	shown.cast_shadow = GeometryInstance3D.SHADOW_CASTING_SETTING_OFF
	add_child(shown)


func _paths(doors: Array[Dictionary]) -> void:
	var steps: Array[Vector3] = []
	for door: Dictionary in doors:
		for distance: int in range(1, 4):
			var at: Vector2i = door.at + door.out * distance
			if TownMap.cell(at) != 0:
				break
			steps.append(Vector3(at.x, 0.025, at.y))
	var stone := BoxMesh.new()
	stone.size = Vector3(0.82, 0.035, 0.82)
	var paint := StandardMaterial3D.new()
	paint.albedo_color = Color(0.42, 0.4, 0.35)
	paint.roughness = 0.96
	stone.material = paint
	var many := MultiMesh.new()
	many.transform_format = MultiMesh.TRANSFORM_3D
	many.mesh = stone
	many.instance_count = steps.size()
	for i: int in steps.size():
		many.set_instance_transform(i, Transform3D(Basis.IDENTITY, steps[i]))
	var shown := MultiMeshInstance3D.new()
	shown.multimesh = many
	shown.cast_shadow = GeometryInstance3D.SHADOW_CASTING_SETTING_OFF
	add_child(shown)


func _grass() -> void:
	var blades := SurfaceTool.new()
	blades.begin(Mesh.PRIMITIVE_TRIANGLES)
	for blade: int in 7:
		var angle := blade * 2.399963
		var along := Vector3(cos(angle), 0, sin(angle))
		var across := Vector3(-along.z, 0, along.x)
		var width := 0.023 + (blade % 3) * 0.006
		var offset := along * (0.014 + (blade % 2) * 0.012)
		var height := 0.16 + (blade % 4) * 0.032
		var left := offset - across * width
		var right := offset + across * width
		var middle := offset + along * (0.025 + blade * 0.004) + Vector3.UP * height * 0.58
		var tip := offset + along * (0.08 + blade * 0.007) + Vector3.UP * height
		for point: Vector3 in [left, right, middle - across * width * 0.55, right, middle + across * width * 0.55, middle - across * width * 0.55, middle - across * width * 0.55, middle + across * width * 0.55, tip]:
			var rise := point.y / height
			blades.set_color(Color(0.04, 0.085, 0.022).lerp(Color(0.1, 0.17, 0.045), rise))
			blades.add_vertex(point)
	blades.generate_normals()
	var meadow := blades.commit()
	var paint := ShaderMaterial.new()
	paint.shader = GRASS_WIND
	grass_paint = paint
	meadow.surface_set_material(0, paint)
	var places: Array[Transform3D] = []
	var size := TownMap.size()
	var trees := TownMap.trees()
	for y: int in size.y:
		for x: int in size.x:
			var tile := Vector2i(x, y)
			var patch := _field(x, y, 8.0, 31)
			if TownMap.cell(tile) != 0 or _rock_tile(tile, trees) or _unit(x, y, 1) > lerpf(0.32, 0.74, patch):
				continue
			for clump in 2 + int(patch * 2.0):
				var salt := clump * 11
				var foot := Vector3(
					x + (_unit(x, y, 2 + salt) - 0.5) * 0.76,
					0.02,
					y + (_unit(x, y, 3 + salt) - 0.5) * 0.76
				)
				var turn := _unit(x, y, 4 + salt) * TAU
				var height := 0.75 + _unit(x, y, 5 + salt) * 0.65
				places.append(Transform3D(
					Basis(Vector3.UP, turn).scaled(Vector3(1, height, 1)), foot
				))
	var many := MultiMesh.new()
	many.transform_format = MultiMesh.TRANSFORM_3D
	many.mesh = meadow
	many.instance_count = places.size()
	for i: int in places.size():
		many.set_instance_transform(i, places[i])
	var shown := MultiMeshInstance3D.new()
	shown.multimesh = many
	shown.cast_shadow = GeometryInstance3D.SHADOW_CASTING_SETTING_OFF
	add_child(shown)


func _flowers() -> void:
	var size := TownMap.size()
	var trees := TownMap.trees()
	var places: Array[Array] = [[], [], []]
	for y: int in size.y:
		for x: int in size.x:
			var tile := Vector2i(x, y)
			if TownMap.cell(tile) != 0 or trees.has(tile) or _rock_tile(tile, trees):
				continue
			var near_tree := false
			for offset: Vector2i in [Vector2i.LEFT, Vector2i.RIGHT, Vector2i.UP, Vector2i.DOWN]:
				if trees.has(tile + offset):
					near_tree = true
					break
			if near_tree:
				continue
			var patch := _field(x, y, 5.0, 53)
			var density := 0.012 + 0.17 * smoothstep(0.5, 0.7, patch)
			for spot in 4:
				var salt := spot * 17
				if _unit(x, y, 60 + salt) > density:
					continue
				var foot := Vector3(
					x + ((spot % 2) - 0.5) * 0.5 + (_unit(x, y, 61 + salt) - 0.5) * 0.25,
					0.015,
					y + (floori(spot / 2.0) - 0.5) * 0.5 + (_unit(x, y, 62 + salt) - 0.5) * 0.25
				)
				var bed := Vector2i(floori((foot.x + patch * 2.0) / 6.0), floori((foot.z + patch * 2.0) / 6.0))
				var kind := int(_unit(bed.x, bed.y, 63) * places.size())
				if _unit(x, y, 64 + salt) < 0.12:
					kind = int(_unit(x, y, 65 + salt) * places.size())
				var turn := _unit(x, y, 66 + salt) * TAU
				var scale := 0.75 + _unit(x, y, 67 + salt) * 0.55
				places[kind].append(Transform3D(Basis(Vector3.UP, turn).scaled(Vector3.ONE * scale), foot))
	for kind in places.size():
		var many := MultiMesh.new()
		many.transform_format = MultiMesh.TRANSFORM_3D
		many.mesh = FlowerGrowth.make(kind)
		flower_paints.append(many.mesh.surface_get_material(0) as ShaderMaterial)
		many.instance_count = places[kind].size()
		for i in places[kind].size():
			many.set_instance_transform(i, places[kind][i])
		var shown := MultiMeshInstance3D.new()
		shown.multimesh = many
		shown.cast_shadow = GeometryInstance3D.SHADOW_CASTING_SETTING_OFF
		add_child(shown)


func _rocks() -> void:
	var stone := SphereMesh.new()
	stone.radial_segments = 7
	stone.rings = 3
	var paint := StandardMaterial3D.new()
	paint.albedo_color = Color(0.3, 0.31, 0.28)
	paint.roughness = 1.0
	stone.material = paint
	var places: Array[Transform3D] = []
	var size := TownMap.size()
	var trees := TownMap.trees()
	for y: int in size.y:
		for x: int in size.x:
			var tile := Vector2i(x, y)
			if not _rock_tile(tile, trees):
				continue
			for pebble in 1 + int(_unit(x, y, 20) * 3):
				var salt := pebble * 13
				var width := 0.22 + _unit(x, y, 21 + salt) * 0.28
				var height := 0.1 + _unit(x, y, 22 + salt) * 0.09
				var turn := _unit(x, y, 23 + salt) * TAU
				var foot := Vector3(
					x + (_unit(x, y, 24 + salt) - 0.5) * 0.62,
					height * 0.36,
					y + (_unit(x, y, 25 + salt) - 0.5) * 0.62
				)
				places.append(Transform3D(
					Basis(Vector3.UP, turn).scaled(Vector3(width, height, width * (0.72 + _unit(x, y, 26 + salt) * 0.5))), foot
				))
	var many := MultiMesh.new()
	many.transform_format = MultiMesh.TRANSFORM_3D
	many.mesh = stone
	many.instance_count = places.size()
	for i: int in places.size():
		many.set_instance_transform(i, places[i])
	var shown := MultiMeshInstance3D.new()
	shown.multimesh = many
	add_child(shown)


func _unit(x: int, y: int, salt: int) -> float:
	return fposmod(sin(float(x * 127 + y * 311 + salt * 71)) * 43758.5, 1.0)


func _field(x: float, y: float, scale: float, salt: int) -> float:
	var at := Vector2(x, y) / scale
	var corner := Vector2i(floori(at.x), floori(at.y))
	var blend := at - Vector2(corner)
	blend = blend * blend * (Vector2(3, 3) - blend * 2.0)
	return lerpf(
		lerpf(_unit(corner.x, corner.y, salt), _unit(corner.x + 1, corner.y, salt), blend.x),
		lerpf(_unit(corner.x, corner.y + 1, salt), _unit(corner.x + 1, corner.y + 1, salt), blend.x),
		blend.y
	)


func _rock_tile(tile: Vector2i, trees: Array[Vector2i]) -> bool:
	if TownMap.cell(tile) != 0 or trees.has(tile) or _unit(tile.x, tile.y, 19) > 0.035:
		return false
	for offset: Vector2i in [Vector2i.LEFT, Vector2i.RIGHT, Vector2i.UP, Vector2i.DOWN]:
		if TownMap.cell(tile + offset) != 0:
			return false
	return true
