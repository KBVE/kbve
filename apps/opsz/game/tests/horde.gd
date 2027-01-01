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
	var drawn := 0
	for body: Node3D in main.crowd.bodies.values():
		drawn += int(body.get_meta("kind") == "zombie")
	if drawn < 30:
		return _end("only %d zombies are drawn" % drawn)
	main.set_process(false)
	var ahead := 1.0
	while not bitten:
		main.link.steer(Vector2(ahead, 0), true)
		await create_timer(1.5).timeout
		ahead = -ahead
	print("%d zombies drawn, and one bit" % drawn)
	_end("")


func _end(why: String) -> void:
	if why:
		printerr("FAILED: " + why)
	else:
		print("PASSED")
	quit(1 if why else 0)
