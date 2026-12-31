using UnrealBuildTool;

public class KBVEItemDB : ModuleRules
{
	public KBVEItemDB(ReadOnlyTargetRules Target) : base(Target)
	{
		PCHUsage = ModuleRules.PCHUsageMode.UseExplicitOrSharedPCHs;

		PublicDependencyModuleNames.AddRange(new string[]
		{
			"Core",
			"CoreUObject",
			"Engine",
			"KBVERegistryCore"
		});

		PrivateDependencyModuleNames.AddRange(new string[]
		{
			"KBVESQLite"
		});
	}
}
