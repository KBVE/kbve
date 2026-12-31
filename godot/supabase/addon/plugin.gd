@tool
extends EditorPlugin

var _export: AccountExport


func _enter_tree() -> void:
	_export = AccountExport.new()
	add_export_plugin(_export)


func _exit_tree() -> void:
	remove_export_plugin(_export)
	_export = null


## Lets the app reach the sign-in server, and the browser reach the app.
class AccountExport:
	extends EditorExportPlugin

	func _get_name() -> String:
		return "KbveSupabase"

	func _supports_platform(platform: EditorExportPlatform) -> bool:
		return platform is EditorExportPlatformAndroid

	func _get_android_manifest_element_contents(_platform: EditorExportPlatform, _debug: bool) -> String:
		return '<uses-permission android:name="android.permission.INTERNET" />'

	# Godot's own activity is not exported, so the link comes in by an alias of it.
	func _get_android_manifest_application_element_contents(_platform: EditorExportPlatform, _debug: bool) -> String:
		var link: String = ProjectSettings.get_setting("kbve/supabase/app_link", "")
		var parts := link.split("://")
		if parts.size() != 2:
			push_error("kbve/supabase/app_link must be like kbve://my-app/auth/callback")
			return ""
		var host := parts[1].get_slice("/", 0)
		return """
<activity-alias
	android:name="com.kbve.supabase.SignInReturn"
	android:targetActivity="com.godot.game.GodotApp"
	android:exported="true">
	<intent-filter>
		<action android:name="android.intent.action.VIEW" />
		<category android:name="android.intent.category.DEFAULT" />
		<category android:name="android.intent.category.BROWSABLE" />
		<data android:scheme="%s" android:host="%s" android:path="%s" />
	</intent-filter>
</activity-alias>
""" % [parts[0], host, parts[1].trim_prefix(host)]
