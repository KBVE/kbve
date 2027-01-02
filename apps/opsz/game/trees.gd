class_name TownTrees
extends Node3D
## Tree silhouettes stand on the same blocked tiles the server uses.

const WIDTH := 320
const HEIGHT := 360
const SHADOW_HEIGHT := 160
const GROUND_ROW := 330
const VARIANTS := 8
const ATLAS: Texture2D = preload("res://art/trees.png")
const SHADOW_ATLAS: Texture2D = preload("res://art/tree_shadows.png")

var crowns: Array[Sprite3D] = []
var crown_tiles: Array[Vector2i] = []


func populate(tiles: Array[Vector2i]) -> void:
	var drawings: Array[AtlasTexture] = []
	var shades: Array[AtlasTexture] = []
	for seed: int in VARIANTS:
		var drawing := AtlasTexture.new()
		drawing.atlas = ATLAS
		drawing.region = Rect2(seed * WIDTH, 0, WIDTH, HEIGHT)
		drawings.append(drawing)
		var shade := AtlasTexture.new()
		shade.atlas = SHADOW_ATLAS
		shade.region = Rect2(seed * WIDTH, 0, WIDTH, SHADOW_HEIGHT)
		shades.append(shade)
	var feet: Array[Vector3] = []
	for tile: Vector2i in tiles:
		var foot := Vector3(
			tile.x + (_unit(tile.x, tile.y, 1) - 0.5) * 0.24,
			0,
			tile.y + (_unit(tile.x, tile.y, 2) - 0.5) * 0.24
		)
		feet.append(foot)
		var picked := int(_unit(tile.x, tile.y, 3) * drawings.size())
		var shade := Sprite3D.new()
		shade.texture = shades[picked]
		shade.texture_filter = BaseMaterial3D.TEXTURE_FILTER_NEAREST
		shade.pixel_size = 1.0 / Figures.pixels_per_metre()
		shade.axis = Vector3.AXIS_Y
		shade.shaded = false
		shade.cast_shadow = GeometryInstance3D.SHADOW_CASTING_SETTING_OFF
		shade.position = foot + Vector3.UP * 0.015
		add_child(shade)
		var shown := Sprite3D.new()
		shown.texture = drawings[picked]
		shown.texture_filter = BaseMaterial3D.TEXTURE_FILTER_NEAREST
		shown.pixel_size = 1.0 / Figures.pixels_per_metre()
		shown.billboard = BaseMaterial3D.BILLBOARD_ENABLED
		shown.shaded = false
		shown.cast_shadow = GeometryInstance3D.SHADOW_CASTING_SETTING_OFF
		shown.position = foot + Vector3.UP * (GROUND_ROW - HEIGHT / 2.0) * shown.pixel_size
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
