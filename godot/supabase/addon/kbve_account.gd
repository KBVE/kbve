class_name KbveAccount
extends KbveAuth
## Sign-in with a KBVE account: add it to the tree, then `sign_in("discord")`.
## Listen to `changed` and `failed`. See `godot/supabase/src/node.rs`.

const PROVIDERS: Array[String] = ["google", "discord", "github", "twitch"]

## Set before it enters the tree. Only this app may read it.
var keep_in := OS.get_user_data_dir()


func _ready() -> void:
	open(keep_in)
	_take_link()


func _notification(what: int) -> void:
	if what == NOTIFICATION_APPLICATION_RESUMED:
		_take_link()


func sign_in(provider: String) -> void:
	var link: String = ProjectSettings.get_setting("kbve/supabase/app_link", "") if OS.has_feature("android") else ""
	var page := begin(provider, link)
	if page and _show(page) != OK:
		forget()
		failed.emit("no browser could be opened")


## A test puts its own browser here.
func _show(page: String) -> Error:
	return OS.shell_open(page)


## Android hands the link over in the intent that brought the app to the front,
## and keeps it there until it is cleared.
func _take_link() -> void:
	if not Engine.has_singleton("AndroidRuntime"):
		return
	var activity: Object = Engine.get_singleton("AndroidRuntime").getActivity()
	var intent: Object = activity.getIntent() if activity else null
	var link: Variant = intent.getDataString() if intent else null
	if link and str(link).begins_with(ProjectSettings.get_setting("kbve/supabase/app_link", "")):
		intent.setData(null)
		finish(str(link))
