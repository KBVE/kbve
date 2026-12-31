#include "Modules/ModuleManager.h"

#if WITH_EDITOR
#include "GameDelegates.h"
#include "KBVENpcSpriteRenderSubsystem.h"
#include "Materials/MaterialInterface.h"
#include "UObject/Package.h"
#endif

class FKBVENPCSpriteModule : public FDefaultModuleImpl
{
#if WITH_EDITOR
public:
	virtual void StartupModule() override
	{
		CookHandle = FGameDelegates::Get().GetModifyCookDelegate().AddStatic(&FKBVENPCSpriteModule::CookMaterials);
	}

	virtual void ShutdownModule() override
	{
		FGameDelegates::Get().GetModifyCookDelegate().Remove(CookHandle);
	}

private:
	// The materials are found by path at runtime, so nothing refers to them for the cooker to follow.
	static void CookMaterials(TConstArrayView<const ITargetPlatform*>, TArray<FName>& PackagesToCook, TArray<FName>&)
	{
		for (const UMaterialInterface* Material : { UKBVENpcSpriteRenderSubsystem::GetOrCreateBillboardMaterial(), UKBVENpcSpriteRenderSubsystem::GetOrCreateStaticCellMaterial() })
		{
			if (Material) PackagesToCook.Add(Material->GetOutermost()->GetFName());
		}
	}

	FDelegateHandle CookHandle;
#endif
};

IMPLEMENT_MODULE(FKBVENPCSpriteModule, KBVENPCSprite)
