#pragma once

#include "CoreMinimal.h"

struct FKBVEGenNpcSpriteAtlas;
class UKBVENpcSpriteDef;

/**
 * Bridges the codegen npcdb SpriteAtlas (FKBVEGenNpcSpriteAtlas, from npc/v1/npc.proto)
 * into a runtime UKBVENpcSpriteDef the render subsystem consumes. Layout/anim fields
 * come from the atlas; the texture is a soft reference to AtlasRef, which the render
 * subsystem loads when the def is first drawn. SpriteMaterial stays whatever the caller
 * assigns (authored in-editor).
 */
struct KBVENPCSPRITE_API FKBVENpcSpriteAtlasMapper
{
	static void Apply(UKBVENpcSpriteDef* Def, const FKBVEGenNpcSpriteAtlas& Atlas);

	static UKBVENpcSpriteDef* CreateFromAtlas(UObject* Outer, const FKBVEGenNpcSpriteAtlas& Atlas, FName Ref);
};
