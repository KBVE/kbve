#pragma once

#include "CoreMinimal.h"
#include "Engine/DeveloperSettingsBackedByCVars.h"
#include "KBVEPostShaderSettings.generated.h"

/** Project defaults for the r.KBVEPost console variables, saved in DefaultEngine.ini. */
UCLASS(Config = Engine, DefaultConfig, meta = (DisplayName = "KBVE Post Shader"))
class KBVEPOSTSHADER_API UKBVEPostShaderSettings : public UDeveloperSettingsBackedByCVars
{
	GENERATED_BODY()

public:
	virtual FName GetCategoryName() const override { return TEXT("KBVE"); }
	virtual void PostInitProperties() override;

	UPROPERTY(Config, EditAnywhere, Category = "KBVEPostShader", meta = (ConsoleVariable = "r.KBVEPost.Enable"))
	bool bEnabledByDefault = false;

	UPROPERTY(Config, EditAnywhere, Category = "KBVEPostShader", meta = (ConsoleVariable = "r.KBVEPost.Mask"))
	bool bTaggedMeshesOnly = true;

	UPROPERTY(Config, EditAnywhere, Category = "Watercolor", meta = (ConsoleVariable = "r.KBVEPost.Radius", ClampMin = "0", ClampMax = "16"))
	int32 KuwaharaRadius = 3;

	UPROPERTY(Config, EditAnywhere, Category = "Watercolor", meta = (ConsoleVariable = "r.KBVEPost.WatercolorStrength", ClampMin = "0.0", ClampMax = "1.0"))
	float WatercolorStrength = 0.3f;

	UPROPERTY(Config, EditAnywhere, Category = "Toon", meta = (ConsoleVariable = "r.KBVEPost.Bands", ClampMin = "2.0", ClampMax = "16.0"))
	float Bands = 4.0f;

	UPROPERTY(Config, EditAnywhere, Category = "Toon", meta = (ConsoleVariable = "r.KBVEPost.BandSoftness", ClampMin = "0.0", ClampMax = "0.49"))
	float BandSoftness = 0.3f;

	UPROPERTY(Config, EditAnywhere, Category = "Toon", meta = (ConsoleVariable = "r.KBVEPost.DetailRecover", ClampMin = "0.0"))
	float DetailRecover = 6.0f;

	UPROPERTY(Config, EditAnywhere, Category = "Toon", meta = (ConsoleVariable = "r.KBVEPost.EdgeStrength", ClampMin = "0.0"))
	float EdgeStrength = 3.0f;

	UPROPERTY(Config, EditAnywhere, Category = "Toon", meta = (ConsoleVariable = "r.KBVEPost.EdgeThreshold", ClampMin = "0.0"))
	float EdgeThreshold = 0.4f;

	UPROPERTY(Config, EditAnywhere, Category = "Grade", meta = (ConsoleVariable = "r.KBVEPost.Saturation", ClampMin = "0.0", ClampMax = "2.0"))
	float Saturation = 1.25f;

	UPROPERTY(Config, EditAnywhere, Category = "Grade", meta = (ConsoleVariable = "r.KBVEPost.Brightness", ClampMin = "0.0", ClampMax = "2.0"))
	float Brightness = 1.05f;
};
