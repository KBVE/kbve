using UnrealBuildTool;
using System.IO;

public class KBVEZstd : ModuleRules
{
	public KBVEZstd(ReadOnlyTargetRules Target) : base(Target)
	{
		PCHUsage = PCHUsageMode.UseExplicitOrSharedPCHs;

		// KBVEZstdThirdParty.cpp undefines UE's LIKELY/UNLIKELY; a unity peer would lose them.
		bUseUnity = false;

		PublicDependencyModuleNames.AddRange(new string[]
		{
			"Core"
		});

		string ThirdPartyDir = Path.Combine(ModuleDirectory, "..", "..", "ThirdParty", "zstd");

		PublicIncludePaths.Add(ThirdPartyDir);
		PrivateIncludePaths.Add(Path.Combine(ThirdPartyDir, "common"));
		PrivateIncludePaths.Add(Path.Combine(ThirdPartyDir, "compress"));
		PrivateIncludePaths.Add(Path.Combine(ThirdPartyDir, "decompress"));

		if (Target.Platform == UnrealTargetPlatform.Win64 && Target.LinkType == TargetLinkType.Modular)
		{
			PrivateDefinitions.Add("ZSTD_DLL_EXPORT=1");
		}

		// Suppress warnings in third-party code
		CppCompileWarningSettings.UndefinedIdentifierWarningLevel = WarningLevel.Off;
	}
}
