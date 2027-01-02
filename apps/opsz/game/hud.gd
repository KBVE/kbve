extends CanvasLayer

signal chose(slot: int)
signal overrode
signal ran

const HELP := "MOVE  WASD    RUN  SHIFT    ZOOM  WHEEL / PINCH\nSTRIKE  SPACE / CLICK    DUEL  E / CLICK    BODY  B    MAP  M\nSKELETON RIG BY CREATIVEMACHINE, CC BY 4.0, CHANGED"
const LINES := 5
const INK := Color(0.91, 0.95, 0.91)
const MUTED := Color(0.64, 0.73, 0.68)
const AMBER := Color(0.96, 0.72, 0.35)

var word := Label.new()
var life := ProgressBar.new()
var vitals := Label.new()
var life_fill := StyleBoxFlat.new()
var bots := Label.new()
var notes := Label.new()
var hints := PanelContainer.new()
var panel := PanelContainer.new()
var mine := Label.new()
var theirs := Label.new()
var mine_bar := ProgressBar.new()
var theirs_bar := ProgressBar.new()
var story := Label.new()
var clock := Label.new()
var buttons := HFlowContainer.new()
var left := 0.0
var shown_seconds := -1
var timer_urgent := false
var vitals_low := false
var fading: Tween
var told: Array[String] = []


func _ready() -> void:
	_status_panel()
	_help_panel()
	for label: Label in [word, notes]:
		label.horizontal_alignment = HORIZONTAL_ALIGNMENT_CENTER
		label.add_theme_font_size_override("font_size", 22)
		label.add_theme_color_override("font_color", INK)
		label.add_theme_color_override("font_outline_color", Color(0.02, 0.04, 0.04))
		label.add_theme_constant_override("outline_size", 4)
		label.set_anchors_and_offsets_preset(Control.PRESET_TOP_WIDE, Control.PRESET_MODE_MINSIZE, 16)
		add_child(label)
	notes.offset_top = 56
	_duel_panel()


func _status_panel() -> void:
	var status := PanelContainer.new()
	status.position = Vector2(16, 16)
	status.add_theme_stylebox_override("panel", _card())
	add_child(status)
	var edge := _padding(12)
	status.add_child(edge)
	var side := VBoxContainer.new()
	side.add_theme_constant_override("separation", 7)
	edge.add_child(side)
	var heading := Label.new()
	heading.text = "OPERATIVE"
	heading.add_theme_font_size_override("font_size", 12)
	heading.add_theme_color_override("font_color", MUTED)
	side.add_child(heading)
	var row := HBoxContainer.new()
	row.add_theme_constant_override("separation", 12)
	side.add_child(row)
	var title := Label.new()
	title.text = "VITALS"
	title.add_theme_font_size_override("font_size", 13)
	title.add_theme_color_override("font_color", INK)
	row.add_child(title)
	vitals.horizontal_alignment = HORIZONTAL_ALIGNMENT_RIGHT
	vitals.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	vitals.add_theme_font_size_override("font_size", 13)
	vitals.add_theme_color_override("font_color", INK)
	row.add_child(vitals)
	life.custom_minimum_size = Vector2(246, 15)
	life.show_percentage = false
	life.add_theme_stylebox_override("background", _flat(Color(0.12, 0.17, 0.16), 4))
	life_fill = _flat(Color(0.32, 0.72, 0.48), 4)
	life.add_theme_stylebox_override("fill", life_fill)
	side.add_child(life)
	var allies := Label.new()
	allies.text = "COMPANIONS"
	allies.add_theme_font_size_override("font_size", 12)
	allies.add_theme_color_override("font_color", MUTED)
	side.add_child(allies)
	bots.add_theme_font_size_override("font_size", 13)
	bots.add_theme_color_override("font_color", INK)
	side.add_child(bots)


func _help_panel() -> void:
	hints.add_theme_stylebox_override("panel", _card())
	add_child(hints)
	var edge := _padding(10)
	hints.add_child(edge)
	var help := Label.new()
	help.text = HELP
	help.add_theme_font_size_override("font_size", 13)
	help.add_theme_color_override("font_color", MUTED)
	edge.add_child(help)
	hints.set_anchors_and_offsets_preset(Control.PRESET_BOTTOM_LEFT, Control.PRESET_MODE_MINSIZE, 16)
	hints.grow_vertical = Control.GROW_DIRECTION_BEGIN


func _duel_panel() -> void:
	panel.visible = false
	panel.custom_minimum_size = Vector2(660, 0)
	panel.add_theme_stylebox_override("panel", _card())
	panel.set_anchors_and_offsets_preset(Control.PRESET_CENTER_BOTTOM, Control.PRESET_MODE_MINSIZE, 48)
	panel.grow_horizontal = Control.GROW_DIRECTION_BOTH
	panel.grow_vertical = Control.GROW_DIRECTION_BEGIN
	add_child(panel)
	var edge := _padding(16)
	panel.add_child(edge)
	var rows := VBoxContainer.new()
	rows.add_theme_constant_override("separation", 9)
	edge.add_child(rows)
	var heading := Label.new()
	heading.text = "BOT DUEL"
	heading.add_theme_font_size_override("font_size", 12)
	heading.add_theme_color_override("font_color", MUTED)
	rows.add_child(heading)
	var sides := HBoxContainer.new()
	sides.add_theme_constant_override("separation", 24)
	rows.add_child(sides)
	for pair: Array in [[mine, mine_bar], [theirs, theirs_bar]]:
		var column := VBoxContainer.new()
		column.size_flags_horizontal = Control.SIZE_EXPAND_FILL
		pair[0].add_theme_color_override("font_color", INK)
		pair[0].add_theme_font_size_override("font_size", 16)
		_configure_bar(pair[1], Color(0.32, 0.72, 0.48) if pair[1] == mine_bar else Color(0.79, 0.36, 0.33))
		column.add_child(pair[0])
		column.add_child(pair[1])
		sides.add_child(column)
	story.custom_minimum_size.y = 64
	story.add_theme_color_override("font_color", MUTED)
	story.add_theme_font_size_override("font_size", 15)
	rows.add_child(story)
	buttons.add_theme_constant_override("h_separation", 8)
	buttons.add_theme_constant_override("v_separation", 8)
	rows.add_child(buttons)
	clock.add_theme_font_size_override("font_size", 13)
	clock.add_theme_color_override("font_color", AMBER)
	rows.add_child(clock)


func _process(dt: float) -> void:
	if panel.visible:
		left = maxf(left - dt, 0.0)
		var seconds := ceili(left)
		if seconds != shown_seconds:
			shown_seconds = seconds
			clock.text = "%d s to choose. The dead can hear this." % seconds
		var urgent := left <= 3.0
		if urgent != timer_urgent:
			timer_urgent = urgent
			clock.add_theme_color_override("font_color", Color(0.95, 0.38, 0.32) if urgent else AMBER)


func say(text: String) -> void:
	word.text = text


func note(text: String) -> void:
	notes.text = text
	notes.modulate.a = 1.0
	if fading:
		fading.kill()
	fading = create_tween()
	fading.tween_property(notes, "modulate:a", 0.0, 1.0).set_delay(3.0)


func health(now: Vector2i) -> void:
	if vitals.text.is_empty() or life.max_value != maxi(now.y, 1) or life.value != now.x:
		life.max_value = maxi(now.y, 1)
		life.value = now.x
		vitals.text = "%d / %d" % [now.x, now.y]
	var low := now.x * 3 <= now.y
	if low != vitals_low:
		vitals_low = low
		life_fill.bg_color = Color(0.87, 0.32, 0.28) if low else Color(0.32, 0.72, 0.48)


func muster(all: Array) -> void:
	var lines: Array[String] = []
	for bot: Dictionary in all:
		var state := "%d/%d" % [bot.hp, bot.max_hp] if bot.hp > 0 else "broken down, mending"
		lines.append("%s %s L%d  %s" % [">" if bot.active else " ", bot.name, bot.level, state])
	bots.text = "\n".join(lines)


func duel(now: Dictionary) -> void:
	if not panel.visible:
		told.clear()
	_fighter(now.mine, mine, mine_bar)
	_fighter(now.theirs, theirs, theirs_bar)
	for line: String in now.log:
		told.append(line)
	while told.size() > LINES:
		told.pop_front()
	story.text = "\n".join(told)
	if now.outcome != "Ongoing":
		panel.visible = false
		hints.visible = true
		note("" if told.is_empty() else told.back())
		return
	left = now.seconds
	shown_seconds = -1
	panel.visible = true
	hints.visible = false
	for old in buttons.get_children():
		buttons.remove_child(old)
		old.queue_free()
	for one: Dictionary in now.moves:
		var slot: int = one.slot
		_button("%s (%d)" % [one.name.capitalize(), one.pp], func() -> void: chose.emit(slot))
	_button("Override it", func() -> void: overrode.emit())
	_button("Run", func() -> void: ran.emit())


func close_duel() -> void:
	panel.visible = false
	hints.visible = true


func _fighter(one: Dictionary, label: Label, bar: ProgressBar) -> void:
	label.text = "%s L%d  %d/%d" % [one.name, one.level, one.hp, one.max_hp]
	bar.max_value = maxi(one.max_hp, 1)
	bar.value = one.hp


func _button(text: String, does: Callable) -> void:
	var button := Button.new()
	button.text = text
	button.focus_mode = Control.FOCUS_NONE
	button.add_theme_font_size_override("font_size", 14)
	button.add_theme_color_override("font_color", INK)
	button.add_theme_color_override("font_hover_color", INK)
	button.add_theme_color_override("font_pressed_color", INK)
	button.add_theme_stylebox_override("normal", _button_box(Color(0.12, 0.2, 0.19)))
	button.add_theme_stylebox_override("hover", _button_box(Color(0.2, 0.36, 0.31)))
	button.add_theme_stylebox_override("pressed", _button_box(Color(0.31, 0.5, 0.39)))
	button.pressed.connect(does)
	buttons.add_child(button)


func _configure_bar(bar: ProgressBar, color: Color) -> void:
	bar.show_percentage = false
	bar.custom_minimum_size.y = 12
	bar.add_theme_stylebox_override("background", _flat(Color(0.12, 0.17, 0.16), 4))
	bar.add_theme_stylebox_override("fill", _flat(color, 4))


func _padding(amount: int) -> MarginContainer:
	var edge := MarginContainer.new()
	for way: String in ["left", "right", "top", "bottom"]:
		edge.add_theme_constant_override("margin_" + way, amount)
	return edge


func _card() -> StyleBoxFlat:
	var box := _flat(Color(0.035, 0.065, 0.065, 0.9), 8)
	box.border_color = Color(0.35, 0.49, 0.42, 0.7)
	box.set_border_width_all(1)
	return box


func _button_box(color: Color) -> StyleBoxFlat:
	var box := _flat(color, 5)
	box.content_margin_left = 11
	box.content_margin_right = 11
	box.content_margin_top = 8
	box.content_margin_bottom = 8
	return box


func _flat(color: Color, radius: int) -> StyleBoxFlat:
	var box := StyleBoxFlat.new()
	box.bg_color = color
	box.set_corner_radius_all(radius)
	return box
