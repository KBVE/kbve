extends SceneTree
## Two players in a quiet town: one goes to a wild bot and duels it, and the other sees them go.

const LIMIT := 50.0

var walker: TownLink
var watcher: TownLink
var last := {}
var bots := []


func _initialize() -> void:
	walker = _player("walker")
	watcher = _player("watcher")
	walker.duelled.connect(func(duel: Dictionary) -> void: last = duel)
	walker.mustered.connect(func(all: Array) -> void: bots = all)
	_run.call_deferred()


func _player(called: String) -> TownLink:
	var link := TownLink.new()
	root.add_child(link)
	link.parted.connect(func(why: String, _again: bool) -> void: _end("%s parted: %s" % [called, why]))
	if not link.join(OS.get_cmdline_user_args()[0], called):
		_end("%s could not dial" % called)
	return link


func _run() -> void:
	create_timer(LIMIT).timeout.connect(func() -> void: _end("nothing came of it in time"))
	while not (walker.placed() and watcher.placed() and _seen("player") and _seen("wild-bot")):
		await process_frame
	if bots.is_empty():
		return _end("the walker was given no bot")
	var from := walker.foot()
	while last.is_empty():
		var wild := _seen("wild-bot")
		if walker.foot().distance_to(wild.foot) < 2.0:
			walker.steer(Vector2.ZERO, false)
			walker.challenge(wild.id)
			await create_timer(0.3).timeout
		else:
			_toward(wild.foot)
			await process_frame
	var went := walker.foot().distance_to(from)
	await create_timer(0.5).timeout
	var seen: Vector3 = _seen("player").foot
	if seen.distance_to(walker.foot()) > 0.2:
		return _end("the watcher sees the walker elsewhere")
	var turns := 0
	while last.outcome == "Ongoing":
		var before := last
		walker.use_move(0)
		while is_same(before, last):
			await process_frame
		turns += 1
	print("went %.1f m with %d corrections, %d turns: %s" % [went, walker.corrections(), turns, last.outcome])
	if last.outcome not in ["PlayerWon", "PlayerLost"]:
		return _end("the duel ended as %s" % last.outcome)
	if walker.corrections() > 6:
		return _end("the walk was not foretold")
	_end("")


func _toward(goal: Vector3) -> void:
	var here := walker.foot()
	var way: Array[Vector2i] = TownMap.way(_tile(here), _tile(goal))
	if way.is_empty():
		return walker.steer(Vector2.ZERO, false)
	var next := Vector3(way[0].x, 0, way[0].y) - here
	walker.steer(Vector2(next.x, next.z).normalized(), true)


func _tile(at: Vector3) -> Vector2i:
	return Vector2i(roundi(at.x), roundi(at.z))


func _seen(kind: String) -> Dictionary:
	var by := watcher if kind == "player" else walker
	var here := walker.foot()
	var found := {}
	for one: Dictionary in by.others():
		if one.kind == kind and (found.is_empty() or here.distance_to(one.foot) < here.distance_to(found.foot)):
			found = one
	return found


func _end(why: String) -> void:
	if why:
		printerr("FAILED: " + why)
	else:
		print("PASSED")
	quit(1 if why else 0)
