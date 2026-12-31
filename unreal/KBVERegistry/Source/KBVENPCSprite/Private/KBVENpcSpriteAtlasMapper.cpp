#include "KBVENpcSpriteAtlasMapper.h"
#include "KBVENpcSpriteAtlasPath.h"
#include "KBVENpcSpriteDef.h"
#include "Generated/KBVENPCDBProtoTypes.h"

#include "Engine/Texture2D.h"
#include "UObject/Package.h"

namespace
{
	const FKBVEGenNpcSpriteClip* PickClip(const FKBVEGenNpcSpriteAtlas& Atlas)
	{
		static const EKBVEGenNpcSpriteAnim Preferred[] = { EKBVEGenNpcSpriteAnim::Crawl, EKBVEGenNpcSpriteAnim::Walk, EKBVEGenNpcSpriteAnim::Idle };
		for (const EKBVEGenNpcSpriteAnim Want : Preferred)
		{
			for (const FKBVEGenNpcSpriteClip& Clip : Atlas.Clips)
			{
				if (Clip.Anim == Want)
				{
					return &Clip;
				}
			}
		}
		return Atlas.Clips.Num() > 0 ? &Atlas.Clips[0] : nullptr;
	}
}

void FKBVENpcSpriteAtlasMapper::Apply(UKBVENpcSpriteDef* Def, const FKBVEGenNpcSpriteAtlas& Atlas)
{
	if (!Def)
	{
		return;
	}

	Def->Columns = FMath::Max(1, Atlas.Columns);
	Def->Rows = FMath::Max(1, Atlas.Rows);
	Def->RowFront = Atlas.RowFront;
	Def->RowSide = Atlas.RowSide;
	Def->RowBack = Atlas.RowBack;
	Def->bSwapSide = !Atlas.MirrorRightFromSide;
	Def->PivotZ = Atlas.PivotZ;

	if (Atlas.WorldWidth > 0.0f)
	{
		Def->WorldSize.X = Atlas.WorldWidth;
	}
	if (Atlas.WorldHeight > 0.0f)
	{
		Def->WorldSize.Y = Atlas.WorldHeight;
	}

	if (const FKBVEGenNpcSpriteClip* Clip = PickClip(Atlas))
	{
		Def->FramesPerAnim = FMath::Max(1, Clip->FrameCount);
		if (Clip->Fps > 0.0f)
		{
			Def->Fps = Clip->Fps;
		}
	}
	else
	{
		Def->FramesPerAnim = Def->Columns;
	}

	if (!Atlas.AtlasRef.IsEmpty())
	{
		Def->Atlas = TSoftObjectPtr<UTexture2D>(FSoftObjectPath(KBVENpcSpriteAtlasPath(Atlas.AtlasRef)));
	}
}

UKBVENpcSpriteDef* FKBVENpcSpriteAtlasMapper::CreateFromAtlas(UObject* Outer, const FKBVEGenNpcSpriteAtlas& Atlas, FName Ref)
{
	UKBVENpcSpriteDef* Def = NewObject<UKBVENpcSpriteDef>(Outer ? Outer : GetTransientPackage());
	Def->Ref = Ref;
	Apply(Def, Atlas);
	return Def;
}
