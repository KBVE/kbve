#pragma once

#include "CoreMinimal.h"
#include "KBVEProfessionTypes.h"
#include "KBVERegistryTable.h"
#include "Generated/KBVEProfessionDBProtoTypes.h"

namespace KBVEProfessionMap
{
	FORCEINLINE FKBVEProfessionResource FromGen(const FKBVEGenItemAmount& G)
	{
		FKBVEProfessionResource R;
		R.ItemRef  = KBVERegistry::Name(G.ItemRef);
		R.ItemName = G.ItemName;
		R.Quantity = G.Quantity > 0 ? G.Quantity : 1;
		R.Chance   = G.bHasChance ? G.Chance : 1.f;
		R.bConsumed = !G.bHasConsumed || G.Consumed;
		return R;
	}

	FORCEINLINE FKBVEProfessionActionDef FromGen(const FKBVEGenProfession& P, const FKBVEGenProfessionAction& A)
	{
		FKBVEProfessionActionDef D;
		D.Ref             = KBVERegistry::Name(A.Ref);
		D.ProfessionRef   = KBVERegistry::Name(P.Ref);
		D.Name            = A.Name;
		D.Description     = A.Description;
		D.RequiredLevel   = A.RequiredLevel;
		D.XpReward        = A.XpReward;
		D.DurationMs      = A.DurationMs;
		D.Key             = A.Key;
		D.FacilityRefs    = KBVERegistry::Names(A.FacilityRefs);
		D.ResourceNodeRef = KBVERegistry::Name(A.ResourceNodeRef);
		D.ToolRefs        = KBVERegistry::Names(A.ToolRefs);
		D.OutgrownLevel   = A.OutgrownLevel;
		D.HastePerLevel   = A.HastePerLevel;
		D.SparePerLevel   = A.SparePerLevel;
		D.CarePerLevel    = A.CarePerLevel;
		for (const EKBVEGenVehicleModuleKind Kind : A.Mends) D.Mends.Add(KBVERegistry::Slug(Kind));
		for (const FKBVEGenItemAmount& I : A.Inputs) D.Inputs.Add(FromGen(I));
		for (const FKBVEGenItemAmount& O : A.Outputs) D.Outputs.Add(FromGen(O));
		return D;
	}

	FORCEINLINE FKBVEProfessionDef FromGen(const FKBVEGenProfession& G)
	{
		FKBVEProfessionDef P;
		P.Ref         = KBVERegistry::Name(G.Ref);
		P.Key         = G.Key;
		P.Id          = G.Id.ToString();
		P.Name        = G.Name;
		P.Description = G.Description;
		P.Category    = G.Category == EKBVEGenProfessionCategory::Unspecified ? FString() : KBVERegistry::Slug(G.Category).ToString();
		P.Tags        = KBVERegistry::Names(G.Tags);
		P.MaxLevel    = G.MaxLevel;
		P.TradeLevel  = G.TradeLevel;
		for (const FKBVEGenProfessionAction& A : G.Actions)
		{
			if (!A.Ref.IsEmpty()) P.ActionRefs.Add(KBVERegistry::Name(A.Ref));
		}
		return P;
	}
}
