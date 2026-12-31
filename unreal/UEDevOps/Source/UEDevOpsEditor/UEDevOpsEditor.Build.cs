using UnrealBuildTool;

public class UEDevOpsEditor : ModuleRules
{
	public UEDevOpsEditor(ReadOnlyTargetRules Target) : base(Target)
	{
		PCHUsage = PCHUsageMode.UseExplicitOrSharedPCHs;

		PublicDependencyModuleNames.AddRange(new string[]
		{
			"Core",
			"CoreUObject",
			"DeveloperSettings",
			"Engine",
			"UEDevOps"
		});

		PrivateDependencyModuleNames.AddRange(new string[]
		{
			"Slate",
			"SlateCore",
			"UnrealEd",
			"ToolMenus",
			"HTTP",
			"Json",
			"JsonUtilities",
			"InputCore",
			"Projects",
			"DesktopPlatform",
			"AssetTools",
			"MaterialEditor",
			"EditorScriptingUtilities"
		});
	}
}
