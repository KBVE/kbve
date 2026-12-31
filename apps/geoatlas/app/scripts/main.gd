extends Control
## The one screen: the map, the shift's numbers on top, and what to do next below.

enum Sheet { NOW, ADD, TERMS, SHIFTS, NOTES, NOTE, ACCOUNT, DRIVER, CAR, CREDITS }

const TABS: Array[Array] = [["Drive", Sheet.NOW], ["Shifts", Sheet.SHIFTS], ["Notes", Sheet.NOTES], ["Account", Sheet.ACCOUNT]]
const PROVIDERS := {"google": "Google", "discord": "Discord", "github": "GitHub", "twitch": "Twitch", "email": "Email"}
const SITE := "https://kbve.com/"
const ROADS_LICENCE := "https://www.openstreetmap.org/copyright"

## From this width the panels keep to the left and the map has the rest.
const WIDE := 700.0
const PANEL := 400.0
## The panels need this much; a smaller window, the editor's say, is scaled to it.
const NARROWEST := 380.0
const DOWNTOWN := [29.7604, -95.3698]

var book := ShiftBook.new()
var droid: Object = null
var map := MapView.new()
var account := KbveAccount.new()
var snap: Dictionary = {}
var keep_in := OS.get_user_data_dir()

var _welcome: Welcome = null
var _bars := VBoxContainer.new()
var _head := PanelContainer.new()
var _tools: HBoxContainer
var _top := Look.text("", 18)
var _sub := Look.text("", 14, Look.QUIET)
var _sheet := PanelContainer.new()
var _scroll := ScrollContainer.new()
var _body := VBoxContainer.new()
var _tabs: Array[Button] = []
var _which := Sheet.NOW
var _shown := -1
var _drawn := ""
var _pinned := ""
var _marked := ""
var _problem := ""
## The note in the form, empty for a new one, and the sheet it was opened from.
var _note: Dictionary = {}
var _note_from := Sheet.NOTES
## The car in the form, empty for a new one.
var _car: Dictionary = {}
var _refused := ""
## The keyboard is in use, so what it is on is shown and kept.
var _keys := false
var _wait := 0.0
var _seen: Array = []


func _ready() -> void:
	_lay_out()
	welcome()
	_problem = book.open(keep_in)
	if Engine.has_singleton("GeoAtlasDroid"):
		droid = Engine.get_singleton("GeoAtlasDroid")
	account.changed.connect(_account_changed)
	account.failed.connect(_account_failed)
	account.keep_in = keep_in
	add_child(account)
	refresh()
	if snap.get("on_shift", false) and droid:
		droid.startShift()


func _process(delta: float) -> void:
	_wait -= delta
	if _wait <= 0.0:
		_wait = 0.5
		if _state() != _seen or not _pins_are_drawn():
			refresh()


func _notification(what: int) -> void:
	if what == NOTIFICATION_APPLICATION_RESUMED:
		_wait = 0.0
	elif what == NOTIFICATION_APPLICATION_PAUSED or what == NOTIFICATION_EXIT_TREE:
		book.flush()
	elif what == NOTIFICATION_WM_GO_BACK_REQUEST:
		show_sheet(Sheet.NOW)


## What the service or the account can change behind the screen's back.
func _state() -> Array:
	return [book.revision(), sharing(), account.is_waiting(), account.access_token().is_empty()]


func refresh() -> void:
	_seen = _state()
	var text := book.snapshot()
	if text.is_empty():
		_top.text = "Your shifts could not be opened"
		_sub.text = _problem
		return
	snap = JSON.parse_string(text)
	var fix: Variant = snap["fix"]
	if fix:
		map.driver_at(fix["at"]["lat"], fix["at"]["lon"])
	_numbers()
	_pin()
	_mark_tabs()
	# A half-filled form is left alone, whatever arrives meanwhile.
	var state := str(_which)
	match _which:
		Sheet.NOW:
			state = str([_which, snap["on_shift"], snap["driver"], snap["terms"], snap["offer"], snap["order"], snap["about"], snap["screen_blank"], sharing()])
		Sheet.SHIFTS:
			state = str([_which, snap["on_shift"], snap["started_ms"], snap["delivered"], snap["miles"], snap["terms"]])
		Sheet.NOTES:
			state = str([_which, book.notes()])
		Sheet.DRIVER:
			state = str([_which, snap["driver"]])
		Sheet.ACCOUNT:
			state = str([_which, account.details(), account.is_waiting(), _refused, snap["driver"]["name"]])
	if state != _drawn:
		_drawn = state
		_draw_sheet()


func sharing() -> bool:
	return droid != null and droid.isSharing()


func show_sheet(which: Sheet) -> void:
	_which = which
	refresh()


## A phone counts miles by GPS and reads offers; a laptop does neither.
func _device() -> String:
	return "phone" if OS.has_feature("mobile") else "computer"


func _tab() -> int:
	return {Sheet.SHIFTS: 1, Sheet.NOTES: 2, Sheet.NOTE: 2, Sheet.ACCOUNT: 3, Sheet.DRIVER: 3, Sheet.CAR: 3, Sheet.CREDITS: 3}.get(_which, 0)


func _open_tab(at: int) -> void:
	show_sheet(TABS[posmod(at, TABS.size())][1])


func _mark_tabs() -> void:
	# Styling a button draws the screen again, also when it looks the same.
	var marked := str([_tab(), snap["offer"] != null])
	if marked == _marked:
		return
	_marked = marked
	for i in _tabs.size():
		var here := i == _tab()
		# An offer that came while another tab was open.
		var news: bool = i == 0 and not here and snap["offer"] != null
		_tabs[i].text = TABS[i][0] + (" •" if news else "")
		_tabs[i].add_theme_stylebox_override("normal", Look.box(Look.RAISED if here else Look.SHEET, 12, 8))
		for part: String in ["font_color", "font_focus_color", "font_hover_color"]:
			_tabs[i].add_theme_color_override(part, Look.TEXT if here else (Look.GOOD if news else Look.QUIET))


## Ctrl+Tab and Ctrl or Cmd with 1 to 4 change tabs, from a text field too.
func _input(event: InputEvent) -> void:
	# The tap that closes the start screen presses nothing under it.
	if is_instance_valid(_welcome):
		if event.is_pressed():
			_welcome.leave()
			get_viewport().set_input_as_handled()
		return
	if event is InputEventMouseButton or event is InputEventScreenTouch:
		_keys = false
		if event.is_released():
			_let_go.call_deferred()
	var key := event as InputEventKey
	if not key or not key.pressed:
		return
	_keys = true
	if key.keycode == KEY_TAB and key.ctrl_pressed:
		_open_tab(_tab() + (-1 if key.shift_pressed else 1))
	elif (key.ctrl_pressed or key.meta_pressed) and key.keycode >= KEY_1 and key.keycode < KEY_1 + TABS.size():
		_open_tab(key.keycode - KEY_1)
	else:
		return
	get_viewport().set_input_as_handled()


## A clicked button keeps no focus, so the arrow keys go on moving the map.
func _let_go() -> void:
	var on := get_viewport().gui_get_focus_owner()
	if on is Button and not _keys:
		on.release_focus()


func _unhandled_key_input(event: InputEvent) -> void:
	if event.is_action_pressed("ui_cancel") and _which != Sheet.NOW:
		show_sheet(Sheet.NOW)


func welcome() -> void:
	_welcome = Welcome.new()
	add_child(_welcome)


## A laptop gets a laptop's window, in its own points instead of a stretched phone.
func _open_window() -> void:
	var window := get_window()
	window.content_scale_mode = Window.CONTENT_SCALE_MODE_DISABLED
	if DisplayServer.get_name() == "headless" or Engine.is_embedded_in_editor():
		return
	var points := _screen_points()
	var room := DisplayServer.screen_get_usable_rect(window.current_screen)
	window.min_size = Vector2i(Vector2(NARROWEST, 560) * points)
	window.size = Vector2i((Vector2(1180, 780) * points).min(Vector2(room.size) * 0.9))
	window.position = room.position + Vector2i((room.size - window.size) * 0.5)


## Pixels to a point.
func _screen_points() -> float:
	return maxf(DisplayServer.screen_get_scale(get_window().current_screen), 1.0)


func _fit_screen() -> void:
	var points := maxf(minf(_screen_points(), get_window().size.x / NARROWEST), 0.5)
	if not is_equal_approx(get_window().content_scale_factor, points):
		get_window().content_scale_factor = points


func _lay_out() -> void:
	if not OS.has_feature("mobile"):
		_open_window()
	set_anchors_preset(Control.PRESET_FULL_RECT)
	map.set_anchors_preset(Control.PRESET_FULL_RECT)
	add_child(map)
	_bars.set_anchors_preset(Control.PRESET_FULL_RECT)
	_bars.mouse_filter = Control.MOUSE_FILTER_IGNORE
	_bars.z_index = 30
	add_child(_bars)
	_head.add_theme_stylebox_override("panel", Look.box(Look.SHEET))
	var numbers := VBoxContainer.new()
	numbers.add_child(_top)
	numbers.add_child(_sub)
	_head.add_child(numbers)
	_bars.add_child(_head)
	var gap := Control.new()
	gap.size_flags_vertical = Control.SIZE_EXPAND_FILL
	gap.mouse_filter = Control.MOUSE_FILTER_IGNORE
	_bars.add_child(gap)
	var follow := Look.button("Center on me", map.follow)
	var further := Look.button("−", map.zoom_out)
	var nearer := Look.button("+", map.zoom_in)
	further.tooltip_text = "Zoom out"
	nearer.tooltip_text = "Zoom in"
	for b: Button in [further, nearer]:
		b.custom_minimum_size.x = 52
		b.focus_mode = Control.FOCUS_NONE
		b.add_theme_font_size_override("font_size", 24)
	_tools = Look.row([further, nearer, follow])
	_tools.set_anchors_preset(Control.PRESET_TOP_RIGHT)
	_tools.grow_horizontal = Control.GROW_DIRECTION_BEGIN
	_tools.z_index = 30
	add_child(_tools)
	_head.resized.connect(_fit_tools)
	_sheet.add_theme_stylebox_override("panel", Look.box(Look.SHEET, 18, 16))
	_body.add_theme_constant_override("separation", 10)
	_body.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	_body.minimum_size_changed.connect(_fit_sheet)
	_scroll.horizontal_scroll_mode = ScrollContainer.SCROLL_MODE_DISABLED
	_scroll.follow_focus = true
	_scroll.add_theme_constant_override("scrollbar_h_separation", 8)
	_scroll.add_child(_body)
	_sheet.add_child(_scroll)
	_bars.add_child(_sheet)
	var bar := PanelContainer.new()
	bar.add_theme_stylebox_override("panel", Look.box(Look.SHEET, 18, 6))
	for i in TABS.size():
		var b := Look.button(TABS[i][0], _open_tab.bind(i))
		b.custom_minimum_size.y = 48
		b.tooltip_text = "Ctrl+%d" % (i + 1) if _device() == "computer" else ""
		_tabs.append(b)
	var tabs: Array[Control] = []
	tabs.assign(_tabs)
	bar.add_child(Look.row(tabs))
	_bars.add_child(bar)
	get_viewport().size_changed.connect(_fit)
	_fit()


## Clear of the camera cutout and the gesture bar.
func _fit() -> void:
	var window := Vector2(DisplayServer.window_get_size())
	var safe := Rect2(DisplayServer.get_display_safe_area())
	var scale_by := get_viewport_rect().size.y / maxf(window.y, 1.0)
	var phone := OS.has_feature("mobile")
	if not phone:
		_fit_screen()
	var wide := get_viewport_rect().size.x >= WIDE
	_bars.anchor_right = 0.0 if wide else 1.0
	_bars.offset_left = 10
	_bars.offset_right = 10 + PANEL if wide else -10.0
	_bars.offset_top = 10 + (safe.position.y * scale_by if phone else 0.0)
	_bars.offset_bottom = -10 - (maxf(window.y - safe.end.y, 0.0) * scale_by if phone else 0.0)
	_fit_sheet()
	_fit_tools()


## In the map's top corner, where no panel growing from below moves them.
func _fit_tools() -> void:
	var wide := get_viewport_rect().size.x >= WIDE
	_tools.offset_right = -10
	_tools.offset_top = _bars.offset_top + (0.0 if wide else _head.size.y + 10.0)


## As tall as it needs, up to half the window; then it scrolls.
func _fit_sheet() -> void:
	_scroll.custom_minimum_size.y = minf(_body.get_combined_minimum_size().y, get_viewport_rect().size.y * 0.5)


func _numbers() -> void:
	if snap["save_failed"]:
		_top.text = "Not saving: the %s's storage may be full" % _device()
	elif snap["on_shift"] and not droid:
		_top.text = "%s earned" % Look.money(snap["earned"])
	elif snap["on_shift"]:
		_top.text = "%s earned, %.1f mi" % [Look.money(snap["earned"]), snap["miles"]]
	else:
		var name: String = snap["driver"]["name"]
		_top.text = "Off shift, %s" % name if name else "Off shift"
	var kept := "%s after car costs, %d delivered" % [Look.money(snap["net"]), snap["delivered"]]
	if map.failed():
		_sub.text = "The map file could not be read"
	elif not droid:
		if snap["on_shift"]:
			_sub.text = "%d delivered. Miles are counted on a phone." % snap["delivered"]
		elif _has_last_shift():
			_sub.text = "Last shift: %s, %d delivered" % [Look.money(snap["earned"]), snap["delivered"]]
		else:
			_sub.text = "Start a shift to keep track of your orders"
	elif map.outside:
		_sub.text = "You are outside the map, which covers Houston. Miles still count."
	elif snap["on_shift"] or _has_last_shift():
		_sub.text = kept if snap["on_shift"] else "Last shift: %s, %.1f mi, %s" % [Look.money(snap["earned"]), snap["miles"], kept]
	else:
		_sub.text = "Start a shift to count miles and read offers"


## One that ended with nothing in it is not worth a word.
func _has_last_shift() -> bool:
	return snap["delivered"] > 0 or snap["miles"] >= 0.05


func _pinned_offer() -> Variant:
	if snap["order"]:
		return snap["order"]["offer"]
	return snap["offer"][0] if snap["offer"] else null


func _pins_are_drawn() -> bool:
	return snap.is_empty() or _pinned == (str(_pinned_offer()) if _pinned_offer() else "")


func _pin() -> void:
	if _pins_are_drawn() or not map.is_ready_to_show():
		return
	var offer: Variant = _pinned_offer()
	_pinned = str(offer) if offer else ""
	map.clear_pins()
	if not offer:
		return
	var near: Array = [snap["fix"]["at"]["lat"], snap["fix"]["at"]["lon"]] if snap["fix"] else DOWNTOWN
	map.pin(offer["pickup"], Look.FAIR, near[0], near[1])
	map.pin(offer["dropoff"], Look.GOOD, near[0], near[1])


func _can_focus() -> Array[Control]:
	var out: Array[Control] = []
	for c: Control in _body.find_children("*", "Control", true, false):
		if (c is Button or c is LineEdit) and c.focus_mode == Control.FOCUS_ALL:
			out.append(c)
	return out


func _draw_sheet() -> void:
	var was := _can_focus().find(get_viewport().gui_get_focus_owner())
	var same := _shown == _which
	_shown = _which
	_fill_sheet()
	if not same:
		_scroll.scroll_vertical = 0
	var now := _can_focus()
	if now.is_empty():
		return
	if _keys and same and was >= 0:
		now[mini(was, now.size() - 1)].grab_focus()
	elif not same and _device() == "computer" and now[0] is LineEdit:
		now[0].grab_focus()


func _fill_sheet() -> void:
	for c in _body.get_children():
		_body.remove_child(c)
		c.queue_free()
	match _which:
		Sheet.ADD:
			_add_form()
		Sheet.TERMS:
			_terms_form()
		Sheet.SHIFTS:
			_shifts()
		Sheet.NOTES:
			_notes()
		Sheet.NOTE:
			_note_form()
		Sheet.ACCOUNT:
			_account()
			_put(Look.row([
				Look.button("Name and cars", show_sheet.bind(Sheet.DRIVER)),
				Look.button("About and credits", show_sheet.bind(Sheet.CREDITS)),
			]))
		Sheet.DRIVER:
			_driver()
		Sheet.CAR:
			_car_form()
		Sheet.CREDITS:
			_credits()
		_:
			_now()


func _now() -> void:
	if not snap["on_shift"]:
		_put(Look.button("Start shift", _start, true))
		var car := _car_in_use()
		if car:
			_put(Look.text("In the %s, %s a mile" % [car["name"], Look.money(car["cost_per_mile"])], 15, Look.QUIET))
		_put(Look.button("What an order must pay", show_sheet.bind(Sheet.TERMS)))
		return
	if snap["offer"]:
		_offer(snap["offer"][0], snap["offer"][1])
	elif snap["order"]:
		_order(snap["order"])
	else:
		_reading()
	if not snap["order"]:
		var add := Look.button("Type an order", show_sheet.bind(Sheet.ADD))
		_put(Look.row([add, Look.button("End shift", _stop)]))


func _reading() -> void:
	if not droid:
		_put(Look.text("Offers are read on an Android phone. Here, type them in.", 16, Look.QUIET))
	elif not sharing():
		_put(Look.text("Read offers for me", 20))
		_put(Look.text(
			"Android will ask what to share. Choose a single app, then Uber Driver. An older phone "
			+ "shares the whole screen. It is read on this phone, and no pictures are kept.", 15, Look.QUIET))
		_put(Look.button("Share Uber Driver", func() -> void: droid.shareScreen(), true))
	elif snap["screen_blank"]:
		_put(Look.text("Nothing to read", 20, Look.FAIR))
		_put(Look.text("The app you shared shows no text. It may block screen sharing.", 15, Look.QUIET))
		_put(Look.button("Stop reading", func() -> void: droid.stopSharing()))
	else:
		_put(Look.text("Watching for offers", 20))
		_put(Look.text("Go back to Uber Driver. A notice tells you what each offer pays.", 15, Look.QUIET))
		_put(Look.button("Stop reading", func() -> void: droid.stopSharing()))


func _offer(offer: Dictionary, worth: Dictionary) -> void:
	var word: String = worth["verdict"]
	_about()
	_put(Look.text("%s: %s a mile" % [word.capitalize(), Look.money(worth["per_mile"])], 26, Look.verdict(word)))
	_put(Look.text("%s for %.1f mi and %d min. After car costs %s, or %s an hour." % [
		Look.money(offer["pay_cents"] / 100.0), offer["miles"], offer["minutes"],
		Look.money(worth["net"]), Look.money(worth["per_hour"], 0)]))
	_places(offer)
	_put(Look.row([
		Look.button("Skip", _do.bind(book.dismiss)),
		Look.button("I took it", _do.bind(book.take_shown), true),
	]))


func _order(order: Dictionary) -> void:
	var id := int(order["id"])
	var going: bool = order["stage"] == "topickup"
	var offer: Dictionary = order["offer"]
	var place: String = offer["pickup"] if going else offer["dropoff"]
	_put(Look.text("Go to pickup" if going else "Go to drop-off", 15, Look.QUIET))
	_put(Look.text(place if place else "No address was read", 22))
	if going:
		_about()
	var tools: Array[Control] = []
	if place:
		tools.append(Look.button("Directions", _directions.bind(place)))
	if offer["pickup"]:
		tools.append(Look.button("Add a note", _write_note.bind({"place": offer["pickup"]}, Sheet.NOW)))
	if not tools.is_empty():
		_put(Look.row(tools))
	_put(Look.row([
		Look.button("Cancel order", _do.bind(book.cancel.bind(id))),
		Look.button("Picked up" if going else "Delivered", _do.bind(book.advance.bind(id)), true),
	]))


## What the driver noted about this pickup, the one that is running out of time first.
func _about() -> void:
	for note: Dictionary in snap["about"]:
		if note["hurry"]:
			_put(Look.text(note["hurry"], 22, Look.POOR))
		if note["words"]:
			_put(Look.text("Note: " + note["words"], 16, Look.FAIR))


func _places(offer: Dictionary) -> void:
	for place: String in [offer["pickup"], offer["dropoff"]]:
		if place:
			_put(Look.text(place, 15, Look.QUIET))


func _add_form() -> void:
	var pay := Look.field("Pay, $", true)
	var miles := Look.field("Miles", true)
	var minutes := Look.field("Minutes", true)
	var pickup := Look.field("Pickup")
	var dropoff := Look.field("Drop-off, like Kirby Dr & Westheimer Rd")
	var wrong := Look.text("", 15, Look.POOR)
	wrong.hide()
	_put(Look.text("Type an order", 20))
	_put(Look.row([pay, miles, minutes]))
	_put(pickup)
	_put(dropoff)
	_put(wrong)
	var add := func() -> void:
		if pay.text.to_float() <= 0.0 or miles.text.to_float() <= 0.0 or minutes.text.to_int() <= 0:
			wrong.text = "Pay, miles and minutes are needed, as numbers."
			wrong.show()
			return
		book.take(pay.text.to_float(), miles.text.to_float(), minutes.text.to_int(), pickup.text, dropoff.text)
		show_sheet(Sheet.NOW)
	for f: LineEdit in [pay, miles, minutes, pickup, dropoff]:
		f.text_submitted.connect(func(_words: String) -> void: add.call())
	_put(Look.row([Look.button("Back", show_sheet.bind(Sheet.NOW)), Look.button("Add order", add, true)]))


func _terms_form() -> void:
	var terms: Dictionary = snap["terms"]
	_put(Look.text("What an order must pay", 20))
	var fields: Array[LineEdit] = []
	for ask: Array in [
		["Your car's cost per mile, $", "cost_per_mile"],
		["Least pay per mile, $", "want_per_mile"],
		["Least pay per hour after car costs, $", "want_per_hour"],
	]:
		var f := Look.field("0.00", true)
		f.text = "%.2f" % terms[ask[1]]
		fields.append(f)
		_put(Look.text(ask[0], 15, Look.QUIET))
		_put(f)
	var save := func() -> void:
		book.set_terms(fields[0].text.to_float(), fields[1].text.to_float(), fields[2].text.to_float())
		show_sheet(Sheet.NOW)
	for f in fields:
		f.text_submitted.connect(func(_words: String) -> void: save.call())
	_put(Look.row([Look.button("Back", show_sheet.bind(Sheet.NOW)), Look.button("Save", save, true)]))


func _shifts() -> void:
	var text := book.history(20)
	if text.is_empty():
		return
	var history: Dictionary = JSON.parse_string(text)
	if history["shifts"].is_empty():
		_put(Look.text("No shifts to show", 20))
		_put(Look.text("One is listed here once it has a delivery or miles.", 15, Look.QUIET))
		return
	var week: Dictionary = history["week"]
	_put(Look.text("Last 7 days", 15, Look.QUIET))
	_put(Look.text(Look.money(week["earned"]), 28))
	_put(Look.text(_added_up(week), 15, Look.QUIET))
	for shift: Dictionary in history["shifts"]:
		_put(HSeparator.new())
		var start := Look.when(shift["started_ms"])
		var until: String = Look.when(shift["ended_ms"])[1] if shift["ended_ms"] else "now"
		_put(Look.fact(start[0], Look.money(shift["earned"])))
		var by: String = ". " + shift["car"] if shift["car"] else ""
		_put(Look.text("%s to %s, %s%s" % [start[1], until, _added_up(shift), by], 14, Look.QUIET))


func _write_note(note: Dictionary, from: Sheet) -> void:
	_note = note
	_note_from = from
	show_sheet(Sheet.NOTE)


func _notes() -> void:
	var text := book.notes()
	if text.is_empty():
		return
	var notes: Array = JSON.parse_string(text)["notes"]
	_put(Look.text("Restaurant notes", 20))
	_put(Look.text("A note shows on every offer from that place.", 15, Look.QUIET))
	_put(Look.button("Add a note", _write_note.bind({}, Sheet.NOTES), true))
	for note: Dictionary in notes:
		_put(HSeparator.new())
		var edit := Look.button("Edit", _write_note.bind(note, Sheet.NOTES))
		edit.size_flags_horizontal = Control.SIZE_SHRINK_END
		edit.custom_minimum_size.x = 72
		_put(Look.row([Look.text(note["place"], 17), edit]))
		if note["words"]:
			_put(Look.text(note["words"], 15, Look.QUIET))
		var when := PackedStringArray()
		if note["stops"] != null:
			when.append("Stops at " + book.clock(int(note["stops"])))
		if note["near"]:
			when.append("This area only")
		if not when.is_empty():
			_put(Look.text(". ".join(when), 14, Look.QUIET))


func _note_form() -> void:
	var id := int(_note.get("id", 0))
	var place := Look.field("Restaurant, like McDonald's")
	place.text = _note.get("place", "")
	var words := Look.field("Note, like Breakfast ends")
	words.text = _note.get("words", "")
	var stops := Look.field("Stops at, like 11 AM (optional)")
	if _note.get("stops") != null:
		stops.text = book.clock(int(_note["stops"]))
	var wrong := Look.text("", 15, Look.POOR)
	wrong.hide()
	_put(Look.text("Edit note" if id else "New note", 20))
	_put(place)
	var known := VBoxContainer.new()
	_put(known)
	_put(words)
	_put(stops)
	var here := Look.button("", func() -> void: pass)
	here.toggle_mode = true
	here.toggled.connect(func(on: bool) -> void: here.text = "This area only: %s" % ("yes" if on else "no"))
	here.button_pressed = _note.get("near") != null
	here.toggled.emit(here.button_pressed)
	if snap["fix"] or here.button_pressed:
		_put(here)
	_put(wrong)
	var suggest := func(typed: String) -> void: _suggest(known, place, typed)
	place.text_changed.connect(suggest)
	if place.text.is_empty():
		suggest.call("")
	var save := func() -> void:
		var why := book.save_note(id, place.text, words.text, stops.text, here.button_pressed)
		if why:
			wrong.text = why
			wrong.show()
		else:
			show_sheet(_note_from)
	for f: LineEdit in [place, words, stops]:
		f.text_submitted.connect(func(_words: String) -> void: save.call())
	_put(Look.row([Look.button("Back", func() -> void: show_sheet(_note_from)), Look.button("Save", save, true)]))
	if id:
		_put(_remover("Delete note", func() -> void:
			book.remove_note(id)
			show_sheet(_note_from)))


## Places the driver has picked up at, so that few names need typing.
func _suggest(into: VBoxContainer, place: LineEdit, typed: String) -> void:
	for c in into.get_children():
		into.remove_child(c)
		c.queue_free()
	for name: String in JSON.parse_string(book.notes())["places"]:
		if into.get_child_count() == 3:
			break
		if name != typed and (typed.is_empty() or typed.to_lower() in name.to_lower()):
			into.add_child(Look.button(name, func() -> void:
				place.text = name
				_suggest.call_deferred(into, place, name)))
	into.visible = into.get_child_count() > 0


## Miles are left out where none were counted, on a laptop.
func _added_up(sum: Dictionary) -> String:
	var out := "%d delivered" % sum["delivered"]
	if sum["miles"] >= 0.05:
		out += ", %.1f mi, %s after car costs" % [sum["miles"], Look.money(sum["net"])]
	return out


func _signed_in() -> void:
	var who := account.details()
	var name := account.display_name()
	var names := VBoxContainer.new()
	names.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	names.add_child(Look.text(name, 20))
	if who["email"] and who["email"] != name:
		names.add_child(Look.text(who["email"], 14, Look.QUIET))
	_put(Look.row([Look.initial(name), names]))
	var linked := PackedStringArray()
	for provider: String in who["providers"]:
		linked.append(PROVIDERS.get(provider, provider.capitalize()))
	_put(Look.fact("KBVE name", "@" + who["username"] if who["username"] else "Not chosen yet"))
	if not linked.is_empty():
		_put(Look.fact("Signs in with", ", ".join(linked)))
	var since: PackedStringArray = who["since"].split("-")
	if since.size() == 3:
		_put(Look.fact("Member since", "%s %s" % [Look.month(since[1].to_int()), since[0]]))
	if who["online"]:
		_put(Look.fact("Connection", "Connected", Look.GOOD))
	else:
		_put(Look.fact("Connection", "Offline, still signed in", Look.FAIR))
	_put(Look.text("Your shifts, orders and location stay on this %s." % _device(), 15, Look.QUIET))
	var links: Array[Control] = [Look.button("Settings", _visit.bind("settings/")), Look.button("Sign out", account.sign_out)]
	if who["username"]:
		links.push_front(Look.button("My page", _visit.bind("@" + who["username"].uri_encode())))
	_put(Look.row(links))


func _visit(page: String) -> void:
	OS.shell_open(SITE + page)


func _account() -> void:
	if account.is_signed_in():
		_signed_in()
		return
	if account.is_waiting():
		_put(Look.text("Finish signing in in your browser", 20))
		_put(Look.button("Cancel", _do.bind(account.forget)))
		return
	_put(Look.text("Sign in with your KBVE account", 20))
	_put(Look.text(
		_refused if _refused else "You can drive without one. Only your sign-in goes over the network.",
		15, Look.POOR if _refused else Look.QUIET))
	for pair: Array in [["google", "discord"], ["github", "twitch"]]:
		var row: Array[Control] = []
		for provider: String in pair:
			row.append(Look.button(PROVIDERS[provider], _sign_in.bind(provider)))
		_put(Look.row(row))


func _car_in_use() -> Dictionary:
	for car: Dictionary in snap["driver"]["cars"]:
		if car["id"] == snap["driver"]["car"]:
			return car
	return {}


func _driver() -> void:
	var driver: Dictionary = snap["driver"]
	_put(Look.text("Name and cars", 20))
	_put(Look.text("Kept on this %s only, with or without an account." % _device(), 15, Look.QUIET))
	var name := Look.field("Your name")
	name.text = driver["name"]
	var save := Look.button("Save", func() -> void: _do(book.set_name.bind(name.text)))
	save.size_flags_horizontal = Control.SIZE_SHRINK_END
	save.custom_minimum_size.x = 72
	name.text_submitted.connect(func(_words: String) -> void: _do(book.set_name.bind(name.text)))
	_put(Look.row([name, save]))
	for car: Dictionary in driver["cars"]:
		_put(HSeparator.new())
		var used: bool = car["id"] == driver["car"]
		_put(Look.fact(car["name"], "%s a mile" % Look.money(car["cost_per_mile"])))
		var use := Look.button("In use" if used else "Use this car", _do.bind(book.use_car.bind(int(car["id"]))))
		use.disabled = used
		use.add_theme_stylebox_override("disabled", Look.box(Look.SHEET, 12, 10))
		use.add_theme_color_override("font_disabled_color", Look.GOOD)
		_put(Look.row([use, Look.button("Edit", _write_car.bind(car))]))
	_put(Look.button("Add a car", _write_car.bind({}), true))
	_put(Look.button("Back", show_sheet.bind(Sheet.ACCOUNT)))


func _write_car(car: Dictionary) -> void:
	_car = car
	show_sheet(Sheet.CAR)


func _car_form() -> void:
	var id := int(_car.get("id", 0))
	var name := Look.field("Car, like Civic")
	name.text = _car.get("name", "")
	var cost := Look.field("0.00", true)
	cost.text = "%.2f" % _car.get("cost_per_mile", snap["terms"]["cost_per_mile"])
	var wrong := Look.text("", 15, Look.POOR)
	wrong.hide()
	_put(Look.text("Edit car" if id else "New car", 20))
	_put(name)
	_put(Look.text("Cost per mile, $: fuel, tires, repairs", 15, Look.QUIET))
	_put(cost)
	_put(wrong)
	var save := func() -> void:
		var why: String = book.save_car(id, name.text, cost.text.to_float()) if cost.text.is_valid_float() else "Write the cost as a number, like 0.30."
		if why:
			wrong.text = why
			wrong.show()
		else:
			show_sheet(Sheet.DRIVER)
	for f: LineEdit in [name, cost]:
		f.text_submitted.connect(func(_words: String) -> void: save.call())
	_put(Look.row([Look.button("Back", show_sheet.bind(Sheet.DRIVER)), Look.button("Save", save, true)]))
	if id:
		_put(_remover("Delete car", func() -> void:
			book.remove_car(id)
			show_sheet(Sheet.DRIVER)))


## Deletes on the second tap.
func _remover(words: String, what: Callable) -> Button:
	var b := Look.button(words, func() -> void: pass)
	b.pressed.connect(func() -> void:
		if b.text == words:
			b.text = "Tap again to delete"
		else:
			what.call())
	return b


func _credits() -> void:
	_put(Look.text("GeoAtlas", 20))
	_put(Look.text("Version %s, by KBVE" % Welcome.version(), 15, Look.QUIET))
	_put(Look.text("Roads and street names", 15))
	_put(Look.text("%s, under the Open Database License." % Welcome.ROADS, 15, Look.QUIET))
	_put(Look.button("OpenStreetMap licence", OS.shell_open.bind(ROADS_LICENCE)))
	_put(Look.button("Back", show_sheet.bind(Sheet.ACCOUNT)))
	_put(Look.text("Made with Godot Engine", 15))
	_put(Look.text(Engine.get_license_text().strip_edges(), 12, Look.QUIET))


func _sign_in(provider: String) -> void:
	_refused = ""
	account.sign_in(provider)
	refresh()


func _account_changed() -> void:
	_refused = ""
	refresh()


func _account_failed(why: String) -> void:
	push_warning("sign-in: " + why)
	_refused = "Sign-in did not finish. Try again."
	if snap.get("on_shift", false):
		refresh()
	else:
		show_sheet(Sheet.ACCOUNT)


func _put(c: Control) -> void:
	_body.add_child(c)


func _do(what: Callable) -> void:
	what.call()
	refresh()


func _start() -> void:
	book.start()
	if droid:
		droid.startShift()
	refresh()


func _stop() -> void:
	book.stop()
	if droid:
		droid.stopShift()
	refresh()


## Whichever maps app the driver uses opens it; a laptop has only the browser.
func _directions(place: String) -> void:
	var maps := "geo:0,0?q=" if OS.has_feature("mobile") else "https://www.google.com/maps/dir/?api=1&destination="
	OS.shell_open(maps + place.uri_encode())
