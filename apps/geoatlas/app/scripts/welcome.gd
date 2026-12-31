class_name Welcome
extends ColorRect
## The start screen. Any tap or key closes it.

## The roads' licence wants this seen without looking for it, for five seconds
## or until dismissed: osmfoundation.org/wiki/Licence/Attribution_Guidelines
const ROADS := "Map data © OpenStreetMap contributors"
const SHOWN_S := 5.0

var _leaving := false


static func version() -> String:
	return ProjectSettings.get_setting("application/config/version", "")


func _ready() -> void:
	color = Look.GROUND
	z_index = 100
	set_anchors_and_offsets_preset(Control.PRESET_FULL_RECT)
	var name_of := Look.text("GeoAtlas", 44)
	name_of.horizontal_alignment = HORIZONTAL_ALIGNMENT_CENTER
	var logo := TextureRect.new()
	logo.texture = preload("res://kbve.svg")
	logo.texture_filter = CanvasItem.TEXTURE_FILTER_LINEAR_WITH_MIPMAPS
	logo.expand_mode = TextureRect.EXPAND_IGNORE_SIZE
	logo.stretch_mode = TextureRect.STRETCH_KEEP_ASPECT_CENTERED
	logo.custom_minimum_size = Vector2(150, 25)
	var middle := VBoxContainer.new()
	middle.alignment = BoxContainer.ALIGNMENT_CENTER
	middle.add_theme_constant_override("separation", 18)
	middle.set_anchors_preset(Control.PRESET_FULL_RECT)
	middle.add_child(name_of)
	middle.add_child(logo)
	add_child(middle)
	var corner := Look.text("Version %s\n%s" % [version(), ROADS], 14, Look.QUIET)
	corner.horizontal_alignment = HORIZONTAL_ALIGNMENT_RIGHT
	corner.set_anchors_and_offsets_preset(Control.PRESET_BOTTOM_WIDE)
	corner.grow_vertical = Control.GROW_DIRECTION_BEGIN
	corner.offset_left = 20
	corner.offset_right = -20
	corner.offset_bottom = -32
	add_child(corner)
	# Counted once it is on screen: the first frame can be slow.
	for i in 2:
		await get_tree().process_frame
	get_tree().create_timer(SHOWN_S).timeout.connect(leave)


func leave() -> void:
	if _leaving:
		return
	_leaving = true
	var fade := create_tween()
	fade.tween_property(self, "modulate:a", 0.0, 0.25)
	fade.tween_callback(queue_free)
