class_name TreeGrowth
extends RefCounted
## Rareicon's branch widths and leaf placement, using ChuckRPG's three-dimensional turns.

const PIXEL := 0.048
const GOLDEN := 2.399963
const SIBLING := 0.39
const THIN := 0.48
const SPRAY_APART := 5.4
const LEAVES: Texture2D = preload("res://art/leaf_sprays.png")
const LEAF_SHADER: Shader = preload("res://tree_leaves.gdshader")
const BARK: Texture2D = preload("res://art/bark.png")
const BARK_NORMAL: Texture2D = preload("res://art/bark_normal.png")
const WILLOW: Texture2D = preload("res://art/bark_willow.png")
const WILLOW_NORMAL: Texture2D = preload("res://art/bark_willow_normal.png")

var seed: int
var build: int
var root_reach := 0.68
var limbs: Array[Dictionary] = []


func make(tree_seed: int, tree_build: int, ground_reach: float = 0.68) -> Array[Mesh]:
	seed = tree_seed
	build = tree_build
	root_reach = ground_reach
	limbs.clear()
	_grow()
	return [_wood(), _foliage()]


func _grow() -> void:
	var high := 82.0 + (_chance(20, 0) - 0.5) * 12.0
	var leans := Vector3(_chance(21, 0) - 0.5, 0, _chance(22, 0) - 0.5) * 6.4
	var rows := roundi(high / 9.0)
	var points: Array[Vector3] = []
	for i in rows + 1:
		var up := high * i / rows
		var belly := sin(up / high * PI) * 2.4
		points.append(Vector3(
			leans.x * up / high + _drift(up, 1) * belly,
			up,
			leans.z * up / high + _drift(up, 2) * belly
		))
	var trunk := {points = points, foot = 12.0, tip = 5.1, taper = 1.05, depth = -1}
	limbs.append(trunk)
	var first := _chance(23, 0) * TAU
	for i in 5:
		var turn := first + ((i + 0.5 + (_chance(400 + i, 0) - 0.5) * 0.8) / 5.0) * TAU
		var reach := 20.0 + (_chance(200 + i, 0) - 0.5) * 9.0
		var bend := (_chance(300 + i, 0) - 0.5) * 0.84
		var heft := 0.7 + _chance(500 + i, 0) * 0.7
		var root: Array[Vector3] = []
		for k in 25:
			var t := k / 24.0
			var angle := turn + bend * t * t
			var far := 1.2 + reach * t
			root.append(Vector3(cos(angle) * far, 6.5 * heft * pow(1 - t, 2.4) - 6 * t * t, sin(angle) * far))
		limbs.append({points = root, foot = 3.9 * heft * 1.34, tip = 0.4, taper = 1.35, depth = -2})
	var low := 0.36 if build == 0 else 0.4
	var top := 0.84 if build == 0 else 0.94
	for i in 7:
		var step := (top - low) / 7.0
		var up := (low + step * (i + 0.5) + (_chance(600 + i, 0) - 0.5) * step * 0.7) * high
		if up > high - 5:
			continue
		var at := up / high * rows
		var k := mini(rows - 1, floori(at))
		var origin: Vector3 = points[k].lerp(points[k + 1], at - k)
		var entry: Vector3 = (points[k + 1] - points[k]).normalized()
		var climb := (up / high - low) / (top - low)
		var rise := (0.16 if build == 0 else 0.3) + climb * 0.4 + (_chance(800 + i, 0) - 0.5) * 0.4
		var turn := first + i * GOLDEN + (_chance(850 + i, 0) - 0.5) * 0.7
		var away := Vector3(cos(turn), rise, sin(turn)).normalized()
		var reach := (34.0 + (_chance(700 + i, 0) - 0.5) * 14.0) * (1.12 if build == 0 else 0.74) * lerpf(1.08, 0.72, climb)
		_limb(origin, entry, away, reach, _width(trunk, up / high) * 0.56, 0, 101 + i * 13)
	var entry: Vector3 = (points[rows] - points[rows - 1]).normalized()
	_limb(points[rows], entry, Vector3(0.15, 1, -0.08).normalized(), 24.0, 4.8, 0, 907)


func _limb(from: Vector3, entry: Vector3, to: Vector3, length: float, radius: float, depth: int, salt: int) -> void:
	var steps := 7 if depth == 0 else (4 if depth < 3 else 2)
	var points: Array[Vector3] = [from]
	var at := from
	var bow := (_chance(30, salt) - 0.5) * 0.2 * length
	for i in range(1, steps + 1):
		var t := (i - 0.5) / steps
		var way := entry.lerp(to, _ease(t / (0.28 if depth == 0 else 0.2))).normalized()
		var aside := _square(way)
		var steady := clampf(radius / 1.5, 0.28, 1)
		way += aside * ((bow * PI * cos(t * PI) + (_chance(40 + i, salt) - 0.5) * 9 * steady) / length)
		way += aside.cross(way) * ((_chance(50 + i, salt) - 0.5) * 9 * steady / length)
		way.y += (0.28 - 0.3 * minf(1, radius / 9.5)) * 2 * t
		at += way.normalized() * (length / steps)
		points.append(at)
	var minors := 3 if radius > 4.5 and depth <= 1 else 2
	var kept := radius
	for i in minors:
		kept = _shed(kept)[0]
	var tip := kept * THIN
	var ending := depth >= 5 or tip < 0.1
	var branch := {
		points = points, foot = radius * (1.2 if depth == 0 else 1.0),
		tip = 0.0 if ending else tip, taper = 0.5 if depth == 0 else lerpf(0.8, 0.45, depth / 5.0),
		depth = depth
	}
	limbs.append(branch)
	if ending:
		return
	var last := (points[steps] - points[steps - 1]).normalized()
	var carried := length * pow(tip / radius, 2.0 / 3.0) * 0.9
	_limb(points[steps], last, _pulled(last, tip), carried, tip, depth + 1, salt * 31 + 7)
	for i in minors:
		var least := 0.3 if depth == 0 else 0.4
		var along := least + (0.94 - least) * pow((i + _chance(80 + i, salt)) / minors, 1.45)
		var place := along * steps
		var k := mini(steps - 1, floori(place))
		var start: Vector3 = points[k].lerp(points[k + 1], place - k)
		var run: Vector3 = (points[k + 1] - points[k]).normalized()
		var width := _width(branch, along)
		var split_widths := _shed(width)
		var off: float = split_widths[1]
		var split := clampf(_leaves(width, split_widths[0], off) + (_chance(60 + i, salt) - 0.5) * 0.28, 0.48, 1.05)
		var turn := salt * 1.7 + i * GOLDEN + (_chance(90 + i, salt) - 0.5) * 0.8
		var axis := _square(run).rotated(run, turn)
		var away := run.rotated(axis, split)
		var reach := length * pow(off / width, 2.0 / 3.0) * lerpf(1, 0.72, along) * (0.85 + _chance(70 + i, salt) * 0.3)
		_limb(start, run, _pulled(away, off), reach, off, depth + 1, salt * 31 + 11 + i * 5)


func _wood() -> Mesh:
	var draw := SurfaceTool.new()
	draw.begin(Mesh.PRIMITIVE_TRIANGLES)
	for limb: Dictionary in limbs:
		var depth: int = limb.depth
		if depth > 2:
			continue
		var points: Array[Vector3] = limb.points
		var sides := 12 if depth == -1 or depth == -2 else (7 if depth == 0 else 4)
		var rings: Array[Array] = []
		var normals: Array[Array] = []
		var travel := PackedFloat32Array([0.0])
		for i in range(1, points.size()):
			travel.append(travel[-1] + points[i - 1].distance_to(points[i]) * PIXEL / 1.2)
		var guide := (points[1] - points[0]).normalized()
		var side := _square(guide)
		for i in points.size():
			var tangent := (points[mini(points.size() - 1, i + 1)] - points[maxi(0, i - 1)]).normalized()
			# Carry the frame along the wood so a bend cannot open a gap between rings.
			side = (Quaternion(guide, tangent) * side).normalized()
			guide = tangent
			var other := tangent.cross(side)
			var t := float(i) / (points.size() - 1)
			var radius := _width(limb, t) * 0.5 * PIXEL
			if depth == -1 and i == 0:
				radius *= 1.08
			if depth == -2:
				radius *= lerpf(1.0, 0.2, _ease((t - 0.16) / 0.5))
			var center := points[i] * PIXEL
			if depth == -1 and i == 0:
				center.y -= 6 * PIXEL
			if depth == -2:
				# The growth line is unchanged; the mesh sinks into OPSZ's flat soil.
				center.y -= 0.7 * (1.0 - t) * PIXEL
			var ring: Array[Vector3] = []
			var face: Array[Vector3] = []
			for s in sides + 1:
				var turn := s * TAU / sides
				var normal := side * cos(turn) + other * sin(turn)
				if depth == -2:
					var point := center + Vector3(normal.x, normal.y * 0.62, normal.z) * radius
					point.y -= maxf(0, Vector2(point.x, point.z).length() - root_reach) * 7.0
					ring.append(point)
					face.append(Vector3(normal.x, normal.y / 0.62, normal.z).normalized())
				else:
					ring.append(center + normal * radius)
					face.append(normal)
			rings.append(ring)
			normals.append(face)
		var about: float = limb.foot * PI * PIXEL
		var circumference: float = (roundf(about / 1.2) if about > 1.2 * 0.7 else about / 1.2)
		for i in points.size() - 1:
			var v0 := travel[i] + depth * 3.7 / 1.2
			var v1 := travel[i + 1] + depth * 3.7 / 1.2
			for s in sides:
				var u0 := float(s) / sides * circumference
				var u1 := float(s + 1) / sides * circumference
				var corners: Array[Vector2i] = [Vector2i(i, s), Vector2i(i + 1, s), Vector2i(i, s + 1), Vector2i(i, s + 1), Vector2i(i + 1, s), Vector2i(i + 1, s + 1)]
				var uvs: Array[Vector2] = [Vector2(u0, v0), Vector2(u0, v1), Vector2(u1, v0), Vector2(u1, v0), Vector2(u0, v1), Vector2(u1, v1)]
				for vertex in 6:
					var corner := corners[vertex]
					draw.set_uv(uvs[vertex])
					var point: Vector3 = rings[corner.x][corner.y]
					var normal: Vector3 = normals[corner.x][corner.y]
					var color := Color(0.9, 0.88, 0.83) if s % 3 else Color(0.77, 0.75, 0.72)
					var moss := clampf((0.45 - point.y) / 0.45, 0, 1) * clampf(normal.y + 0.2, 0, 1) * (0.2 + 0.35 * _chance(s, depth + 19))
					draw.set_normal(normal)
					draw.set_color(color.lerp(Color(0.48, 0.62, 0.39), moss))
					draw.add_vertex(point)
	var mesh := draw.commit()
	var bark := StandardMaterial3D.new()
	bark.albedo_texture = BARK if build == 0 else WILLOW
	bark.normal_enabled = true
	bark.normal_texture = BARK_NORMAL if build == 0 else WILLOW_NORMAL
	bark.normal_scale = 0.65
	bark.vertex_color_use_as_albedo = true
	bark.roughness = 1.0
	bark.uv1_triplanar = false
	bark.texture_filter = BaseMaterial3D.TEXTURE_FILTER_LINEAR_WITH_MIPMAPS
	mesh.surface_set_material(0, bark)
	return mesh


func _foliage() -> Mesh:
	var found: Array[Dictionary] = []
	for limb: Dictionary in limbs:
		if limb.depth < 0:
			continue
		var points: Array[Vector3] = limb.points
		var nodes := maxi(1, roundi(points[0].distance_to(points[-1]) / 3))
		for i in range(nodes, maxi(0, roundi(nodes * (0.24 if limb.depth == 0 else 0.12))), -1):
			var t := float(i) / nodes
			if _width(limb, t) > (5.0 if limb.depth == 0 else 2.8):
				continue
			var place := t * (points.size() - 1)
			var k := mini(points.size() - 2, floori(place))
			var at: Vector3 = points[k].lerp(points[k + 1], place - k)
			if at.y < 20:
				continue
			var near := -1
			for j in found.size():
				if found[j].at.distance_squared_to(at) < SPRAY_APART * SPRAY_APART:
					near = j
					break
			if near >= 0:
				found[near].sum += at
				found[near].count += 1
			else:
				found.append({at = at, sum = at, count = 1})
	var center := Vector3.ZERO
	for group: Dictionary in found:
		group.at = group.sum / group.count
		center += group.at
	center /= maxf(1, found.size())
	var wide := 1.0
	for group: Dictionary in found:
		wide = maxf(wide, group.at.distance_to(center))
	var draw := SurfaceTool.new()
	draw.begin(Mesh.PRIMITIVE_TRIANGLES)
	for i in found.size():
		var at: Vector3 = found[i].at
		var out := (at - center).normalized()
		var rim := at.distance_to(center) / wide
		var face := (out * 0.8 + Vector3(_chance(i, 201) - 0.5, _chance(i, 202) * 0.6, _chance(i, 203) - 0.5)).normalized()
		var right := _square(face).rotated(face, _chance(i, 204) * TAU)
		var big := 2.5 + SPRAY_APART * (1.08 + 0.34 * minf(1, found[i].count / 8.0))
		for crossed in 2:
			var blade := right.rotated(face, crossed * TAU / 3.0)
			var up := (face.cross(blade) + Vector3.UP * 0.16).normalized()
			var ahead := blade.cross(up).normalized()
			if ahead.dot(out) < 0:
				ahead = -ahead
			var pick := mini(3, int(_chance(i, 205 + crossed) * 4))
			var size := big * (0.9 + _chance(i, 207 + crossed) * 0.25) * PIXEL
			var corners: Array[Vector3] = []
			for uv: Vector2 in [Vector2(0, 0), Vector2(1, 0), Vector2(1, 1), Vector2(0, 1)]:
				corners.append(at * PIXEL + blade * ((uv.x - 0.5) * 2 * size) + up * ((uv.y - 0.5) * 2 * size))
			var cup := at * PIXEL + ahead * size * 0.42
			for k in 4:
				for vertex: int in [k, (k + 1) % 4, 4]:
					var uv: Vector2 = Vector2(0.5, 0.5) if vertex == 4 else [Vector2(0, 0), Vector2(1, 0), Vector2(1, 1), Vector2(0, 1)][vertex]
					draw.set_uv(Vector2((pick + uv.x) / 4.0, uv.y))
					draw.set_color(Color(lerpf(0.55, 0.95, rim), lerpf(0.62, 1.0, rim), lerpf(0.61, 0.94, rim)))
					draw.add_vertex(cup if vertex == 4 else corners[vertex])
		for n in 36:
			var y := 1.0 - 2.0 * (n + 0.5) / 36.0
			var turn := n * GOLDEN + _chance(i * 31 + n, 221) * 0.7
			var flat := sqrt(maxf(0, 1 - y * y))
			var radial := Vector3(cos(turn) * flat, y * 0.8, sin(turn) * flat)
			var center_leaf := at * PIXEL + radial * big * PIXEL * (0.4 + _chance(i * 31 + n, 222) * 0.52)
			var axis := (radial * 0.55 + Vector3(
				_chance(i * 31 + n, 223) - 0.5,
				0.22 + _chance(i * 31 + n, 224) * 0.3,
				_chance(i * 31 + n, 225) - 0.5
			)).normalized()
			var across := axis.cross(out + Vector3(0.17, 0.29, 0.11)).normalized()
			var length := 0.07 + _chance(i * 31 + n, 226) * 0.045
			var broad := length * (0.3 + _chance(i * 31 + n, 227) * 0.12)
			var base := center_leaf - axis * length * 0.45
			var left := center_leaf + across * broad
			var right_tip := center_leaf - across * broad
			var tip := center_leaf + axis * length * 0.55
			var light := clampf(0.34 + rim * 0.28 + radial.y * 0.15 + _chance(i * 31 + n, 228) * 0.19, 0, 1)
			var color := Color(0.18, 0.29, 0.19).lerp(Color(0.68, 0.78, 0.37), light)
			for point: Vector3 in [base, left, right_tip, left, tip, right_tip]:
				draw.set_uv(Vector2(-1, 0))
				draw.set_color(color)
				draw.add_vertex(point)
	draw.generate_normals()
	var mesh := draw.commit()
	var leaves := ShaderMaterial.new()
	leaves.shader = LEAF_SHADER
	leaves.set_shader_parameter("atlas", LEAVES)
	mesh.surface_set_material(0, leaves)
	return mesh


func _width(limb: Dictionary, at: float) -> float:
	return lerpf(limb.foot, limb.tip, pow(at, limb.taper))


func _shed(width: float) -> Vector2:
	var kept := width / pow(1 + pow(SIBLING, 3), 1.0 / 3.0)
	return Vector2(kept, kept * SIBLING)


func _leaves(parent: float, kept: float, off: float) -> float:
	var raw := acos(clampf((pow(parent, 4) + pow(off, 4) - pow(kept, 4)) / (2 * parent * parent * off * off), -1, 1))
	return lerpf(lerpf(0.92, 0.48, sqrt(off / parent)), raw, 0.18)


func _pulled(way: Vector3, radius: float) -> Vector3:
	var to := (way + Vector3.UP * (0.2 - 0.42 * minf(1, radius / 9.5))).normalized()
	if to.y < -0.22:
		to.y = -0.22
	return to.normalized()


func _square(way: Vector3) -> Vector3:
	return Vector3(0.31, 0.17, 0.94).cross(way).normalized()


func _ease(value: float) -> float:
	var t := clampf(value, 0, 1)
	return t * t * t * (t * (t * 6 - 15) + 10)


func _drift(up: float, salt: int) -> float:
	var at := up / 14.0
	var i := floori(at)
	return lerpf(_chance(i, salt), _chance(i + 1, salt), _ease(at - i)) * 2 - 1


func _chance(step: int, salt: int) -> float:
	return fposmod(sin(float(step * 127 + salt * 311 + seed * 71)) * 43758.5, 1.0)
