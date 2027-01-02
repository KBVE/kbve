class_name TownTrees
extends Node3D
## Reuse grown wood and leaf meshes at the blocked tiles supplied by the server.

const VARIANTS := 8

var crowns: Array[MeshInstance3D] = []
var crown_tiles: Array[Vector2i] = []


func populate(tiles: Array[Vector2i]) -> void:
	var maker := TreeGrowth.new()
	var kinds: Array[Array] = []
	for i in VARIANTS:
		kinds.append(maker.make(11 + i * 17, int((i % 4) / 2.0)))
	for tile: Vector2i in tiles:
		var foot := Vector3(
			tile.x + (_unit(tile.x, tile.y, 1) - 0.5) * 0.24,
			0,
			tile.y + (_unit(tile.x, tile.y, 2) - 0.5) * 0.24
		)
		var picked := mini(VARIANTS - 1, int(_unit(tile.x, tile.y, 3) * VARIANTS))
		var tree := Node3D.new()
		tree.position = foot
		tree.rotation.y = _unit(tile.x, tile.y, 4) * TAU
		add_child(tree)
		var wood := MeshInstance3D.new()
		wood.mesh = kinds[picked][0]
		tree.add_child(wood)
		var leaves := MeshInstance3D.new()
		leaves.mesh = kinds[picked][1]
		tree.add_child(leaves)
		crowns.append(leaves)
		crown_tiles.append(tile)


func fade_around(foot: Vector3) -> void:
	var here := Vector2(foot.x, foot.z)
	for i in crown_tiles.size():
		var tile := crown_tiles[i]
		var distance := here.distance_to(Vector2(tile.x, tile.y))
		crowns[i].set_instance_shader_parameter("crown_fade", clampf((distance - 0.5) / 2.5, 0.28, 1.0))


func _unit(x: int, y: int, salt: int) -> float:
	return fposmod(sin(float(x * 127 + y * 311 + salt * 71)) * 43758.5, 1.0)
