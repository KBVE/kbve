@tool
extends EditorPlugin

var _export: DroidExport


func _enter_tree() -> void:
	_export = DroidExport.new()
	add_export_plugin(_export)


func _exit_tree() -> void:
	remove_export_plugin(_export)
	_export = null


class DroidExport:
	extends EditorExportPlugin

	func _get_name() -> String:
		return "GeoAtlasDroid"

	func _supports_platform(platform: EditorExportPlatform) -> bool:
		return platform is EditorExportPlatformAndroid

	func _get_android_libraries(_platform: EditorExportPlatform, _debug: bool) -> PackedStringArray:
		return ["geoatlas_droid/bin/geoatlas-droid-release.aar"]

	func _get_android_dependencies(_platform: EditorExportPlatform, _debug: bool) -> PackedStringArray:
		return ["com.google.mlkit:text-recognition:16.0.1"]
