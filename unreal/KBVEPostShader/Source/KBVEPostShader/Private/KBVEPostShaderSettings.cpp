#include "KBVEPostShaderSettings.h"

#include "HAL/IConsoleManager.h"
#include "Misc/ConfigUtilities.h"

void UKBVEPostShaderSettings::PostInitProperties()
{
	if (HasAnyFlags(RF_ClassDefaultObject))
	{
		// Ahead of Super, which copies the variables back over these properties in the editor.
		UE::ConfigUtilities::ApplyCVarSettingsFromIni(
			TEXT("/Script/KBVEPostShader.KBVEPostShaderSettings"), *GEngineIni, ECVF_SetByProjectSetting);
	}

	Super::PostInitProperties();
}
