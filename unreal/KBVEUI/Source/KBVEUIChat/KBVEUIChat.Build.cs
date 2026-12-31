using UnrealBuildTool;

public class KBVEUIChat : ModuleRules
{
	public KBVEUIChat(ReadOnlyTargetRules Target) : base(Target)
	{
		PCHUsage = ModuleRules.PCHUsageMode.UseExplicitOrSharedPCHs;

		PublicDependencyModuleNames.AddRange(new string[]
		{
			"Core",
			"CoreUObject",
			"InputCore",
			"Slate",
			"SlateCore",
			"KBVEUI"
		});

		PrivateDependencyModuleNames.AddRange(new string[] { });
	}
}
