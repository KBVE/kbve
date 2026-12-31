using UnrealBuildTool;

public class ROWSUI : ModuleRules
{
	public ROWSUI(ReadOnlyTargetRules Target) : base(Target)
	{
		PCHUsage = ModuleRules.PCHUsageMode.UseExplicitOrSharedPCHs;

		PublicDependencyModuleNames.AddRange(new string[]
		{
			"Core",
			"CoreUObject",
			"Engine",
			"ROWS",
			"Slate",
			"SlateCore",
			"UMG"
		});
	}
}
