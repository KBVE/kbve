using UnrealBuildTool;

public class KBVEULID : ModuleRules
{
	public KBVEULID(ReadOnlyTargetRules Target) : base(Target)
	{
		PCHUsage = ModuleRules.PCHUsageMode.UseExplicitOrSharedPCHs;

		PublicDependencyModuleNames.AddRange(new string[]
		{
			"Core",
			"CoreUObject"
		});

		PrivateDependencyModuleNames.AddRange(new string[] { });

		if (Target.IsInPlatformGroup(UnrealPlatformGroup.Windows))
		{
			PublicSystemLibraries.Add("bcrypt.lib");
		}
	}
}
