using UnrealBuildTool;

public class CleanroomEditorTarget : TargetRules
{
	public CleanroomEditorTarget(TargetInfo Target) : base(Target)
	{
		Type = TargetType.Editor;
		DefaultBuildSettings = BuildSettingsVersion.Latest;
		IncludeOrderVersion = EngineIncludeOrderVersion.Latest;
		ExtraModuleNames.Add("Cleanroom");
	}
}
