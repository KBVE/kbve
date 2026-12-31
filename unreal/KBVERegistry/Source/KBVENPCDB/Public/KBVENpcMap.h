#pragma once

#include "CoreMinimal.h"
#include "Generated/KBVENPCDBProtoTypes.h"
#include "KBVENpcTypes.h"
#include "KBVERegistryTable.h"

// The one place a published npc row becomes the def a game reads.
namespace KBVENpcMap
{
	FORCEINLINE FKBVENpcStats FromGen(const FKBVEGenNpcStats& G)
	{
		FKBVENpcStats S;
		S.HP        = static_cast<float>(G.Hp);
		S.MaxHP     = static_cast<float>(G.MaxHp > 0 ? G.MaxHp : G.Hp);
		S.Attack    = static_cast<float>(G.Attack);
		S.Defense   = static_cast<float>(G.Defense);
		S.Speed     = static_cast<float>(G.Speed);
		S.Armor     = static_cast<float>(G.Armor);
		S.MP        = static_cast<float>(G.Mp);
		S.MaxMP     = static_cast<float>(G.MaxMp);
		S.EP        = static_cast<float>(G.Ep);
		S.MaxEP     = static_cast<float>(G.MaxEp);
		S.Rage      = static_cast<float>(G.Rage);
		S.MaxRage   = static_cast<float>(G.MaxRage);
		S.RageDecay = G.RageDecay;
		return S;
	}

	FORCEINLINE FKBVENpcDef FromGen(const FKBVEGenNpc& G)
	{
		FKBVENpcDef Def;
		Def.Id           = G.Id.ToString();
		Def.Ref          = KBVERegistry::Name(G.Ref);
		Def.Name         = G.Name;
		Def.Level        = G.Level;
		Def.TypeFlags    = G.TypeFlags;
		Def.Family       = KBVERegistry::Slug(G.Family);
		Def.FactionId    = KBVERegistry::Name(G.Faction.FactionId);
		Def.Kin          = KBVERegistry::Name(G.Kin);
		Def.Calling      = KBVERegistry::Name(G.Calling);
		Def.Role         = G.Role;
		Def.Stats        = FromGen(G.Stats);
		Def.AggroRange   = G.Behavior.AggroRange;
		Def.bFirstStrike = G.Behavior.FirstStrike;
		Def.Tags         = KBVERegistry::Names(G.Tags);
		for (const FKBVEGenNpcAbility& Ability : G.Abilities)
		{
			if (!Ability.Id.IsEmpty()) Def.AbilityIds.Add(FName(*Ability.Id));
		}
		return Def;
	}
}
