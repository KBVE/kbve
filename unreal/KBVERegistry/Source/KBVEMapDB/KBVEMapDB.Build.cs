using UnrealBuildTool;

public class KBVEMapDB : ModuleRules
{
	public KBVEMapDB(ReadOnlyTargetRules Target) : base(Target)
	{
		PCHUsage = ModuleRules.PCHUsageMode.UseExplicitOrSharedPCHs;

		PublicDependencyModuleNames.AddRange(new string[]
		{
			"Core",
			"CoreUObject",
			"Engine",
			"KBVERegistryCore"
		});
	}
}
