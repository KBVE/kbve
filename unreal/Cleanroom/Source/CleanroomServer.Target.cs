using UnrealBuildTool;

public class CleanroomServerTarget : TargetRules
{
	public CleanroomServerTarget(TargetInfo Target) : base(Target)
	{
		Type = TargetType.Server;
		DefaultBuildSettings = BuildSettingsVersion.Latest;
		IncludeOrderVersion = EngineIncludeOrderVersion.Latest;
		ExtraModuleNames.Add("Cleanroom");
	}
}
