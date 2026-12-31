using UnrealBuildTool;

public class KBVERegistryMass : ModuleRules
{
	public KBVERegistryMass(ReadOnlyTargetRules Target) : base(Target)
	{
		PCHUsage = ModuleRules.PCHUsageMode.UseExplicitOrSharedPCHs;

		PublicDependencyModuleNames.AddRange(new string[]
		{
			"Core",
			"CoreUObject",
			"Engine",
			"MassCore",
			"MassEntity",
			"KBVENPCDB"
		});
	}
}
