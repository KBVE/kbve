extends SceneTree
## A zone with accounts turns us away, and says so in a way that ends the asking.

const LIMIT := 10.0


func _initialize() -> void:
	var link := ZoneLink.new()
	root.add_child(link)
	link.parted.connect(func(why: String, again: bool) -> void: _end(why if again else ""))
	if not link.join(OS.get_cmdline_user_args()[0], "nobody"):
		_end("could not dial")
	create_timer(LIMIT).timeout.connect(func() -> void: _end("nobody turned us away in time"))


func _end(why: String) -> void:
	if why:
		printerr("FAILED: " + why)
	else:
		print("REFUSED")
	quit(1 if why else 0)
