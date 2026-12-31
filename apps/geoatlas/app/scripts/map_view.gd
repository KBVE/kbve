class_name MapView
extends Control
## Houston: drag to pan, pinch, scroll or double tap to zoom, and it follows the
## driver until dragged. With a keyboard, + and - zoom and the arrows pan.

const NEAREST := 1.6
const FURTHEST := 0.0045
const STEP := 1.5
const MOST_LABELS := 60
## Names are found this far past each edge, in views, and again before it is used up.
const MARGIN := 0.3
## What the map covers, in metres east and south of downtown: the box in `bake.rs`.
const COVERED := Rect2(-56_000, -71_100, 125_500, 133_400)

var following := true
var outside := false
var pins: Array[Dictionary] = []

var _roads := RoadLayer.new()
var _names := Control.new()
var _over := Control.new()
var _centre := Vector2.ZERO
var _zoom := 0.012
var _here := Vector2.INF
var _touches: Dictionary[int, Vector2] = {}
var _labels: Array[Dictionary] = []
var _named_at := Vector2.INF
## Where names are drawn from. Near the view: the layer is not drawn at all once
## its origin is far off the screen.
var _origin := Vector2.ZERO
var _named_zoom := 0.0
var _names_wait := 0.0
var _stale := true
var _drawn_zoom := 0.0


func _ready() -> void:
	clip_contents = true
	focus_mode = Control.FOCUS_CLICK
	add_child(_roads)
	_names.mouse_filter = Control.MOUSE_FILTER_IGNORE
	_names.z_index = 19
	_names.draw.connect(_draw_names)
	add_child(_names)
	_over.set_anchors_preset(Control.PRESET_FULL_RECT)
	_over.mouse_filter = Control.MOUSE_FILTER_IGNORE
	_over.z_index = 20
	_over.draw.connect(_draw_over)
	add_child(_over)
	for i in Look.ROADS.size():
		_roads.paint(i, Look.ROADS[i][0], Look.ROADS[i][1])
	for change: Signal in [_roads.loaded, resized]:
		change.connect(func() -> void:
			_named_at = Vector2.INF
			_stale = true)
	for i in Look.LAND.size():
		_roads.paint_land(i, Look.LAND[i][0], Look.LAND[i][1])
	_roads.load_packs(
		FileAccess.get_file_as_bytes("res://map/houston.pack"), FileAccess.get_file_as_bytes("res://map/houston.land"))


func _process(delta: float) -> void:
	if _stale:
		_stale = false
		_roads.look(_centre, _zoom, size)
		# Names ride along; only a zoom has to write them anew.
		_names.position = _on_screen(_origin)
		if _zoom != _drawn_zoom:
			_drawn_zoom = _zoom
			_names.queue_redraw()
		if not pins.is_empty() or _here != Vector2.INF:
			_over.queue_redraw()
	_names_wait -= delta
	if _names_wait <= 0.0 and _names_are_old():
		_names_wait = 0.15
		_named_at = _centre
		_origin = _centre
		_names.position = _on_screen(_origin)
		_named_zoom = _zoom
		_labels = _roads.labels(MOST_LABELS, MARGIN)
		_names.queue_redraw()


func _names_are_old() -> bool:
	var gone := (_centre - _named_at).abs() * _zoom / size
	return _zoom != _named_zoom or maxf(gone.x, gone.y) > MARGIN / 2.0


func is_ready_to_show() -> bool:
	return not (_stale or _roads.is_busy() or _names_are_old())


func failed() -> bool:
	return _roads.has_failed()


func driver_at(lat: float, lon: float) -> void:
	var at := _roads.flat(lat, lon)
	outside = not COVERED.has_point(at)
	# Less than a pixel is a parked car's GPS wandering, not worth a redraw.
	if outside or at.distance_to(_here) * _zoom < 1.0:
		return
	if _here == Vector2.INF:
		_zoom = 0.35
	_here = at
	_over.queue_redraw()
	if following:
		look_at_place(at, _zoom)


func follow() -> void:
	following = true
	if _here != Vector2.INF:
		look_at_place(_here, maxf(_zoom, 0.25))


func look_at_place(at: Vector2, zoom: float) -> void:
	_centre = at
	_zoom = clampf(zoom, FURTHEST, NEAREST)
	_stale = true


## Pins a street crossing. False when the map cannot tell where it is.
func pin(text: String, colour: Color, lat: float, lon: float) -> bool:
	var found := _roads.crossing(text, lat, lon)
	if found.is_empty():
		return false
	pins.append({"at": _roads.flat(found[0], found[1]), "colour": colour})
	_over.queue_redraw()
	return true


func clear_pins() -> void:
	pins.clear()
	_over.queue_redraw()


func zoom_in() -> void:
	_zoom_near(size / 2.0, STEP)


func zoom_out() -> void:
	_zoom_near(size / 2.0, 1.0 / STEP)


func _gui_input(event: InputEvent) -> void:
	if event is InputEventScreenTouch:
		if event.pressed:
			_touches[event.index] = event.position
			if event.double_tap and _touches.size() == 1:
				_zoom_near(event.position, STEP)
		else:
			_touches.erase(event.index)
	elif event is InputEventScreenDrag and _touches.has(event.index):
		_drag(event.index, event.position)
	elif event is InputEventMagnifyGesture:
		_zoom_near(event.position, event.factor)
	elif event is InputEventPanGesture:
		# A Mac trackpad's scroll; on Windows and Linux it comes as a wheel.
		_zoom_near(event.position, exp(-event.delta.y * 0.15))
	elif event is InputEventMouseButton and event.pressed:
		var turned := pow(1.15, clampf(event.factor, 0.1, 4.0) if event.factor > 0.0 else 1.0)
		if event.button_index == MOUSE_BUTTON_WHEEL_UP:
			_zoom_near(event.position, turned)
		elif event.button_index == MOUSE_BUTTON_WHEEL_DOWN:
			_zoom_near(event.position, 1.0 / turned)
	elif event is InputEventKey and _key(event):
		accept_event()


func _unhandled_key_input(event: InputEvent) -> void:
	if event is InputEventKey and _key(event):
		get_viewport().set_input_as_handled()


func _key(event: InputEventKey) -> bool:
	if not event.pressed or event.is_command_or_control_pressed():
		return false
	var pan := Vector2.ZERO
	match event.keycode:
		KEY_PLUS, KEY_EQUAL, KEY_KP_ADD:
			zoom_in()
		KEY_MINUS, KEY_KP_SUBTRACT:
			zoom_out()
		KEY_LEFT:
			pan = Vector2.LEFT
		KEY_RIGHT:
			pan = Vector2.RIGHT
		KEY_UP:
			pan = Vector2.UP
		KEY_DOWN:
			pan = Vector2.DOWN
		_:
			return false
	if pan:
		following = false
		_centre += pan * 80.0 / _zoom
		_stale = true
	return true


func _drag(index: int, to: Vector2) -> void:
	var before: Vector2 = _touches[index]
	_touches[index] = to
	following = false
	if _touches.size() == 1:
		_centre -= (to - before) / _zoom
		_stale = true
		return
	for other: int in _touches:
		if other != index:
			var still: Vector2 = _touches[other]
			_centre -= (to - before) / 2.0 / _zoom
			_zoom_at((to + still) / 2.0, to.distance_to(still) / maxf(before.distance_to(still), 1.0))
			return


## About `at`, or about the driver while the map follows them.
func _zoom_near(at: Vector2, by: float) -> void:
	_zoom_at(_on_screen(_here) if following and _here != Vector2.INF else at, by)


func _zoom_at(at: Vector2, by: float) -> void:
	var from_middle := at - size / 2.0
	var under := _centre + from_middle / _zoom
	_zoom = clampf(_zoom * by, FURTHEST, NEAREST)
	_centre = under - from_middle / _zoom
	_stale = true


func _on_screen(at: Vector2) -> Vector2:
	return (at - _centre) * _zoom + size / 2.0


func _draw_names() -> void:
	var font := get_theme_default_font()
	for l in _labels:
		var px := 14 if l["class"] < 3 else 12
		var words: String = l["text"]
		var wide := font.get_string_size(words, HORIZONTAL_ALIGNMENT_LEFT, -1, px).x
		_names.draw_set_transform((l["at"] - _origin) * _zoom, l["angle"])
		var from := Vector2(-wide / 2.0, px * 0.35)
		_names.draw_string_outline(font, from, words, HORIZONTAL_ALIGNMENT_LEFT, -1, px, 6, Look.GROUND)
		_names.draw_string(font, from, words, HORIZONTAL_ALIGNMENT_LEFT, -1, px, Look.TEXT)


func _draw_over() -> void:
	for p in pins:
		var at := _on_screen(p["at"])
		_over.draw_circle(at, 11.0, Look.INK, true, -1.0, true)
		_over.draw_circle(at, 8.0, p["colour"], true, -1.0, true)
	if _here != Vector2.INF:
		var at := _on_screen(_here)
		_over.draw_circle(at, 12.0, Color.WHITE, true, -1.0, true)
		_over.draw_circle(at, 8.5, Look.ACCENT, true, -1.0, true)
