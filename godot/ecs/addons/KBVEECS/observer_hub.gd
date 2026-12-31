class_name ObserverHub
extends RefCounted

const ADDED := 1
const REMOVED := 2
const MATCHED := 4
const UNMATCHED := 8


class Watch:
	extends RefCounted
	var required: Array[StringName]
	var events: int
	var callback: Callable


var _watches: Array[Watch] = []
var _entities: Dictionary[int, ECSEntity] = {}
var _components: Dictionary = {}


func observe(required: Array[StringName], events: int, callback: Callable) -> Watch:
	var w := Watch.new()
	w.required = required
	w.events = events
	w.callback = callback
	_watches.append(w)
	return w


func unobserve(w: Watch) -> void:
	_watches.erase(w)


## Has the hub tell of `e` from now on. What it has already is not told of.
func track(e: ECSEntity) -> void:
	var id := e.id()
	if id == 0 or _entities.get(id) == e:
		return
	if _entities.has(id):
		# Whoever had this number is gone, and it was given out again.
		_forget(id)
	_entities[id] = e
	_components[id] = {}
	for c: ECSComponent in e.get_components():
		_components[id][c.name()] = true
	e.on_component_added.connect(_on_added)
	e.on_component_removed.connect(_on_removed)


func untrack(e: ECSEntity) -> void:
	# One that was destroyed has lost its number.
	var id: Variant = e.id() if e.id() else _entities.find_key(e)
	if id != null and _entities.get(id) == e:
		_forget(id)


func _forget(id: int) -> void:
	var e: ECSEntity = _entities[id]
	_entities.erase(id)
	_components.erase(id)
	e.on_component_added.disconnect(_on_added)
	e.on_component_removed.disconnect(_on_removed)


func _matches(id: int, required: Array[StringName]) -> bool:
	var names: Dictionary = _components.get(id, {})
	for n in required:
		if not names.has(n):
			return false
	return true


func _on_added(e: ECSEntity, c: ECSComponent) -> void:
	var id := e.id()
	if not _components.has(id):
		return
	var cname := c.name()
	var prev: Array[bool] = []
	# A callback may add watches and end them.
	var watches: Array[Watch] = _watches.duplicate()
	for w in watches:
		prev.append(_matches(id, w.required))
	_components[id][cname] = true
	for i in watches.size():
		var w := watches[i]
		if not (_watches.has(w) and _components.has(id)):
			continue
		var watched := w.required.is_empty() or w.required.has(cname)
		if w.events & ADDED and watched and _matches(id, w.required):
			w.callback.call(ADDED, e, c)
		if w.events & MATCHED and not prev[i] and _matches(id, w.required):
			w.callback.call(MATCHED, e, c)


func _on_removed(e: ECSEntity, c: ECSComponent) -> void:
	var id := e.id()
	if not _components.has(id):
		return
	var cname := c.name()
	var prev: Array[bool] = []
	# A callback may add watches and end them.
	var watches: Array[Watch] = _watches.duplicate()
	for w in watches:
		prev.append(_matches(id, w.required))
	_components[id].erase(cname)
	for i in watches.size():
		var w := watches[i]
		if not (_watches.has(w) and _components.has(id)):
			continue
		var watched := w.required.is_empty() or w.required.has(cname)
		if w.events & REMOVED and watched and prev[i]:
			w.callback.call(REMOVED, e, c)
		if w.events & UNMATCHED and prev[i] and not _matches(id, w.required):
			w.callback.call(UNMATCHED, e, c)
