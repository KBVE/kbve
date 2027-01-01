extends CanvasLayer

signal chose(slot: int)
signal overrode
signal ran

const HELP := "WASD move   Shift run (loud)   Space or click: strike   E or click: duel a wild bot   B body   Wheel or pinch: zoom"
const LINES := 5

var word := Label.new()
var life := ProgressBar.new()
var bots := Label.new()
var notes := Label.new()
var panel := PanelContainer.new()
var mine := Label.new()
var theirs := Label.new()
var mine_bar := ProgressBar.new()
var theirs_bar := ProgressBar.new()
var story := Label.new()
var clock := Label.new()
var buttons := HFlowContainer.new()
var left := 0.0
var fading: Tween
var told: Array[String] = []


func _ready() -> void:
	var side := VBoxContainer.new()
	side.position = Vector2(16, 12)
	add_child(side)
	life.custom_minimum_size = Vector2(220, 22)
	side.add_child(life)
	side.add_child(bots)
	var help := Label.new()
	help.text = HELP
	help.modulate.a = 0.6
	help.set_anchors_and_offsets_preset(Control.PRESET_BOTTOM_LEFT, Control.PRESET_MODE_MINSIZE, 12)
	help.grow_vertical = Control.GROW_DIRECTION_BEGIN
	add_child(help)
	for label: Label in [word, notes]:
		label.horizontal_alignment = HORIZONTAL_ALIGNMENT_CENTER
		label.add_theme_font_size_override("font_size", 22)
		label.set_anchors_and_offsets_preset(Control.PRESET_TOP_WIDE, Control.PRESET_MODE_MINSIZE, 16)
		add_child(label)
	notes.offset_top = 56
	_duel_panel()


func _duel_panel() -> void:
	panel.visible = false
	panel.custom_minimum_size = Vector2(640, 0)
	panel.set_anchors_and_offsets_preset(Control.PRESET_CENTER_BOTTOM, Control.PRESET_MODE_MINSIZE, 48)
	panel.grow_horizontal = Control.GROW_DIRECTION_BOTH
	panel.grow_vertical = Control.GROW_DIRECTION_BEGIN
	add_child(panel)
	var edge := MarginContainer.new()
	for way: String in ["left", "right", "top", "bottom"]:
		edge.add_theme_constant_override("margin_" + way, 14)
	panel.add_child(edge)
	var rows := VBoxContainer.new()
	edge.add_child(rows)
	var sides := HBoxContainer.new()
	sides.add_theme_constant_override("separation", 24)
	rows.add_child(sides)
	for pair: Array in [[mine, mine_bar], [theirs, theirs_bar]]:
		var column := VBoxContainer.new()
		column.size_flags_horizontal = Control.SIZE_EXPAND_FILL
		column.add_child(pair[0])
		column.add_child(pair[1])
		sides.add_child(column)
	story.custom_minimum_size.y = 24 * LINES
	rows.add_child(story)
	rows.add_child(buttons)
	rows.add_child(clock)


func _process(dt: float) -> void:
	if panel.visible:
		left = maxf(left - dt, 0.0)
		clock.text = "%d s to choose. The dead can hear this." % ceili(left)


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
	life.max_value = maxi(now.y, 1)
	life.value = now.x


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
		note("" if told.is_empty() else told.back())
		return
	left = now.seconds
	panel.visible = true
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


func _fighter(one: Dictionary, label: Label, bar: ProgressBar) -> void:
	label.text = "%s L%d  %d/%d" % [one.name, one.level, one.hp, one.max_hp]
	bar.max_value = maxi(one.max_hp, 1)
	bar.value = one.hp


func _button(text: String, does: Callable) -> void:
	var button := Button.new()
	button.text = text
	button.focus_mode = Control.FOCUS_NONE
	button.pressed.connect(does)
	buttons.add_child(button)
