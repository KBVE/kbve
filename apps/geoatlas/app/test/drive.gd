extends SceneTree
## Plays a shift through the real screen: `godot --path app -s res://test/drive.gd`.
## With `-- <dir>` it also leaves a picture of each step there.

var _main: Control
var _shots := ""
var _bad := 0


func _initialize() -> void:
	var args := OS.get_cmdline_user_args()
	_shots = args[0] if args else ""
	_run.call_deferred()


func _run() -> void:
	var room := DirAccess.create_temp("geoatlas-drive")
	if DisplayServer.get_name() == "headless":
		root.size = Vector2i(1180, 780)
	_main = load("res://main.tscn").instantiate()
	_main.keep_in = room.get_current_dir()
	root.add_child(_main)
	await _starts()
	await _settle()
	_check(not _main.map.failed(), "the map loads")
	await _until(func() -> bool: return _main.map._roads.has_land())
	_check(_main.map._roads.has_land(), "with buildings, water and parks")
	await _until(func() -> bool: return _main.map._labels.size() >= 5)
	_check(_main.map._labels.size() >= 5, "the first view names %d roads" % _main.map._labels.size())
	if DisplayServer.get_name() != "headless":
		_check(_main.size.x > 700.0, "the window opens wide enough for a laptop (%d)" % _main.size.x)
	await _shot("1-city")
	await _names_are_seen("over the city")
	_main._start()
	_main.book.moved(29.7430, -95.4180, 5.0)
	_main.refresh()
	await _settle()
	await _shot("2-on-shift")
	await _names_are_seen("where the driver is")
	var card := PackedStringArray(["Delivery", "$9.75", "18 min (4.1 mi) total", "Kirby Dr & Westheimer Rd", "Montrose Blvd & W Alabama St, Houston", "Accept"])
	_main.book.screen(card)
	_main.book.screen(card)
	_main.refresh()
	await _settle()
	_check(_main.snap["offer"] != null and _main.snap["offer"][1]["verdict"] == "good", "the offer is read and weighed")
	await _until(func() -> bool: return _main.map.pins.size() == 2)
	_check(_main.map.pins.size() == 2, "pickup and drop-off are pinned")
	await _shot("3-offer")
	_main._do(_main.book.take_shown)
	await _settle()
	await _shot("4-pickup")
	var id := int(_main.snap["order"]["id"])
	_main._do(_main.book.advance.bind(id))
	_main._do(_main.book.advance.bind(id))
	await _settle()
	_check(_main.snap["delivered"] == 1.0 and is_equal_approx(_main.snap["earned"], 9.75), "a delivery is paid once")
	_main.show_sheet(_main.Sheet.ADD)
	await _settle()
	await _shot("5-type")
	var pickup: LineEdit = _main._body.get_child(2)
	pickup.text = "Kirby"
	card[1] = "$6.10"
	var soon := Time.get_datetime_dict_from_system()
	var minute: int = (int(soon["hour"]) * 60 + int(soon["minute"]) + 10) % 1440
	_check(_main.book.save_note(0, "Kirby Dr", "Breakfast ends", _main.book.clock(minute), false) == "", "a note is saved")
	_main.book.screen(card)
	_main.book.screen(card)
	await _until(func() -> bool: return _main.snap["offer"] != null)
	_check(_main.snap["offer"] != null and is_instance_valid(pickup) and pickup.is_inside_tree() and pickup.text == "Kirby", "an offer arriving leaves a half-typed order alone")
	_main.show_sheet(_main.Sheet.NOW)
	await _settle()
	_check("min to " + _main.book.clock(minute) in _words() and "Note: Breakfast ends" in _words(), "an offer that runs into a noted time says so first")
	await _shot("12-offer-note")
	_main.book.dismiss()
	await _parked()
	_main.show_sheet(_main.Sheet.TERMS)
	await _settle()
	await _shot("6-terms")
	_main.book.moved(37.42, -122.08, 5.0)
	_main.refresh()
	_check(_main.map.outside and "on a phone" in _main._sub.text, "off the map is noticed, and a laptop says it counts no miles")
	_main._stop()
	_check(not _main.snap["on_shift"], "the shift ends")
	await _tabs_work()
	await _notes_work()
	await _cars_work()
	await _fits_narrow()
	await _names_stay()
	await _zooms()
	await _sign_in()
	print("drive: %s" % ("ok" if _bad == 0 else "%d failed" % _bad))
	quit(1 if _bad else 0)


## A parked car: GPS wanders by less than a pixel, and nothing is drawn for it.
func _parked() -> void:
	await create_timer(1.2).timeout
	await _until(_main.map.is_ready_to_show)
	await create_timer(0.3).timeout
	var before := Engine.get_frames_drawn()
	for i in 4:
		_main.book.moved(29.7430 + 0.000001 * i, -95.4180, 5.0)
		await create_timer(0.55).timeout
	var drawn := Engine.get_frames_drawn() - before
	_check(drawn <= 1, "a parked car costs no drawing (%d frames in 2 s)" % drawn)


## Names ride with the map: none goes away and none jumps while it is dragged.
func _names_stay() -> void:
	_main.map.look_at_place(Vector2.ZERO, 0.4)
	await _settle()
	var size: Vector2 = _main.map.size
	var first: Dictionary = {}
	for l: Dictionary in _main.map._labels:
		if Rect2(size * 0.35, size * 0.3).has_point(_main.map._on_screen(l["at"])):
			first[l["at"]] = l["text"]
	var kept := true
	for i in 40:
		_main.map._centre += Vector2(size.x * 0.0075, 0) / 0.4
		_main.map._stale = true
		await process_frame
		var here: Dictionary = {}
		for l: Dictionary in _main.map._labels:
			here[l["at"]] = l["text"]
		kept = kept and here.has_all(first.keys())
	_check(first.size() > 0 and kept, "%d street names stay put while the map is dragged" % first.size())


func _tap(words: String) -> void:
	for b: Button in _main._body.find_children("*", "Button", true, false):
		if b.text == words:
			b.pressed.emit()
			await process_frame
			await process_frame
			return
	_check(false, "there is a button '%s'" % words)


func _notes_work() -> void:
	await _press(KEY_3, true)
	_check(_main._which == _main.Sheet.NOTES and "Breakfast ends" in _words() and "Stops at " in _words(), "Ctrl+3 lists the notes")
	await _settle()
	await _shot("13-notes")
	await _tap("Add a note")
	await _tap("Kirby Dr & Westheimer Rd")
	var place: LineEdit = _main._body.get_child(1)
	_check(place.text == "Kirby Dr & Westheimer Rd", "a place picked up at before need not be typed")
	await _tap("Save")
	_check(_main._which == _main.Sheet.NOTE and "Write a note or a time." in _words(), "an empty note is refused, with the reason")
	await _shot("14-note")
	_main._body.get_child(3).text = "Park behind"
	await _tap("Save")
	_check(_main._which == _main.Sheet.NOTES and "Park behind" in _words(), "a written one is listed")
	var note: Dictionary = JSON.parse_string(_main.book.notes())["notes"].filter(func(n: Dictionary) -> bool: return n["words"] == "Park behind")[0]
	_main._write_note(note, _main.Sheet.NOTES)
	await _tap("Delete note")
	await _tap("Tap again to delete")
	_check(not "Park behind" in _words() and "Breakfast ends" in _words(), "a second tap deletes it, and only it")
	_main.book.flush()
	_check(FileAccess.file_exists(_main.keep_in.path_join("geoatlas.db")), "the notes are in the database")


func _cars_work() -> void:
	await _press(KEY_4, true)
	await _tap("Name and cars")
	_main._body.get_child(2).get_child(0).text = "Ann"
	await _tap("Save")
	_check(_main._top.text == "Off shift, Ann", "the driver has a name without an account")
	for car: Array in [["Civic", "0.20"], ["Truck", "x"]]:
		await _tap("Add a car")
		_main._body.get_child(1).text = car[0]
		_main._body.get_child(3).text = car[1]
		await _tap("Save")
	_check(_main._which == _main.Sheet.CAR and "Write the cost as a number" in _words(), "a cost that is no number is refused")
	_main._body.get_child(3).text = "0.80"
	await _tap("Save")
	_check("$0.20 a mile" in _words() and _main.snap["terms"]["cost_per_mile"] == 0.2, "the first car is in use")
	await _tap("Use this car")
	_check(_main.snap["terms"]["cost_per_mile"] == 0.8, "another car changes what a mile costs")
	await _settle()
	await _shot("15-cars")
	_main.show_sheet(_main.Sheet.NOW)
	_check("In the Truck, $0.80 a mile" in _words(), "the start of a shift says which car")
	await _settle()
	await _shot("16-start")


## The editor's own game view is as many pixels as a phone has points.
func _fits_narrow() -> void:
	for wide: int in [412, 900, 300]:
		root.size = Vector2i(wide, 892)
		await _settle()
		var room: float = _main.size.x
		var edge := 0.0
		for c: Control in _main._bars.find_children("*", "Control", true, false) + [_main._tools]:
			if c.is_visible_in_tree():
				edge = maxf(edge, c.get_global_rect().end.x)
		_check(edge <= room - 9.0, "%d px wide: everything ends inside the edge (%d of %d)" % [wide, edge, room])
	await _shot("9-narrow")
	_main.show_sheet(_main.Sheet.CREDITS)
	await _settle()
	await _shot("9-narrow-credits")
	_main.show_sheet(_main.Sheet.NOW)


## What is seen, not what is meant: names off the middle of the city once were
## placed and never drawn.
func _names_are_seen(where: String) -> void:
	if DisplayServer.get_name() == "headless":
		return
	RenderingServer.force_draw()
	var with := root.get_texture().get_image()
	_main.map._names.hide()
	await process_frame
	RenderingServer.force_draw()
	var without := root.get_texture().get_image()
	_main.map._names.show()
	await process_frame
	var seen := 0
	for y in range(0, with.get_height(), 3):
		for x in range(0, with.get_width(), 3):
			seen += int(not with.get_pixel(x, y).is_equal_approx(without.get_pixel(x, y)))
	_check(seen > 500, "street names are seen %s (%d dots)" % [where, seen])


func _words() -> String:
	var out := PackedStringArray()
	for c: Control in _main._body.find_children("*", "Control", true, false):
		if c is Label or c is Button:
			out.append(c.text)
	return "\n".join(out)


func _press(code: Key, ctrl: bool = false) -> void:
	for down: bool in [true, false]:
		var key := InputEventKey.new()
		key.keycode = code
		key.ctrl_pressed = ctrl
		key.pressed = down
		root.push_input(key)
	await process_frame


func _starts() -> void:
	var times: Array[int] = [Time.get_ticks_msec()]
	_main._welcome.tree_exited.connect(func() -> void: times.append(Time.get_ticks_msec()))
	var said := ""
	for l: Label in _main._welcome.find_children("*", "Label", true, false):
		said += l.text + "\n"
	await process_frame
	var logo: Control = _main._welcome.find_children("*", "TextureRect", true, false)[0]
	_check(_main._welcome.size == _main.size and absf(logo.get_global_rect().get_center().x - _main.size.x / 2.0) < 2.0, "the start screen covers the window, with the logo in the middle")
	_check("GeoAtlas" in said and Welcome.version() in said and "OpenStreetMap" in said, "the start screen has the name, the version and the map's credit")
	await create_timer(1.0).timeout
	await _shot("0-start")
	await _until(func() -> bool: return times.size() == 2)
	_check(times.size() == 2 and times[1] - times[0] >= 4900, "it stays five seconds, then goes by itself")
	_main.welcome()
	await process_frame
	var tab: Button = _main._tabs[3]
	for down: bool in [true, false]:
		var tap := InputEventMouseButton.new()
		tap.button_index = MOUSE_BUTTON_LEFT
		tap.position = tab.get_global_rect().get_center()
		tap.global_position = tap.position
		tap.pressed = down
		root.push_input(tap)
	await create_timer(0.6).timeout
	_check(not is_instance_valid(_main._welcome) and _main._which == _main.Sheet.NOW, "a tap closes it and presses nothing under it")


func _tools_and_credits() -> void:
	var spots: Dictionary = {}
	for sheet: int in _main.Sheet.values():
		_main.show_sheet(sheet)
		await _settle()
		spots[_main._tools.global_position] = true
	_check(spots.size() == 1, "the zoom buttons stay in one place on every sheet")
	_check("OpenStreetMap" in _words() and "Open Database License" in _words(), "the credits name the map's source and licence")
	await _shot("11-credits")


func _tabs_work() -> void:
	await _tools_and_credits()
	_main.show_sheet(_main.Sheet.NOW)
	await _press(KEY_TAB, true)
	_check(_main._which == _main.Sheet.SHIFTS and "$9.75" in _words() and "1 delivered" in _words(), "Ctrl+Tab opens the shifts, with what they earned")
	await _settle()
	await _shot("10-shifts")
	await _press(KEY_1, true)
	_check(_main._which == _main.Sheet.NOW, "Ctrl+1 goes back to driving")
	root.gui_release_focus()
	await _press(KEY_TAB)
	var first := root.gui_get_focus_owner()
	await _press(KEY_TAB)
	_check(first is Button and root.gui_get_focus_owner() is Button and root.gui_get_focus_owner() != first, "Tab goes from button to button")
	root.gui_release_focus()
	_main._keys = false


## Every way to zoom, sent through the window as the system would.
func _zooms() -> void:
	root.size = Vector2i(Vector2(1180, 780) * maxf(DisplayServer.screen_get_scale(), 1.0))
	await _settle()
	await _shot("8-laptop")
	_check(_main._bars.size.x < 420.0 and _main.map.size.x > 1100.0, "a wide window keeps the panels to one side")
	var at := Vector2(800, 380) * root.content_scale_factor
	var pinch := InputEventMagnifyGesture.new()
	pinch.factor = 1.3
	var scroll := InputEventPanGesture.new()
	scroll.delta = Vector2(0, -2)
	var wheel := InputEventMouseButton.new()
	wheel.button_index = MOUSE_BUTTON_WHEEL_UP
	wheel.pressed = true
	var key := InputEventKey.new()
	key.keycode = KEY_EQUAL
	key.pressed = true
	var tap := InputEventScreenTouch.new()
	tap.pressed = true
	tap.double_tap = true
	for each: Array in [["trackpad pinch", pinch], ["trackpad scroll", scroll], ["wheel", wheel], ["+ key", key], ["double tap", tap]]:
		var event: InputEvent = each[1]
		if "position" in event:
			event.position = at
		_main.map.look_at_place(Vector2.ZERO, 0.05)
		root.push_input(event)
		await process_frame
		_check(_main.map._zoom > 0.055, each[0] + " zooms in")
	tap.pressed = false
	root.push_input(tap)
	_main.map.look_at_place(Vector2.ZERO, 0.05)
	_main.map.zoom_out()
	_check(_main.map._zoom < 0.045, "the button zooms out")


## The whole desktop sign-in, against a stand-in for the server and the browser.
func _sign_in() -> void:
	var account: KbveAccount = _main.account
	var server := TCPServer.new()
	server.listen(0, "127.0.0.1")
	account.point_at("http://127.0.0.1:%d" % server.get_local_port(), "key")
	var page := account.begin("discord", "")
	_check("code_challenge_method=s256" in page, "a sign-in asks for a one-time code")
	_check(not account.finish("kbve://geoatlas/auth/callback?code=x"), "a link nobody waits for is ignored")
	var back := _back(page)
	_check(account.finish(back + "?error=forged") and not account.is_waiting(), "a refusal is shown")
	_check(not account.finish(back + "?error=forged"), "the same link is taken once")
	_browse(back + "?code=one-time")
	var asked := await _serve(server)
	_check("grant_type=pkce" in asked and '"auth_code":"one-time"' in asked and '"code_verifier"' in asked, "the real answer still counts, and its code is traded with the secret")
	await _until(account.is_signed_in)
	_check(account.is_signed_in() and account.display_name() == "Ann Driver", "the driver is signed in by name")
	_main.show_sheet(_main.Sheet.ACCOUNT)
	await _settle()
	var said := _words()
	_check("ann@example.com" in said and "GitHub, Discord" in said and "Dec 2026" in said and "Connected" in said, "the account says who, how and since when")
	_check(_main._body.size.y <= _main._scroll.size.y + 1.0, "and its credits button shows without scrolling")
	await _shot("7-account")
	account.sign_out()
	_check(not account.is_signed_in(), "signing out signs out")
	_check("logout?scope=local" in await _serve(server), "and ends this session alone on the server")

	account.finish(_back(account.begin("discord", "")) + "?code=second")
	account.forget()
	_check(not account.is_waiting(), "a sign-in can be given up while the server thinks")
	await _serve(server)
	_check("logout?scope=local" in await _serve(server), "its late answer is ended")
	_check(not account.is_signed_in(), "and signs nobody in")


func _back(page: String) -> String:
	return page.get_slice("redirect_to=", 1).get_slice("&", 0).uri_decode()


func _browse(url: String) -> void:
	var browser := HTTPRequest.new()
	root.add_child(browser)
	browser.request(url)


func _until(done: Callable) -> void:
	var end := Time.get_ticks_msec() + 30_000
	while Time.get_ticks_msec() < end and not done.call():
		await process_frame


## Answers one request as the sign-in server would, and gives it back.
func _serve(server: TCPServer) -> String:
	await _until(server.is_connection_available)
	if not server.is_connection_available():
		return ""
	return await _answer(server.take_connection())


func _answer(peer: StreamPeerTCP) -> String:
	var asked := ""
	for i in 300:
		peer.poll()
		if peer.get_available_bytes() > 0:
			asked += peer.get_utf8_string(peer.get_available_bytes())
		if asked.ends_with("}") or ("logout" in asked and "\r\n\r\n" in asked):
			break
		await process_frame
	var body := JSON.stringify({
		"access_token": "a.e30.c", "refresh_token": "r", "token_type": "bearer", "expires_in": 3600,
		"user": {"id": "u1", "email": "ann@example.com", "created_at": "2026-12-01T10:00:00Z",
			"app_metadata": {"provider": "github", "providers": ["github", "discord"]}, "user_metadata": {"full_name": "Ann Driver"}},
	})
	peer.put_data(("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: %d\r\nConnection: close\r\n\r\n%s" % [body.length(), body]).to_utf8_buffer())
	return asked


func _settle() -> void:
	for i in 600:
		await process_frame
		if i > 4 and _main.map.is_ready_to_show():
			break
	for i in 30:
		await process_frame


func _check(ok: bool, what: String) -> void:
	print("%s  %s" % ["ok  " if ok else "FAIL", what])
	_bad += 0 if ok else 1


func _shot(called: String) -> void:
	if _shots.is_empty():
		return
	# A covered window is never drawn by itself.
	RenderingServer.force_draw()
	root.get_texture().get_image().save_png(_shots.path_join(called + ".png"))
