class_name Look
## Colours and controls, in one place.

const GROUND := Color("11151b")
const SHEET := Color("1a2029")
const RAISED := Color("262e3a")
const TEXT := Color("f2f5f8")
const QUIET := Color("a9b4c2")
const ACCENT := Color("4cc2ff")
const GOOD := Color("4ade80")
const FAIR := Color("facc15")
const POOR := Color("f87171")
const INK := Color("0b0e12")

## Casing and fill, by road class.
const ROADS: Array[Array] = [
	[Color("4f3410"), Color("d99a3c")],
	[Color("12161c"), Color("93a0b1")],
	[Color("12161c"), Color("6f7c8d")],
	[Color("12161c"), Color("525d6b")],
	[Color("12161c"), Color("414a56")],
	[Color("141920"), Color("333b46")],
]
## Fill and edge of what lies under the roads, in the order of `land::Kind`.
const LAND: Array[Array] = [
	[Color("0f2a40"), Color("0f2a40")],
	[Color("15291f"), Color("15291f")],
	[Color("1c2029"), Color("1c2029")],
	[Color("0f2a40"), Color("0f2a40")],
	[Color("15291f"), Color("15291f")],
	[Color("262d38"), Color("323b48")],
]


static func verdict(word: String) -> Color:
	return {"good": GOOD, "fair": FAIR}.get(word, POOR)


static func money(v: float, places: int = 2) -> String:
	var amount := ("%." + str(places) + "f") % absf(v)
	return ("-$" if v < 0.0 and amount.to_float() > 0.0 else "$") + amount


static func box(colour: Color, radius: int = 14, pad: int = 14) -> StyleBoxFlat:
	var b := StyleBoxFlat.new()
	b.bg_color = colour
	b.set_corner_radius_all(radius)
	b.set_content_margin_all(pad)
	return b


## Drawn over a control the keyboard is on.
static func ring(radius: int = 12) -> StyleBoxFlat:
	var b := StyleBoxFlat.new()
	b.draw_center = false
	b.border_color = TEXT
	b.set_border_width_all(2)
	b.set_corner_radius_all(radius)
	return b


static func text(words: String, size: int = 16, colour: Color = TEXT) -> Label:
	var l := Label.new()
	l.text = words
	l.add_theme_font_size_override("font_size", size)
	l.add_theme_color_override("font_color", colour)
	l.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	l.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	return l


static func button(words: String, on_press: Callable, main: bool = false) -> Button:
	var b := Button.new()
	b.text = words
	b.custom_minimum_size = Vector2(0, 52)
	b.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	# A drag that starts on a button still scrolls the panel.
	b.mouse_filter = Control.MOUSE_FILTER_PASS
	b.add_theme_stylebox_override("focus", ring())
	b.add_theme_font_size_override("font_size", 17)
	var fill := ACCENT if main else RAISED
	b.add_theme_stylebox_override("normal", box(fill, 12, 10))
	b.add_theme_stylebox_override("hover", box(fill.lightened(0.08), 12, 10))
	b.add_theme_stylebox_override("pressed", box(fill.darkened(0.25), 12, 10))
	for state: String in ["font_color", "font_hover_color", "font_pressed_color", "font_focus_color"]:
		b.add_theme_color_override(state, INK if main else TEXT)
	b.pressed.connect(on_press)
	return b


static func field(hint: String, number: bool = false) -> LineEdit:
	var f := LineEdit.new()
	f.placeholder_text = hint
	f.custom_minimum_size = Vector2(0, 50)
	f.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	f.add_theme_font_size_override("font_size", 17)
	f.add_theme_color_override("font_color", TEXT)
	f.add_theme_color_override("font_placeholder_color", QUIET)
	f.add_theme_stylebox_override("normal", box(RAISED, 10, 10))
	f.add_theme_stylebox_override("focus", ring(10))
	if number:
		f.virtual_keyboard_type = LineEdit.KEYBOARD_TYPE_NUMBER_DECIMAL
	return f


static func row(parts: Array[Control]) -> HBoxContainer:
	var h := HBoxContainer.new()
	h.add_theme_constant_override("separation", 10)
	for p in parts:
		h.add_child(p)
	return h


## A name and its value on one line.
static func fact(name: String, value: String, colour: Color = TEXT) -> HBoxContainer:
	var left := text(name, 15, QUIET)
	var right := text(value, 15, colour)
	left.size_flags_stretch_ratio = 0.7
	right.horizontal_alignment = HORIZONTAL_ALIGNMENT_RIGHT
	return row([left, right])


## The first letter of a name in a circle.
static func initial(of: String) -> PanelContainer:
	var p := PanelContainer.new()
	p.custom_minimum_size = Vector2(52, 52)
	p.size_flags_vertical = Control.SIZE_SHRINK_CENTER
	p.add_theme_stylebox_override("panel", box(ACCENT, 26, 0))
	var letter := text(of.left(1).to_upper(), 24, INK)
	letter.horizontal_alignment = HORIZONTAL_ALIGNMENT_CENTER
	letter.vertical_alignment = VERTICAL_ALIGNMENT_CENTER
	p.add_child(letter)
	return p


## This device's clock: ["Sat, Dec 27", "6:12 AM"].
static func when(ms: float) -> PackedStringArray:
	var bias: int = Time.get_time_zone_from_system()["bias"]
	var d := Time.get_datetime_dict_from_unix_time(int(ms / 1000.0) + bias * 60)
	var hour: int = d["hour"]
	return [
		"%s, %s %d" % [["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"][d["weekday"]], month(d["month"]), d["day"]],
		"%d:%02d %s" % [12 if hour % 12 == 0 else hour % 12, d["minute"], "AM" if hour < 12 else "PM"],
	]


static func month(number: int) -> String:
	return ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"][number - 1]
