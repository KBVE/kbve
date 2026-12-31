#include "UEDevOpsEditorSettings.h"

UUEDevOpsEditorSettings::UUEDevOpsEditorSettings()
{
	CategoryName = TEXT("Plugins");
}

FName UUEDevOpsEditorSettings::GetContainerName() const
{
	return TEXT("Editor");
}
