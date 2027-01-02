extends Control

const GAME := "res://main.tscn"
const SETTINGS := "user://opsz.cfg"

@onready var name_input: LineEdit = $Center/Panel/Content/Name
@onready var server_input: LineEdit = $Center/Panel/Content/Server
@onready var status: Label = $Center/Panel/Content/Status
@onready var solo_button: Button = $Center/Panel/Content/Actions/Solo
@onready var connect_button: Button = $Center/Panel/Content/Actions/Connect

var loading := false
var default_offline := OS.has_feature("web")


func _ready() -> void:
	var saved := ConfigFile.new()
	if saved.load(SETTINGS) == OK:
		name_input.text = saved.get_value("player", "name", "Operator")
		server_input.text = saved.get_value("player", "server", "ws://127.0.0.1:7985/ws")
	else:
		name_input.text = "Operator"
		server_input.text = "ws://127.0.0.1:7985/ws"
	for arg: String in OS.get_cmdline_user_args():
		if arg.begins_with("--name="):
			name_input.text = arg.trim_prefix("--name=")
		elif arg.begins_with("--server="):
			server_input.text = arg.trim_prefix("--server=")
			default_offline = false
		elif arg == "--alone":
			default_offline = true
	solo_button.disabled = true
	connect_button.disabled = true
	solo_button.pressed.connect(func() -> void: _start(true))
	connect_button.pressed.connect(func() -> void: _start(false))
	name_input.text_submitted.connect(func(_value: String) -> void: _start(default_offline))
	status.text = "Loading game files..."
	var error := ResourceLoader.load_threaded_request(GAME)
	if error != OK:
		status.text = "The town could not be loaded."
		return
	loading = true


func _process(_dt: float) -> void:
	if not loading:
		return
	var progress: Array = []
	match ResourceLoader.load_threaded_get_status(GAME, progress):
		ResourceLoader.THREAD_LOAD_LOADED:
			loading = false
			status.text = "Ready to enter"
			solo_button.disabled = false
			connect_button.disabled = false
		ResourceLoader.THREAD_LOAD_FAILED, ResourceLoader.THREAD_LOAD_INVALID_RESOURCE:
			loading = false
			status.text = "The town could not be loaded."
		_:
			if not progress.is_empty():
				status.text = "Loading game files... %d%%" % roundi(float(progress[0]) * 100.0)


func _start(offline: bool) -> void:
	if loading or solo_button.disabled:
		return
	var name := name_input.text.strip_edges()
	if name.is_empty():
		status.text = "Enter an operator name."
		name_input.grab_focus()
		return
	var server := server_input.text.strip_edges()
	if not offline and server.is_empty():
		status.text = "Enter a server address."
		server_input.grab_focus()
		return
	var saved := ConfigFile.new()
	saved.set_value("player", "name", name)
	saved.set_value("player", "server", server)
	saved.save(SETTINGS)
	status.text = "Building the town..."
	solo_button.disabled = true
	connect_button.disabled = true
	get_tree().set_meta("opsz_name", name)
	get_tree().set_meta("opsz_server", server)
	get_tree().set_meta("opsz_alone", offline)
	await get_tree().process_frame
	var scene := ResourceLoader.load_threaded_get(GAME) as PackedScene
	if scene == null:
		status.text = "The town could not be loaded."
		return
	get_tree().change_scene_to_packed(scene)
