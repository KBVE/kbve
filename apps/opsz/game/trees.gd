class_name TownTrees
extends Node3D
## Reuse grown wood and leaf meshes at the blocked tiles supplied by the server.

const VARIANTS := 8
const GRASS := 0

var crowns: Array[MeshInstance3D] = []
var crown_tiles: Array[Vector2i] = []
var trunks: Array[Node3D] = []
var bounds: Array[AABB] = []


func populate(tiles: Array[Vector2i]) -> void:
	var maker := TreeGrowth.new()
	var kinds: Array[Array] = []
	var close_wood: Dictionary = {}
	for i in VARIANTS:
		kinds.append(maker.make(11 + i * 17, int((i % 4) / 2.0)))
	for tile: Vector2i in tiles:
		var foot := Vector3(
			tile.x + (_unit(tile.x, tile.y, 1) - 0.5) * 0.24,
			0,
			tile.y + (_unit(tile.x, tile.y, 2) - 0.5) * 0.24
		)
		var picked := mini(VARIANTS - 1, int(_unit(tile.x, tile.y, 3) * VARIANTS))
		var near_paving := false
		for offset: Vector2i in [Vector2i.LEFT, Vector2i.RIGHT, Vector2i.UP, Vector2i.DOWN]:
			if TownMap.cell(tile + offset) != GRASS:
				near_paving = true
				break
		if near_paving and not close_wood.has(picked):
			close_wood[picked] = maker.make(11 + picked * 17, int((picked % 4) / 2.0), 0.3)[0]
		var tree := Node3D.new()
		tree.position = foot
		tree.rotation.y = _unit(tile.x, tile.y, 4) * TAU
		add_child(tree)
		var wood := MeshInstance3D.new()
		wood.mesh = close_wood[picked] if near_paving else kinds[picked][0]
		tree.add_child(wood)
		var leaves := MeshInstance3D.new()
		leaves.mesh = kinds[picked][1]
		tree.add_child(leaves)
		crowns.append(leaves)
		crown_tiles.append(tile)
		trunks.append(tree)
		bounds.append(wood.get_aabb().merge(leaves.get_aabb()))


func fade_around(foot: Vector3, room: AABB, eye: Camera3D) -> void:
	var here := Vector2(foot.x, foot.z)
	var room_on_screen := Rect2()
	if room.size.x > 0.0:
		room_on_screen = _screen_bounds(room, Transform3D.IDENTITY, eye)
	for i in crown_tiles.size():
		var tile := crown_tiles[i]
		var distance := here.distance_to(Vector2(tile.x, tile.y))
		crowns[i].set_instance_shader_parameter("crown_fade", clampf((distance - 0.5) / 2.5, 0.28, 1.0))
		var overlaps_room := room.size.x > 0.0 and _screen_bounds(bounds[i], trunks[i].global_transform, eye).intersects(room_on_screen)
		trunks[i].visible = not overlaps_room


func _screen_bounds(box: AABB, transform: Transform3D, eye: Camera3D) -> Rect2:
	var low := Vector2(INF, INF)
	var high := Vector2(-INF, -INF)
	for corner in 8:
		var point := box.position + box.size * Vector3(
			float(corner & 1), float((corner >> 1) & 1), float((corner >> 2) & 1)
		)
		var screen := eye.unproject_position(transform * point)
		low = low.min(screen)
		high = high.max(screen)
	return Rect2(low, high - low)


func _unit(x: int, y: int, salt: int) -> float:
	return fposmod(sin(float(x * 127 + y * 311 + salt * 71)) * 43758.5, 1.0)
