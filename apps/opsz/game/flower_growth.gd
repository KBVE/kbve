class_name FlowerGrowth
extends RefCounted

const WIND: Shader = preload("res://flower_wind.gdshader")
const STEM := Color(0.055, 0.19, 0.045)
const LEAF := Color(0.07, 0.23, 0.06)
const PETALS: Array[Color] = [
	Color(0.9, 0.86, 0.73), Color(0.78, 0.095, 0.045), Color(0.27, 0.14, 0.68)
]


static func make(kind: int) -> Mesh:
	var draw := SurfaceTool.new()
	draw.begin(Mesh.PRIMITIVE_TRIANGLES)
	var high := 0.3 if kind == 0 else (0.34 if kind == 1 else 0.43)
	for side in 3:
		var across := Vector3.RIGHT.rotated(Vector3.UP, side * PI / 3.0)
		var foot := across * 0.006
		var top := across * 0.004 + Vector3.UP * high
		_tri(draw, foot, -foot, top, STEM)
		_tri(draw, -foot, -top + Vector3.UP * high * 2.0, top, STEM)
	for leaf in 2:
		var away := Vector3.RIGHT.rotated(Vector3.UP, leaf * 2.4 + kind)
		var side := Vector3.UP.cross(away)
		var base := Vector3.UP * (0.085 + leaf * 0.08)
		var tip := base + away * 0.105 + Vector3.UP * 0.035
		_tri(draw, base, base + away * 0.05 + side * 0.028, tip, LEAF)
		_tri(draw, base, tip, base + away * 0.05 - side * 0.028, LEAF)
	if kind == 2:
		for level in 4:
			_head(draw, Vector3.UP * (0.22 + level * 0.055), kind, 5, 0.065 - level * 0.009)
	else:
		_head(draw, Vector3.UP * high, kind, 8 if kind == 0 else 6, 0.105 if kind == 0 else 0.11)
	draw.generate_normals()
	var mesh := draw.commit()
	var material := ShaderMaterial.new()
	material.shader = WIND
	mesh.surface_set_material(0, material)
	return mesh


static func _head(draw: SurfaceTool, center: Vector3, kind: int, count: int, radius: float) -> void:
	var color := PETALS[kind]
	var bend := smoothstep(0.04, 0.38, center.y)
	for petal in count:
		var angle := TAU * petal / count + kind * 0.3
		var out := Vector3(cos(angle), 0, sin(angle))
		var aside := Vector3(-out.z, 0, out.x)
		var root := center + out * 0.012
		var left := center + out * radius * 0.72 + aside * radius * 0.23 + Vector3.UP * 0.015
		var right := center + out * radius * 0.72 - aside * radius * 0.23 + Vector3.UP * 0.015
		var tip := center + out * radius + Vector3.UP * 0.025
		_tri(draw, root, left, tip, color, bend)
		_tri(draw, root, tip, right, color, bend)
		_tri(draw, center, center + out * 0.02, center + out.rotated(Vector3.UP, TAU / count) * 0.02, Color(0.72, 0.49, 0.065) if kind == 0 else Color(0.28, 0.13, 0.045), bend)


static func _tri(draw: SurfaceTool, a: Vector3, b: Vector3, c: Vector3, color: Color, bend: float = 0.0) -> void:
	for point: Vector3 in [a, b, c]:
		draw.set_color(Color(color.r, color.g, color.b, bend))
		draw.add_vertex(point)
