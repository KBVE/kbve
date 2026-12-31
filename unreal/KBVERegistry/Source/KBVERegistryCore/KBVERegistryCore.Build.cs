using System.IO;
using UnrealBuildTool;

public class KBVERegistryCore : ModuleRules
{
	public KBVERegistryCore(ReadOnlyTargetRules Target) : base(Target)
	{
		PCHUsage = ModuleRules.PCHUsageMode.UseExplicitOrSharedPCHs;

		PublicDependencyModuleNames.AddRange(new string[]
		{
			"Core",
			"CoreUObject",
			"Engine"
		});

		// A .binpb is not an asset, so the cooker never sees it: a packaged game
		// has only the registries staged here.
		if (Target.ProjectFile != null)
		{
			string Data = Path.Combine(Target.ProjectFile.Directory.FullName, "Content", "Data");
			foreach (string Name in new string[] { "itemdb", "mapdb", "npcdb", "professiondb", "questdb", "spelldb" })
			{
				string Registry = Path.Combine(Data, Name + ".binpb");
				// Reruns these rules when the file changes, and on every build while it is
				// missing, so one added later is staged. The editor reads Content/Data itself.
				if (Target.Type != TargetType.Editor)
				{
					ExternalDependencies.Add(Registry);
				}
				if (File.Exists(Registry))
				{
					RuntimeDependencies.Add(Registry, StagedFileType.UFS);
				}
			}
		}
	}
}
