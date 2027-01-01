class_name TownTrees
extends Node3D
## Tree silhouettes stand on the same blocked tiles the server uses.

const WIDTH := 128
const HEIGHT := 160
const GROUND_ROW := 143
const PIXEL_SIZE := 0.025
const LEAVES: Array[Color] = [
	Color8(20, 42, 48), Color8(42, 71, 68), Color8(70, 107, 72),
	Color8(112, 144, 78), Color8(163, 181, 91)
]
const WOOD: Array[Color] = [
	Color8(45, 58, 66), Color8(74, 77, 76), Color8(101, 96, 85), Color8(135, 119, 94)
]

var crowns: Array[Sprite3D] = []
var crown_tiles: Array[Vector2i] = []


func populate(tiles: Array[Vector2i]) -> void:
	var drawings: Array[ImageTexture] = []
	for seed: int in 6:
		drawings.append(_drawing(seed))
	var feet: Array[Vector3] = []
	for tile: Vector2i in tiles:
		var foot := Vector3(
			tile.x + (_unit(tile.x, tile.y, 1) - 0.5) * 0.24,
			0,
			tile.y + (_unit(tile.x, tile.y, 2) - 0.5) * 0.24
		)
		feet.append(foot)
		var shown := Sprite3D.new()
		shown.texture = drawings[int(_unit(tile.x, tile.y, 3) * drawings.size())]
		shown.texture_filter = BaseMaterial3D.TEXTURE_FILTER_NEAREST
		shown.pixel_size = PIXEL_SIZE
		shown.billboard = BaseMaterial3D.BILLBOARD_ENABLED
		shown.shaded = true
		shown.cast_shadow = GeometryInstance3D.SHADOW_CASTING_SETTING_OFF
		shown.position = foot + Vector3.UP * (GROUND_ROW - HEIGHT / 2.0) * PIXEL_SIZE
		add_child(shown)
		crowns.append(shown)
		crown_tiles.append(tile)
	_shadow(feet, 0.76, 0.13)
	_shadow(feet, 0.24, 0.27)


func fade_around(foot: Vector3) -> void:
	var here := Vector2(foot.x, foot.z)
	for i: int in crown_tiles.size():
		var tile := crown_tiles[i]
		var distance := here.distance_to(Vector2(tile.x, tile.y))
		var color := crowns[i].modulate
		color.a = clampf((distance - 0.5) / 2.5, 0.28, 1.0)
		crowns[i].modulate = color


func _drawing(seed: int) -> ImageTexture:
	var pixels := Image.create_empty(WIDTH, HEIGHT, false, Image.FORMAT_RGBA8)
	var lean := (_unit(seed, 0, 4) - 0.5) * 8.0
	var center := 64.0 + lean
	for root: int in 4:
		var side := -1.0 if root < 2 else 1.0
		var reach := 9.0 + _unit(seed, root, 5) * 8.0
		var from := Vector2(64.0 + side * (root % 2) * 2.0, 134.0 + root % 2 * 3.0)
		_stroke(pixels, from, Vector2(64.0 + side * reach, 144.0), 3.4, 0.5, side * 2.0)
	for bough: int in 4:
		var side := -1.0 if bough % 2 == 0 else 1.0
		var y := 112.0 - bough * 12.0
		var length := 26.0 + _unit(seed, bough, 6) * 11.0
		var tip := Vector2(center + side * length, y - 17.0 - bough * 2.0)
		_stroke(pixels, Vector2(64.0 + lean * (140.0 - y) / 78.0, y), tip, 3.3, 1.2, side * 3.5)
		_stroke(pixels, tip.lerp(Vector2(64.0, y), 0.23), tip + Vector2(side * 8.0, -10.0), 1.3, 0.4, side * 1.5)
	_stroke(pixels, Vector2(64, 139), Vector2(center, 61), 6.2, 2.0, lean * 0.25)
	_leaves(pixels, seed, center)
	return ImageTexture.create_from_image(pixels)


func _stroke(pixels: Image, from: Vector2, to: Vector2, thick: float, thin: float, bow: float) -> void:
	var steps := ceili(from.distance_to(to) * 2.0)
	for step: int in steps + 1:
		var along := float(step) / steps
		var at := from.lerp(to, along) + Vector2(sin(along * PI) * bow, 0)
		var radius := lerpf(thick, thin, along)
		for y: int in range(floori(at.y - radius), ceili(at.y + radius) + 1):
			for x: int in range(floori(at.x - radius), ceili(at.x + radius) + 1):
				if x < 0 or x >= WIDTH or y < 0 or y >= HEIGHT:
					continue
				if Vector2(x, y).distance_squared_to(at) > radius * radius:
					continue
				var across := (x - at.x) / maxf(radius, 0.5)
				var tone := 3 if across < -0.4 else (2 if across < 0.3 else 1)
				if across > 0.72 and radius > 2.0:
					tone = 0
				pixels.set_pixel(x, y, WOOD[tone])


func _leaves(pixels: Image, seed: int, center: float) -> void:
	var masses: Array[Vector4] = [
		Vector4(center - 3, 39, 20, 18),
		Vector4(center - 27, 53, 21, 19),
		Vector4(center + 23, 49, 23, 19),
		Vector4(center - 39, 74, 17, 16),
		Vector4(center - 15, 70, 20, 19),
		Vector4(center + 18, 66, 21, 20),
		Vector4(center + 39, 73, 17, 16),
		Vector4(center - 24, 86, 17, 15),
		Vector4(center + 24, 84, 18, 15)
	]
	for i: int in masses.size():
		var mass := masses[i]
		mass.x += (_unit(seed, i, 7) - 0.5) * 15.0
		mass.y += (_unit(seed, i, 8) - 0.5) * 12.0
		mass.z *= 0.86 + _unit(seed, i, 11) * 0.25
		mass.w *= 0.86 + _unit(seed, i, 12) * 0.25
		masses[i] = mass
	for y: int in range(18, 111):
		for x: int in range(10, 118):
			var closest := 2.0
			var nearest := Vector4.ZERO
			for mass: Vector4 in masses:
				var across := (x - mass.x) / mass.z
				var down := (y - mass.y) / mass.w
				var distance := across * across + down * down
				if distance < closest:
					closest = distance
					nearest = mass
			var grain := _unit(floori(x / 3.0) + seed * 13, floori(y / 3.0), 9)
			if closest > 0.94 + grain * 0.12:
				continue
			var patch := _unit(floori(x / 5.0) + seed * 19, floori(y / 5.0), 10)
			var shade := (y - nearest.y) / nearest.w * 0.8 + (x - nearest.x) / nearest.z * 0.3
			shade += (y - 35.0) / 130.0
			var tone := clampi(3 - floori(shade * 1.8 + patch * 1.4), 0, 4)
			if closest > 0.7 and patch < 0.19:
				tone = maxi(tone - 1, 0)
			pixels.set_pixel(x, y, LEAVES[tone])


func _shadow(feet: Array[Vector3], radius: float, opacity: float) -> void:
	var disk := CylinderMesh.new()
	disk.top_radius = radius
	disk.bottom_radius = radius
	disk.height = 0.01
	disk.radial_segments = 20
	var paint := StandardMaterial3D.new()
	paint.albedo_color = Color(0.06, 0.09, 0.08, opacity)
	paint.transparency = BaseMaterial3D.TRANSPARENCY_ALPHA
	paint.shading_mode = BaseMaterial3D.SHADING_MODE_UNSHADED
	disk.material = paint
	var many := MultiMesh.new()
	many.transform_format = MultiMesh.TRANSFORM_3D
	many.mesh = disk
	many.instance_count = feet.size()
	for i: int in feet.size():
		many.set_instance_transform(i, Transform3D(
			Basis.IDENTITY.scaled(Vector3(1, 1, 0.65)), feet[i] + Vector3.UP * 0.012
		))
	var shown := MultiMeshInstance3D.new()
	shown.multimesh = many
	shown.cast_shadow = GeometryInstance3D.SHADOW_CASTING_SETTING_OFF
	add_child(shown)


func _unit(x: int, y: int, salt: int) -> float:
	return fposmod(sin(float(x * 127 + y * 311 + salt * 71)) * 43758.5, 1.0)
