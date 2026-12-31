#pragma once

#include "CoreMinimal.h"

/** /Game/NPC/T_Slime as /Game/NPC/T_Slime.T_Slime: FSoftObjectPath leaves the asset name empty, where LoadObject fills it in. */
inline FString KBVENpcSpriteAtlasPath(const FString& Ref)
{
	int32 Dot = 0;
	int32 Slash = 0;
	if (Ref.IsEmpty() || Ref[0] != TEXT('/') || Ref.FindLastChar(TEXT('.'), Dot) || !Ref.FindLastChar(TEXT('/'), Slash) || Slash == Ref.Len() - 1)
	{
		return Ref;
	}
	return Ref + TEXT(".") + Ref.RightChop(Slash + 1);
}
