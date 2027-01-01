class_name TownTrees
extends Node3D
## A small forest grown from the same blocked tiles the server uses.

var crown: MultiMesh
var crown_colors: Array[Color] = []
var crown_tiles: Array[Vector2i] = []


func populate(tiles: Array[Vector2i]) -> void:
	var bark := CylinderMesh.new()
	bark.top_radius = 0.13
	bark.bottom_radius = 0.23
	bark.height = 2.0
	bark.radial_segments = 9
	var limb := CylinderMesh.new()
	limb.top_radius = 0.035
	limb.bottom_radius = 0.095
	limb.height = 1.0
	limb.radial_segments = 6
	var leaf := SphereMesh.new()
	leaf.radius = 0.85
	leaf.height = 1.5
	leaf.radial_segments = 12
	leaf.rings = 8
	var trunks: Array[Transform3D] = []
	var trunk_colors: Array[Color] = []
	var branches: Array[Transform3D] = []
	var branch_colors: Array[Color] = []
	var crowns: Array[Transform3D] = []
	for tile: Vector2i in tiles:
		var foot := Vector3(
			tile.x + (_unit(tile, 1) - 0.5) * 0.24,
			0,
			tile.y + (_unit(tile, 2) - 0.5) * 0.24
		)
		var height := 2.15 + _unit(tile, 3) * 0.6
		var width := 0.85 + _unit(tile, 4) * 0.3
		var wood := Color(0.29, 0.2, 0.13).lerp(Color(0.43, 0.31, 0.2), _unit(tile, 5))
		trunks.append(Transform3D(
			Basis.IDENTITY.scaled(Vector3(width, height / 2.0, width)),
			foot + Vector3.UP * height / 2.0
		))
		trunk_colors.append(wood)
		for b: int in 3:
			var turn := TAU * (b + _unit(tile, 6 + b) * 0.2) / 3.0
			var lean := Basis(Vector3.UP, turn) * Basis(Vector3.FORWARD, 0.75)
			var length := 0.9 + _unit(tile, 9 + b) * 0.4
			var start := foot + Vector3.UP * (height * (0.58 + b * 0.11))
			branches.append(Transform3D(
				lean.scaled(Vector3(1, length, 1)),
				start + (lean * Vector3.UP) * length / 2.0
			))
			branch_colors.append(wood)
		for r: int in 3:
			var turn := TAU * (r + _unit(tile, 43 + r) * 0.3) / 3.0
			var reach := Basis(Vector3.UP, turn) * Basis(Vector3.FORWARD, 1.28)
			var length := 0.42 + _unit(tile, 46 + r) * 0.16
			branches.append(Transform3D(
				reach.scaled(Vector3(1.3, length, 1.3)),
				foot + Vector3.UP * 0.18 + (reach * Vector3.UP) * length / 2.0
			))
			branch_colors.append(wood.darkened(0.12))
		for l: int in 7:
			var turn := TAU * (l + _unit(tile, 12) * 0.4) / 6.0
			var spread := 0.0 if l == 0 else 0.58 + _unit(tile, 13 + l) * 0.26
			var center := foot + Vector3(
				cos(turn) * spread,
				height + (0.24 if l == 0 else -0.12 + _unit(tile, 20 + l) * 0.44),
				sin(turn) * spread
			)
			var size := 0.95 if l == 0 else 0.58 + _unit(tile, 28 + l) * 0.18
			crowns.append(Transform3D(Basis.IDENTITY.scaled(Vector3(size, size, size)), center))
			var green := _unit(tile, 36 + l)
			crown_colors.append(Color(0.15, 0.27, 0.14).lerp(Color(0.29, 0.4, 0.2), green))
			crown_tiles.append(tile)
	_instances(bark, trunks, trunk_colors, false)
	_instances(limb, branches, branch_colors, false)
	crown = _instances(leaf, crowns, crown_colors, true)


func fade_around(foot: Vector3) -> void:
	var here := Vector2(foot.x, foot.z)
	for i: int in crown_tiles.size():
		var tile := crown_tiles[i]
		var distance := here.distance_to(Vector2(tile.x, tile.y))
		var color := crown_colors[i]
		color.a = clampf((distance - 0.5) / 2.5, 0.3, 1.0)
		crown.set_instance_color(i, color)


func _instances(mesh: PrimitiveMesh, places: Array[Transform3D], colors: Array[Color], translucent: bool) -> MultiMesh:
	var paint := StandardMaterial3D.new()
	paint.vertex_color_use_as_albedo = true
	paint.roughness = 0.92
	if translucent:
		paint.transparency = BaseMaterial3D.TRANSPARENCY_ALPHA
		paint.albedo_texture = _leaf_texture()
	mesh.material = paint
	var many := MultiMesh.new()
	many.transform_format = MultiMesh.TRANSFORM_3D
	many.use_colors = true
	many.mesh = mesh
	many.instance_count = places.size()
	for i: int in places.size():
		many.set_instance_transform(i, places[i])
		many.set_instance_color(i, colors[i])
	var shown := MultiMeshInstance3D.new()
	shown.multimesh = many
	add_child(shown)
	return many


func _leaf_texture() -> ImageTexture:
	var pixels := Image.create_empty(64, 64, false, Image.FORMAT_RGBA8)
	for y: int in 64:
		for x: int in 64:
			var grain := _unit(Vector2i(x, y), 44)
			var clump := _unit(Vector2i(x / 5, y / 5), 45)
			var shade := 0.72 + grain * 0.2 + clump * 0.16
			pixels.set_pixel(x, y, Color(shade, shade, shade, 1.0))
	return ImageTexture.create_from_image(pixels)


func _unit(tile: Vector2i, salt: int) -> float:
	return fposmod(sin(float(tile.x * 127 + tile.y * 311 + salt * 71)) * 43758.5, 1.0)
