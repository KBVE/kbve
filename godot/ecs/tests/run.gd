extends SceneTree
## Upstream's two suites, then our own; quits with 1 when any of it fails.

var failed := 0
var passed := 0


func _initialize() -> void:
	var suite := ECSTestSuite.new()
	suite.run()
	passed += suite._pass_count
	failed += suite._fail_count
	# It counts only what fails.
	var scheduler := ECSSchedulerStressTest.new()
	scheduler.run()
	failed += scheduler._fail_count
	_observes()
	_relates()
	print("%s: %d passed, %d failed" % ["FAILED" if failed else "PASSED", passed, failed])
	quit(1 if failed else 0)


func _is(got: Variant, want: Variant, what: String) -> void:
	if got == want:
		passed += 1
	else:
		failed += 1
		printerr("%s: %s, not %s" % [what, got, want])


func _observes() -> void:
	var world := ECSWorld.new("test")
	var hub := ObserverHub.new()
	var told: Array = []
	var tell := func(event: int, entity: ECSEntity, _c: ECSComponent) -> void: told.append([event, entity.id()])
	hub.observe([&"Health"], ObserverHub.ADDED | ObserverHub.REMOVED, tell)
	hub.observe([&"Health", &"Tag"], ObserverHub.MATCHED | ObserverHub.UNMATCHED, tell)
	var entity := world.create_entity()
	var id := entity.id()
	hub.track(entity)
	entity.add_component("Health", ECSDataComponent.new(0))
	entity.add_component("Tag", ECSDataComponent.new(0))
	# Neither watch asks for this one, and the pair is matched already.
	entity.add_component("Name", ECSDataComponent.new(""))
	entity.remove_component("Tag")
	entity.remove_component("Health")
	var all := [ObserverHub.ADDED, ObserverHub.MATCHED, ObserverHub.UNMATCHED, ObserverHub.REMOVED]
	_is(told, all.map(func(event: int) -> Array: return [event, id]), "what a hub tells")
	hub.untrack(entity)
	entity.add_component("Health", ECSDataComponent.new(0))
	_is(told.size(), all.size(), "what a hub tells of one it left")

	told.clear()
	hub.track(entity)
	entity.remove_component("Health")
	_is(told, [[ObserverHub.REMOVED, id]], "what a hub tells of one that had something already")
	entity = world.create_entity(7)
	hub.track(entity)
	for untracks: bool in [true, false]:
		entity.destroy()
		if untracks:
			hub.untrack(entity)
		told.clear()
		entity = world.create_entity(7)
		hub.track(entity)
		entity.add_component("Health", ECSDataComponent.new(0))
		_is(told, [[ObserverHub.ADDED, 7]], "what a hub tells of one with the number of another")

	hub = ObserverHub.new()
	told.clear()
	entity = world.create_entity()
	hub.track(entity)
	var once: Array[ObserverHub.Watch] = []
	var ends := func(event: int, _e: ECSEntity, _c: ECSComponent) -> void:
		told.append(event)
		hub.unobserve(once[0])
		hub.observe([&"Tag"], ObserverHub.ADDED, func(_v: int, _n: ECSEntity, _m: ECSComponent) -> void: pass)
	once.append(hub.observe([&"Health"], ObserverHub.ADDED, ends))
	hub.observe([&"Health"], ObserverHub.ADDED, func(event: int, _e: ECSEntity, _c: ECSComponent) -> void: told.append(event + 100))
	entity.add_component("Health", ECSDataComponent.new(0))
	_is(told, [ObserverHub.ADDED, ObserverHub.ADDED + 100], "who is told when a watch ends in the middle")
	world.clear()


func _relates() -> void:
	var rels := Relations.new()
	var told: Array = []
	rels.relation_added.connect(func(s: int, r: StringName, t: int, _d: Variant) -> void: told.append("+%d %s %d" % [s, r, t]))
	rels.relation_removed.connect(func(s: int, r: StringName, t: int) -> void: told.append("-%d %s %d" % [s, r, t]))
	rels.link(1, &"owns", 2, {"since": 5})
	rels.link(3, &"owns", 2)
	_is(rels.targets(1, &"owns"), [2], "whom one is linked to")
	_is(rels.sources(2, &"owns"), [1, 3], "who is linked to one")
	_is(rels.relation_data(1, &"owns", 2).since, 5, "what a link carries")
	rels.unlink_all(2)
	_is(rels.has_relation(1, &"owns", 2), false, "a link that is cut")
	_is(rels.sources(2, &"owns"), [], "who is linked to one that was cut off")
	_is(told, ["+1 owns 2", "+3 owns 2", "-1 owns 2", "-3 owns 2"], "what relations tell")
