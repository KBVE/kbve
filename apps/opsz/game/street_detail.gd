extends Node3D
## Low scenery that never changes the server's walkable tiles.

func _ready() -> void:
	var doors := _doors()
	_crossings(doors)
	_paths(doors)
	_grass()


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
	for blade: int in 3:
		var angle := TAU * blade / 3.0
		var along := Vector3(cos(angle), 0, sin(angle))
		var across := Vector3(-along.z, 0, along.x)
		for point: Vector3 in [
			across * -0.065,
			across * 0.065,
			along * 0.1 + Vector3.UP * (0.16 + blade * 0.02),
		]:
			blades.add_vertex(point)
	blades.generate_normals()
	var meadow := blades.commit()
	var paint := StandardMaterial3D.new()
	paint.vertex_color_use_as_albedo = true
	paint.cull_mode = BaseMaterial3D.CULL_DISABLED
	paint.roughness = 0.95
	meadow.surface_set_material(0, paint)
	var places: Array[Transform3D] = []
	var colors: Array[Color] = []
	var size := TownMap.size()
	for y: int in size.y:
		for x: int in size.x:
			if TownMap.cell(Vector2i(x, y)) != 0 or _unit(x, y, 1) > 0.19:
				continue
			var foot := Vector3(
				x + (_unit(x, y, 2) - 0.5) * 0.68,
				0.02,
				y + (_unit(x, y, 3) - 0.5) * 0.68
			)
			var turn := _unit(x, y, 4) * TAU
			var height := 0.75 + _unit(x, y, 5) * 0.35
			places.append(Transform3D(
				Basis(Vector3.UP, turn).scaled(Vector3(1, height, 1)), foot
			))
			colors.append(Color(0.17, 0.3, 0.13).lerp(Color(0.3, 0.38, 0.17), _unit(x, y, 6)))
	var many := MultiMesh.new()
	many.transform_format = MultiMesh.TRANSFORM_3D
	many.use_colors = true
	many.mesh = meadow
	many.instance_count = places.size()
	for i: int in places.size():
		many.set_instance_transform(i, places[i])
		many.set_instance_color(i, colors[i])
	var shown := MultiMeshInstance3D.new()
	shown.multimesh = many
	shown.cast_shadow = GeometryInstance3D.SHADOW_CASTING_SETTING_OFF
	add_child(shown)


func _unit(x: int, y: int, salt: int) -> float:
	return fposmod(sin(float(x * 127 + y * 311 + salt * 71)) * 43758.5, 1.0)
