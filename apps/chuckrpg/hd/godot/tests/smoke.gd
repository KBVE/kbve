extends SceneTree
## Two players in one zone: each is placed, one walks, and the other sees it and draws a body for it.

const Company := preload("res://company.gd")
const Figures := preload("res://figures.gd")
const LIMIT := 20.0
const WALKS := 2.0

var walker: ZoneLink
var watcher: ZoneLink
var company: Node3D


func _initialize() -> void:
	var land := Land.new()
	root.add_child(land)
	walker = _player("walker")
	watcher = _player("watcher")
	watcher.name = "Link"
	company = Company.new()
	root.add_child(company)
	_run.call_deferred(land)


func _player(called: String) -> ZoneLink:
	var link := ZoneLink.new()
	root.add_child(link)
	link.parted.connect(func(why: String, _again: bool) -> void: _end("%s parted: %s" % [called, why]))
	if not link.join(OS.get_cmdline_user_args()[0], called):
		_end("%s could not dial" % called)
	return link


func _run(land: Land) -> void:
	create_timer(LIMIT).timeout.connect(func() -> void: _end("nothing came of it in time"))
	if land.get_child_count() != 4:
		return _end("the land is not laid")
	while not (walker.placed() and watcher.placed() and _seen()):
		await process_frame
	var from := walker.foot()
	var seen_from: Vector3 = _seen().foot
	walker.steer(Vector2(0, 1), 0.0, 0.0, false)
	await create_timer(WALKS).timeout
	var body: Node3D = company.bodies.get(_seen().key)
	if not body:
		return _end("nobody is drawn")
	var does: String = body.get_node("Figure").does if Figures.here() else ""
	walker.steer(Vector2.ZERO, 0.0, 0.0, false)
	await create_timer(0.5).timeout
	var went := walker.foot().distance_to(from)
	var seen: Vector3 = _seen().foot
	print("walked %.2f m, seen to walk %.2f m, %d corrections" % [went, seen.distance_to(seen_from), walker.corrections()])
	if went < 2.0:
		return _end("the walker went nowhere")
	if seen.distance_to(walker.foot()) > 0.1:
		return _end("the watcher sees it elsewhere")
	if body.position.distance_to(seen) > 0.2:
		return _end("the body is elsewhere")
	if Figures.here() and does not in ["walk", "jog"]:
		return _end("the body does not walk but %s" % does)
	if walker.corrections() > 3:
		return _end("the walk was not foretold")
	_end("")


func _seen() -> Dictionary:
	for one: Dictionary in watcher.others():
		if one.name == "walker":
			return one
	return {}


func _end(why: String) -> void:
	if why:
		printerr("FAILED: " + why)
	else:
		print("PASSED")
	quit(1 if why else 0)
