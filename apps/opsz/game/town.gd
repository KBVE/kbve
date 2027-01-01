extends Node3D
## The town in plain boxes, with a house opened up while the player is in it or behind it.

const WALL := 2.6
const SILL := 0.35
const COLORS: Array[Color] = [
	Color(0.23, 0.32, 0.2),
	Color(0.2, 0.2, 0.22),
	Color(0.42, 0.42, 0.42),
	Color(0.45, 0.33, 0.23),
]
const PAINT: Array[Color] = [
	Color(0.62, 0.55, 0.45), Color(0.45, 0.53, 0.58), Color(0.6, 0.42, 0.38)
]
## How many tiles behind a house its walls hide.
const SHADE := 4

var houses: Array[Dictionary] = []


func _ready() -> void:
	var size: Vector2i = TownMap.size()
	var ground: Array[Array] = [[], [], [], []]
	for y in size.y:
		for x in size.x:
			var cell: int = TownMap.cell(Vector2i(x, y))
			ground[mini(cell, 3)].append(Vector3(x, -0.05, y))
	for kind in ground.size():
		_boxes(ground[kind], Vector3(1, 0.1, 1), COLORS[kind], self)
	for lot: Rect2i in TownMap.houses():
		_house(lot, PAINT[houses.size() % PAINT.size()])


func _house(lot: Rect2i, paint: Color) -> void:
	var near: Array = []
	var far: Array = []
	var last := lot.end - Vector2i.ONE
	for y in range(lot.position.y, lot.end.y):
		for x in range(lot.position.x, lot.end.x):
			if TownMap.cell(Vector2i(x, y)) == TownMap.WALL:
				(near if x == last.x or y == last.y else far).append(Vector3(x, 0, y))
	var home := Node3D.new()
	add_child(home)
	_boxes(_raised(far, WALL), Vector3(1, WALL, 1), paint, home)
	var front := _boxes(_raised(near, WALL), Vector3(1, WALL, 1), paint, home)
	var sill := _boxes(_raised(near, SILL), Vector3(1, SILL, 1), paint.darkened(0.2), home)
	var middle := Vector3(lot.position.x + last.x, 0, lot.position.y + last.y) / 2.0
	var roof := _boxes(
		[middle + Vector3.UP * (WALL + 0.1)],
		Vector3(lot.size.x + 0.6, 0.2, lot.size.y + 0.6),
		paint.darkened(0.55),
		home
	)
	sill.visible = false
	houses.append({lot = lot, front = front, sill = sill, roof = roof})


func _raised(feet: Array, height: float) -> Array:
	return feet.map(func(at: Vector3) -> Vector3: return at + Vector3.UP * height / 2.0)


func _boxes(at: Array, size: Vector3, color: Color, under: Node3D) -> MultiMeshInstance3D:
	var paint := StandardMaterial3D.new()
	paint.albedo_color = color
	paint.roughness = 0.95
	var box := BoxMesh.new()
	box.size = size
	box.material = paint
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


func open_around(foot: Vector3) -> void:
	var at := Vector2i(roundi(foot.x), roundi(foot.z))
	for house in houses:
		var open: bool = house.lot.grow_individual(SHADE, SHADE, 0, 0).has_point(at)
		house.roof.visible = not open
		house.front.visible = not open
		house.sill.visible = open
