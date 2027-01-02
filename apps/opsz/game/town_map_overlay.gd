extends CanvasLayer

const MAP_SHADER: Shader = preload("res://town_map_overlay.gdshader")
const INK := Color(0.91, 0.95, 0.91)

var panel := Panel.new()
var title := Label.new()
var view := ColorRect.new()
var paint := ShaderMaterial.new()
var link: TownLink
var expanded := false
var world_size := Vector2i.ZERO


func _ready() -> void:
	link = get_parent().get_node("Link") as TownLink
	world_size = TownMap.size()
	var trees: Array[Vector2i] = TownMap.trees()
	var data := Image.create(world_size.x, world_size.y, false, Image.FORMAT_RGBA8)
	for y in world_size.y:
		for x in world_size.x:
			var at := Vector2i(x, y)
			data.set_pixel(x, y, Color(float(TownMap.cell(at)) / 255.0, 1.0 if trees.has(at) else 0.0, 0.0))
	paint.shader = MAP_SHADER
	paint.set_shader_parameter("map_data", ImageTexture.create_from_image(data))
	paint.set_shader_parameter("map_size", Vector2(world_size))
	var card := StyleBoxFlat.new()
	card.bg_color = Color(0.035, 0.065, 0.065, 0.92)
	card.border_color = Color(0.35, 0.49, 0.42, 0.8)
	card.set_border_width_all(1)
	card.set_corner_radius_all(8)
	panel.add_theme_stylebox_override("panel", card)
	panel.mouse_filter = Control.MOUSE_FILTER_IGNORE
	add_child(panel)
	title.text = "TOWN MAP   M TO EXPAND"
	title.position = Vector2(12, 9)
	title.add_theme_font_size_override("font_size", 12)
	title.add_theme_color_override("font_color", INK)
	title.mouse_filter = Control.MOUSE_FILTER_IGNORE
	panel.add_child(title)
	view.position = Vector2(8, 32)
	view.material = paint
	view.mouse_filter = Control.MOUSE_FILTER_IGNORE
	panel.add_child(view)
	get_viewport().size_changed.connect(_layout)
	_layout()


func _process(_dt: float) -> void:
	if link.placed():
		var foot := link.foot()
		paint.set_shader_parameter("player_at", Vector2(foot.x, foot.z))


func _unhandled_input(event: InputEvent) -> void:
	if event is InputEventKey and event.pressed and not event.echo and event.physical_keycode == KEY_M:
		expanded = not expanded
		_layout()
		get_viewport().set_input_as_handled()


func _layout() -> void:
	var screen := get_viewport().get_visible_rect().size
	var width := minf(screen.x - 32.0, 240.0)
	if expanded:
		width = minf(minf(screen.x - 32.0, (screen.y - 72.0) * float(world_size.x) / float(world_size.y)), 720.0)
	width = maxf(width, 120.0)
	var height := width * float(world_size.y) / float(world_size.x)
	view.size = Vector2(width, height)
	panel.size = view.size + Vector2(16, 40)
	panel.position = (screen - panel.size) * 0.5 if expanded else Vector2(screen.x - panel.size.x - 16, 16)
	title.text = "TOWN MAP   M TO CLOSE" if expanded else "TOWN MAP   M TO EXPAND"
