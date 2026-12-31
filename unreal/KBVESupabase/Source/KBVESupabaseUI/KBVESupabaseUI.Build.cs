using UnrealBuildTool;

public class KBVESupabaseUI : ModuleRules
{
	public KBVESupabaseUI(ReadOnlyTargetRules Target) : base(Target)
	{
		PCHUsage = ModuleRules.PCHUsageMode.UseExplicitOrSharedPCHs;

		PublicDependencyModuleNames.AddRange(new string[]
		{
			"Core",
			"CoreUObject",
			"Engine",
			"KBVESupabase",
			"KBVEUI"
		});
	}
}
