extends SceneTree
## The game as it is played, with the horde about: it is drawn, and it bites.

const LIMIT := 40.0

var bitten := false


func _initialize() -> void:
	_run.call_deferred()


func _run() -> void:
	create_timer(LIMIT).timeout.connect(func() -> void: _end("nobody was bitten in time"))
	var main: Node3D = load("res://main.tscn").instantiate()
	root.add_child(main)
	main.link.struck.connect(func(blow: Dictionary) -> void: bitten = bitten or blow.me)
	while not main.link.placed():
		await process_frame
	await create_timer(1.0).timeout
	var sun: Vector3 = -main.get_node("Sun").global_basis.z
	if sun.distance_to(Figure.SUN) > 0.001:
		return _end("the sun shines along %s, and figures' shadows lie by another" % sun)
	var pinch := InputEventMagnifyGesture.new()
	pinch.factor = 1.25
	var scroll := InputEventPanGesture.new()
	scroll.delta = Vector2(0, 4)
	var eye: Camera3D = main.get_node("Eye")
	root.size = Vector2i(2560, 1440)
	await _frame()
	await _frame()
	var size := eye.size
	root.push_input(pinch)
	await _frame()
	await _frame()
	var near := eye.size
	root.push_input(scroll)
	await _frame()
	await _frame()
	if near >= size or eye.size <= near:
		return _end("a trackpad does not zoom: %s, %s, %s" % [size, near, eye.size])
	var click := InputEventMouseButton.new()
	click.button_index = MOUSE_BUTTON_LEFT
	click.pressed = true
	for body: Node3D in main.crowd.bodies.values():
		if body.get_meta("kind") in main.crowd.FOES and not _by_a_bot(main.crowd, body):
			click.position = eye.unproject_position(body.position + Vector3.UP * 0.6)
			break
	root.push_input(click, true)
	if main.asking <= 0.0 or main.asked < 0:
		return _end("a click on one of the horde does not strike")
	main.asking = 0.0
	var drawn := 0
	var bare := 0
	for body: Node3D in main.crowd.bodies.values():
		drawn += int(body.get_meta("kind") in main.crowd.FOES)
		bare += int(body.get_meta("kind") == "skeleton")
	if drawn < 30:
		return _end("only %d of the horde are drawn" % drawn)
	if not main.crowd.cast.painters_work():
		return _end("no painter has handed in a picture")
	if bare < 5:
		return _end("only %d skeletons are drawn" % bare)
	var id: int = main.crowd.bodies.keys().filter(
		func(at: int) -> bool: return main.crowd.bodies[at].get_meta("kind") == "zombie"
	)[0]
	var hit: Figure = main.crowd.bodies[id]
	main.crowd.swing(id)
	main.crowd.struck({attacker = 0, target = id, dmg = 1, died = true, me = false, mine = true})
	var waited := 0.0
	while not hit.fallen and waited < 1.0:
		waited += await _frame()
	if waited < 0.1 or waited > 0.35:
		return _end("a blow was seen to land %.2f s after it began" % waited)
	var me: Figure = main.crowd.me
	var tip: Vector3 = me.cast.tip(me.layer)
	var to := hit.position - me.position
	var off := absf(Vector2(tip.x, tip.z).angle_to(Vector2(to.x, to.z)))
	if off > 1.0:
		return _end("a blow landed with the blade %.1f off whom it struck" % off)
	main.rested = main.STRIKE_EVERY - 0.2
	main.strike(-1, me.position + Vector3.RIGHT)
	await create_timer(0.3).timeout
	if main.rested > 0.2:
		return _end("a blow asked for early was forgotten")
	main.set_process(false)
	var ahead := 1.0
	while not bitten:
		main.link.steer(Vector2(ahead, 0), true)
		await create_timer(1.5).timeout
		ahead = -ahead
	print("%d of the horde drawn, %d of them skeletons, and one bit" % [drawn, bare])
	_end("")


func _by_a_bot(crowd: Node3D, body: Node3D) -> bool:
	return crowd.bodies.values().any(
		func(other: Node3D) -> bool:
			return other.get_meta("kind") == "wild-bot" and other.position.distance_to(body.position) < 4.0
	)


func _frame() -> float:
	await process_frame
	return root.get_process_delta_time()


func _end(why: String) -> void:
	if why:
		printerr("FAILED: " + why)
	else:
		print("PASSED")
	quit(1 if why else 0)
