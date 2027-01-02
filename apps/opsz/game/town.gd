extends Node3D
## The map gives every tile and wall; these materials and fixtures give them their shape.

const WALL := 2.6
const SILL := 0.35
const PAINT: Array[Color] = [
	Color(0.62, 0.55, 0.45), Color(0.45, 0.53, 0.58), Color(0.6, 0.42, 0.38)
]
const GROUND: Shader = preload("res://ground.gdshader")
var houses: Array[Dictionary] = []
var grove: TownTrees


func _ready() -> void:
	var size: Vector2i = TownMap.size()
	var ground: Array[Array] = [[], [], []]
	for y in size.y:
		for x in size.x:
			var cell: int = TownMap.cell(Vector2i(x, y))
			if cell < 3:
				ground[cell].append(Vector3(x, -0.05, y))
	for kind in ground.size():
		var material := ShaderMaterial.new()
		material.shader = GROUND
		material.set_shader_parameter("kind", kind)
		_boxes(ground[kind], Vector3(1.01, 0.1, 1.01), Color.WHITE, self, material)
	_boxes(
		[Vector3((size.x - 1) / 2.0, 0.035, 13.5), Vector3((size.x - 1) / 2.0, 0.035, 17.5)],
		Vector3(size.x, 0.14, 0.1), Color(0.57, 0.54, 0.48), self
	)
	var stairs: Array[Dictionary] = TownMap.stair_links()
	for lot: Rect2i in TownMap.houses():
		var paint := PAINT[houses.size() % PAINT.size()]
		var stairwell := Vector2i(-1, -1)
		for stair: Dictionary in stairs:
			if stair.floor == 0 and stair.dest_floor < 0 and lot.has_point(stair.tile):
				stairwell = stair.tile
		var levels := {0: _house(lot, paint, 0, stairwell)}
		var multilevel: bool = lot.has_point(stairs[0].tile)
		if multilevel:
			levels[1] = _house(lot, paint, 1)
			levels[-1] = _house(lot, paint.darkened(0.45), -1)
		houses.append({lot = lot, levels = levels, multilevel = multilevel})
	_stairs(stairs)
	grove = TownTrees.new()
	add_child(grove)
	grove.populate(TownMap.trees())


func _house(lot: Rect2i, paint: Color, storey: int, stairwell: Vector2i = Vector2i(-1, -1)) -> Dictionary:
	var near: Array = []
	var far: Array = []
	var last := lot.end - Vector2i.ONE
	for y in range(lot.position.y, lot.end.y):
		for x in range(lot.position.x, lot.end.x):
			var cell: int = TownMap.cell(Vector2i(x, y))
			if cell == TownMap.WALL or (storey != 0 and cell == 3 and (y == lot.position.y or y == last.y)):
				(near if x == last.x or y == last.y else far).append(Vector3(x, 0, y))
	var home := Node3D.new()
	home.position.y = storey * TownMap.storey_height()
	add_child(home)
	var boards := ShaderMaterial.new()
	boards.shader = GROUND
	boards.set_shader_parameter("kind", 3 if storey >= 0 else 2)
	if lot.has_point(stairwell):
		var floor_tiles: Array[Vector3] = []
		for y in range(lot.position.y, lot.end.y):
			for x in range(lot.position.x, lot.end.x):
				if Vector2i(x, y) != stairwell and Vector2i(x, y) != stairwell + Vector2i.RIGHT:
					floor_tiles.append(Vector3(x, -0.05, y))
		_boxes(floor_tiles, Vector3(1.01, 0.1, 1.01), Color.WHITE, home, boards)
	else:
		_boxes(
			[Vector3(lot.position.x + (lot.size.x - 1) / 2.0, -0.05, lot.position.y + (lot.size.y - 1) / 2.0)],
			Vector3(lot.size.x, 0.1, lot.size.y), Color.WHITE, home, boards
		)
	var siding := ShaderMaterial.new()
	siding.shader = GROUND
	siding.set_shader_parameter("kind", 5)
	siding.set_shader_parameter("tint", paint)
	_boxes(_raised(far, WALL), Vector3(1, WALL, 1), Color.WHITE, home, siding)
	var front := Node3D.new()
	home.add_child(front)
	_boxes(_raised(near, WALL), Vector3(1, WALL, 1), Color.WHITE, front, siding)
	if storey >= 0:
		_windows(lot, near, front)
	if storey == 0:
		_entry(lot, home, front)
	var sill := _boxes(_raised(near, SILL), Vector3(1, SILL, 1), paint.darkened(0.2), home)
	var slate := ShaderMaterial.new()
	slate.shader = GROUND
	slate.set_shader_parameter("kind", 4)
	var roof := _roof(lot, home, slate, paint) if storey >= 0 else Node3D.new()
	sill.visible = false
	return {home = home, front = front, sill = sill, roof = roof}


func _stairs(stairs: Array[Dictionary]) -> void:
	for stair: Dictionary in stairs:
		var tile: Vector2i = stair.tile
		for house in houses:
			if not house.lot.has_point(tile):
				continue
			var room: Dictionary = house.levels[stair.floor]
			var home: Node3D = room.home
			var up: bool = stair.dest_floor > stair.floor
			var color := Color(0.52, 0.36, 0.19) if up else Color(0.31, 0.33, 0.34)
			var steps: Array[Vector3] = []
			if stair.floor == 0 and not up:
				var stone := Color(0.13, 0.13, 0.12)
				_boxes([
					Vector3(tile.x + 0.5, -0.77, tile.y - 0.46),
					Vector3(tile.x + 0.5, -0.77, tile.y + 0.46)
				], Vector3(1.94, 1.54, 0.08), stone, home)
				_boxes([Vector3(tile.x + 1.46, -0.77, tile.y)], Vector3(0.08, 1.54, 0.92), stone, home)
				_boxes([Vector3(tile.x + 0.5, -1.54, tile.y)], Vector3(1.92, 0.06, 0.88), Color(0.065, 0.065, 0.06), home)
				for i in 7:
					steps.append(Vector3(tile.x - 0.34 + i * 0.26, 0.03 - i * 0.22, tile.y))
				_boxes(steps, Vector3(0.25, 0.12, 0.78), color, home)
			else:
				for i in 4:
					steps.append(Vector3(tile.x, 0.05 + i * 0.1, tile.y - 0.34 + i * 0.22))
				_boxes(steps, Vector3(0.82, 0.11, 0.2), color, home)
			break


func _roof(lot: Rect2i, home: Node3D, slate: Material, paint: Color) -> Node3D:
	var roof := Node3D.new()
	home.add_child(roof)
	var middle := Vector3(lot.position.x + (lot.size.x - 1) / 2.0, WALL + 0.1, lot.position.y + (lot.size.y - 1) / 2.0)
	var half_span := (lot.size.y + 0.6) / 2.0
	var rise := 1.3
	var pitch := atan2(rise, half_span)
	var depth := sqrt(half_span * half_span + rise * rise) + 0.16
	for side: float in [-1.0, 1.0]:
		var slab := _boxes(
			[middle + Vector3(0, rise / 2.0, side * half_span / 2.0)],
			Vector3(lot.size.x + 0.6, 0.12, depth), Color.WHITE, roof, slate
		)
		slab.multimesh.set_instance_transform(0, Transform3D(
			Basis(Vector3.RIGHT, side * pitch), slab.multimesh.get_instance_transform(0).origin
		))
	_boxes([middle + Vector3.UP * rise], Vector3(lot.size.x + 0.7, 0.16, 0.18), Color(0.17, 0.19, 0.2), roof)
	var gables := SurfaceTool.new()
	gables.begin(Mesh.PRIMITIVE_TRIANGLES)
	for x: float in [lot.position.x - 0.5, lot.end.x - 0.5]:
		for point: Vector3 in [
			Vector3(x, WALL, lot.position.y - 0.5),
			Vector3(x, WALL + rise + 0.1, middle.z),
			Vector3(x, WALL, lot.end.y - 0.5)
		]:
			gables.add_vertex(point)
	gables.generate_normals()
	var fill := MeshInstance3D.new()
	fill.mesh = gables.commit()
	var wall_paint := StandardMaterial3D.new()
	wall_paint.albedo_color = paint.darkened(0.12)
	wall_paint.cull_mode = BaseMaterial3D.CULL_DISABLED
	fill.mesh.surface_set_material(0, wall_paint)
	roof.add_child(fill)
	return roof


func _windows(lot: Rect2i, walls: Array, under: Node3D) -> void:
	var last := lot.end - Vector2i.ONE
	var frames_z: Array = []
	var glass_z: Array = []
	var frames_x: Array = []
	var glass_x: Array = []
	var bars_z: Array = []
	var bars_x: Array = []
	var ledges_z: Array = []
	var ledges_x: Array = []
	for tile: Vector3 in walls:
		if int(tile.x) == last.x and int(tile.z) == last.y:
			continue
		if int(tile.z) == last.y and (int(tile.x) - lot.position.x) % 3 == 1:
			frames_z.append(tile + Vector3(0, 1.55, 0.512))
			glass_z.append(tile + Vector3(0, 1.55, 0.53))
			bars_z.append(tile + Vector3(0, 1.55, 0.55))
			ledges_z.append(tile + Vector3(0, 1.1, 0.56))
		if int(tile.x) == last.x and (int(tile.z) - lot.position.y) % 3 == 1:
			frames_x.append(tile + Vector3(0.512, 1.55, 0))
			glass_x.append(tile + Vector3(0.53, 1.55, 0))
			bars_x.append(tile + Vector3(0.55, 1.55, 0))
			ledges_x.append(tile + Vector3(0.56, 1.1, 0))
	_boxes(frames_z, Vector3(0.67, 0.8, 0.04), Color(0.22, 0.18, 0.14), under)
	_boxes(glass_z, Vector3(0.54, 0.66, 0.025), Color(0.18, 0.31, 0.37), under)
	_boxes(frames_x, Vector3(0.04, 0.8, 0.67), Color(0.22, 0.18, 0.14), under)
	_boxes(glass_x, Vector3(0.025, 0.66, 0.54), Color(0.18, 0.31, 0.37), under)
	_boxes(bars_z, Vector3(0.035, 0.66, 0.03), Color(0.24, 0.2, 0.16), under)
	_boxes(bars_x, Vector3(0.03, 0.66, 0.035), Color(0.24, 0.2, 0.16), under)
	_boxes(ledges_z, Vector3(0.8, 0.09, 0.15), Color(0.48, 0.45, 0.39), under)
	_boxes(ledges_x, Vector3(0.15, 0.09, 0.8), Color(0.48, 0.45, 0.39), under)


func _entry(lot: Rect2i, home: Node3D, front: Node3D) -> void:
	var last := lot.end - Vector2i.ONE
	for y: int in range(lot.position.y, lot.end.y):
		for x: int in range(lot.position.x, lot.end.x):
			if TownMap.cell(Vector2i(x, y)) != 3:
				continue
			if y != lot.position.y and y != last.y:
				continue
			var side := -1.0 if y == lot.position.y else 1.0
			var outside := y + side * 0.51
			var facade := home if side < 0.0 else front
			var trim := Color(0.65, 0.59, 0.48)
			_boxes([
				Vector3(x - 0.46, 1.08, outside),
				Vector3(x + 0.46, 1.08, outside)
			], Vector3(0.09, 2.16, 0.13), trim, facade)
			_boxes([Vector3(x, 2.2, outside)], Vector3(1.02, 0.13, 0.15), trim, facade)
			if side > 0.0:
				_boxes([Vector3(x, WALL / 2.0, y + 0.3)], Vector3(1.0, WALL, 0.08), Color(0.3, 0.2, 0.14), front)
				_boxes([Vector3(x + 0.3, 1.05, y + 0.36)], Vector3(0.07, 0.07, 0.06), Color(0.75, 0.62, 0.35), front)
			_boxes(
				[Vector3(x, 2.39, outside + side * 0.24)],
				Vector3(1.3, 0.11, 0.68), Color(0.26, 0.29, 0.29), facade
			)
			_boxes(
				[Vector3(x, 0.045, outside + side * 0.11)],
				Vector3(0.96, 0.09, 0.48), Color(0.47, 0.45, 0.39), home
			)
			return


func _raised(feet: Array, height: float) -> Array:
	return feet.map(func(at: Vector3) -> Vector3: return at + Vector3.UP * height / 2.0)


func _boxes(at: Array, size: Vector3, color: Color, under: Node3D, material: Material = null) -> MultiMeshInstance3D:
	var paint := StandardMaterial3D.new()
	paint.albedo_color = color
	paint.roughness = 0.95
	var box := BoxMesh.new()
	box.size = size
	box.material = material if material != null else paint
	var many := MultiMesh.new()
	many.transform_format = MultiMesh.TRANSFORM_3D
	many.mesh = box
	many.instance_count = at.size()
	for i in at.size():
		many.set_instance_transform(i, Transform3D(Basis.IDENTITY, at[i]))
	var shown := MultiMeshInstance3D.new()
	shown.multimesh = many
	under.add_child(shown)
	return shown


func open_around(foot: Vector3, eye: Camera3D) -> void:
	var at := Vector2i(roundi(foot.x), roundi(foot.z))
	var clear_room := AABB()
	var storey := roundi(foot.y / TownMap.storey_height())
	for house in houses:
		var inside: bool = house.lot.has_point(at) and TownMap.cell(at) == 3
		if inside:
			var lot: Rect2i = house.lot
			clear_room = AABB(
				Vector3(lot.position.x + 0.5, storey * TownMap.storey_height(), lot.position.y + 0.5),
				Vector3(lot.size.x - 2, WALL + 1.4, lot.size.y - 2)
			)
		for level: int in house.levels:
			var room: Dictionary = house.levels[level]
			var show: bool = level >= 0 if not inside else (level == storey or (storey == 1 and level == 0))
			room.home.visible = show
			var open: bool = inside and level == storey
			room.front.visible = not open
			room.sill.visible = open
			room.roof.visible = show and not open and (level == 1 or not house.multilevel)
	grove.fade_around(foot, clear_room, eye)
