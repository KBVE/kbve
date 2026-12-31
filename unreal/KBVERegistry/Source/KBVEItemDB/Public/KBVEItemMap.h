#pragma once

#include "CoreMinimal.h"
#include "KBVEItemTypes.h"
#include "KBVERegistryTable.h"
#include "Generated/KBVEItemDBProtoTypes.h"

// The one place a published item row becomes the def a game reads.
namespace KBVEItemMap
{
	FORCEINLINE EKBVEItemRarity Rarity(EKBVEGenRarity Tier)
	{
		switch (Tier)
		{
			case EKBVEGenRarity::Uncommon:  return EKBVEItemRarity::Uncommon;
			case EKBVEGenRarity::Rare:
			case EKBVEGenRarity::VeryRare:  return EKBVEItemRarity::Rare;
			case EKBVEGenRarity::Epic:      return EKBVEItemRarity::Epic;
			case EKBVEGenRarity::Legendary: return EKBVEItemRarity::Legendary;
			case EKBVEGenRarity::Mythic:    return EKBVEItemRarity::Mythic;
			default:                        return EKBVEItemRarity::Common;
		}
	}

	FORCEINLINE FKBVEItemDef FromGen(const FKBVEGenItem& G)
	{
		FKBVEItemDef Def;
		Def.Key         = G.Key;
		Def.Ref         = FName(*G.Ref);
		Def.Name        = G.Name;
		Def.Description = G.Description;
		Def.Emoji       = G.Emoji;
		Def.bHasImg     = G.ImgPresent || !G.Img.IsEmpty();
		Def.TypeFlags   = G.TypeFlags;
		Def.Rarity      = Rarity(G.Rarity);
		Def.MaxStack    = G.MaxStack > 0 ? G.MaxStack : 1;
		Def.bStackable  = G.Stackable;
		Def.BuyPrice    = G.BuyPrice;
		Def.SellPrice   = G.SellPrice;
		Def.Weight      = G.Weight;
		Def.bConsumable = G.Consumable;
		Def.Cooldown    = static_cast<float>(G.Cooldown);
		Def.Action      = G.Action;
		Def.AnimationRef = KBVERegistry::Name(G.AnimationRef);
		Def.SoundRef    = KBVERegistry::Name(G.SoundRef);
		Def.Tags        = KBVERegistry::Names(G.Tags);

		Def.Food.Heals            = static_cast<float>(G.Food.Heals);
		Def.Food.RestoreMana      = static_cast<float>(G.Food.RestoreMana);
		Def.Food.RestoreEnergy    = static_cast<float>(G.Food.RestoreEnergy);
		Def.Food.RegenPerSecond   = G.Food.RegenPerSecond;
		Def.Food.RegenDuration    = G.Food.RegenDuration;
		Def.Food.bPerishable      = G.Wear.PerDay > 0.f && G.Wear.Life > 0;
		Def.Food.ShelfLifeDays    = Def.Food.bPerishable ? G.Wear.Life / G.Wear.PerDay : 0.f;
		Def.Food.SpoilsIntoRef    = KBVERegistry::Name(G.Wear.SpoilsIntoRef);
		Def.ConsumeBuffDuration   = static_cast<float>(G.Food.Duration);

		for (const FKBVEGenItemUseEffect& Buff : G.Food.BuffEffects)
		{
			FName Kind = KBVERegistry::Slug(Buff.StatusEffect);
			if (Kind.IsNone()) Kind = KBVERegistry::Name(Buff.EffectKindCustom.ToLower());
			if (Kind.IsNone()) continue;

			FKBVEConsumeStatus St;
			St.Kind     = Kind;
			St.Stacks   = Buff.Stacks > 0 ? Buff.Stacks : 1;
			St.Duration = Buff.Turns > 0 ? static_cast<float>(Buff.Turns) : Def.ConsumeBuffDuration;
			Def.ConsumeStatuses.Add(St);
		}

		const bool bHasFood =
			Def.Food.Heals > 0.f || Def.Food.RestoreMana > 0.f ||
			Def.Food.RestoreEnergy > 0.f || Def.Food.RegenPerSecond > 0.f;
		Def.bHasFood    = bHasFood || Def.IsFood() || Def.IsDrink() || Def.IsPotion();
		Def.bConsumable = Def.bConsumable || Def.bHasFood;

		return Def;
	}
}
