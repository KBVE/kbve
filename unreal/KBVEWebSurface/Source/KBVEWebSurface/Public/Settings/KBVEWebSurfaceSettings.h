#pragma once

#include "CoreMinimal.h"
#include "Engine/DeveloperSettings.h"
#include "KBVEWebSurfaceSettings.generated.h"

/** Project-wide config for KBVE Web Surface plugin. */
UCLASS(config = Game, defaultconfig, meta = (DisplayName = "KBVE Web Surface"))
class KBVEWEBSURFACE_API UKBVEWebSurfaceSettings : public UDeveloperSettings
{
	GENERATED_BODY()

public:
	/** Hosts an http(s) URL may load from, each also covering its subdomains. Empty blocks every URL. */
	UPROPERTY(EditAnywhere, Config, Category = "Security")
	TArray<FString> AllowedHosts;

	/** Ignored; list hosts in AllowedHosts. */
	UPROPERTY(EditAnywhere, Config, Category = "Security")
	TArray<FString> AllowedURLPrefixes;

	UPROPERTY(EditAnywhere, Config, Category = "Security")
	TArray<FString> BlockedURLPrefixes;

	UPROPERTY(EditAnywhere, Config, Category = "Perf", meta = (ClampMin = "1", ClampMax = "120"))
	int32 DefaultFrameRate = 30;

	UPROPERTY(EditAnywhere, Config, Category = "Perf", meta = (ClampMin = "1"))
	int32 MaxConcurrentSurfaces = 8;

	bool IsURLAllowed(const FString& URL) const;

	/** Same scheme, host and port. False when either is not a plain http(s) URL. */
	static bool IsSameOrigin(const FString& A, const FString& B);
};
