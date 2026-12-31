#pragma once

#include "CoreMinimal.h"
#include "Engine/DeveloperSettings.h"
#include "UEDevOpsEditorSettings.generated.h"

/** Per-user editor configuration, so the token is neither committed nor packaged. */
UCLASS(config = EditorPerProjectUserSettings, meta = (DisplayName = "UEDevOps GitHub"))
class UEDEVOPSEDITOR_API UUEDevOpsEditorSettings : public UDeveloperSettings
{
	GENERATED_BODY()

public:
	UUEDevOpsEditorSettings();

	virtual FName GetContainerName() const override;

	/** GitHub Personal Access Token for editor integrations (issues, releases) */
	UPROPERTY(config, EditAnywhere, Category = "GitHub", meta = (PasswordField = true))
	FString GitHubToken;
};
