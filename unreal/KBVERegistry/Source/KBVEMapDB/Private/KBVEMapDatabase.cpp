#include "KBVEMapDatabase.h"

#include "Generated/KBVEMapDBDecode.h"

namespace
{
	struct FMapTables : FKBVERegistryTables
	{
		TKBVERegistryTable<FKBVEWorldObjectDef> Objects;
		TKBVERegistryTable<FKBVEGenMapWorldObjectDef> Rows;
	};

	FKBVEWorldObjectDef FromGen(const FKBVEGenMapWorldObjectDef& G)
	{
		FKBVEWorldObjectDef Def;
		Def.Id                  = G.Id.ToString();
		Def.Ref                 = KBVERegistry::Name(G.Ref);
		Def.Name                = G.Name;
		Def.Description         = G.Description;
		Def.Type                = KBVERegistry::Slug(G.Type);
		Def.SubKind             = KBVERegistry::Name(G.SubKind);
		Def.Img                 = G.Img;
		Def.bInteractable       = G.Interactable;
		Def.bDestructible       = G.Destructible;
		Def.HarvestYield        = G.HarvestYield;
		Def.MaxAmount           = G.MaxAmount;
		Def.InitialAmount       = G.bHasInitialAmount ? G.InitialAmount : G.MaxAmount;
		Def.HarvestTimeMs       = G.HarvestTimeMs;
		Def.ProfessionActionRef = KBVERegistry::Name(G.ProfessionActionRef);
		Def.HarvestWeight       = G.HarvestWeight;
		Def.SpawnWeight         = G.SpawnWeight;
		Def.SpawnCount          = G.SpawnCount;
		return Def;
	}

	TSharedPtr<const FKBVERegistryTables> DecodeMap(TConstArrayView<uint8> Bytes)
	{
		FKBVEGenMapRegistry Registry;
		if (!KBVERegistry::Decode(Bytes, Registry)) return nullptr;

		TSharedRef<FMapTables> Tables = MakeShared<FMapTables>();
		Tables->Meta = MoveTemp(Registry.Meta);
		for (FKBVEGenMapWorldObjectDef& Row : Registry.ObjectDefs)
		{
			const FString Ref = Row.Ref;
			if (Tables->Objects.Add(TEXT("world object"), Ref, 0, FromGen(Row)))
			{
				Tables->Rows.Add(TEXT("world object"), Ref, 0, MoveTemp(Row));
			}
		}
		return Tables;
	}
}

UKBVERegistrySubsystem::FDecode UKBVEMapDatabase::GetDecode() const
{
	return &DecodeMap;
}

const FKBVEWorldObjectDef* UKBVEMapDatabase::FindObjectByRef(FName Ref) const
{
	return LoadedAs<FMapTables>().Objects.Find(Ref);
}

const FKBVEGenMapWorldObjectDef* UKBVEMapDatabase::FindRow(FName Ref) const
{
	return LoadedAs<FMapTables>().Rows.Find(Ref);
}

const TArray<FKBVEWorldObjectDef>& UKBVEMapDatabase::GetAllObjects() const
{
	return LoadedAs<FMapTables>().Objects.All();
}

bool UKBVEMapDatabase::GetObjectByRef(FName Ref, FKBVEWorldObjectDef& OutDef) const
{
	const FKBVEWorldObjectDef* Def = FindObjectByRef(Ref);
	if (Def) OutDef = *Def;
	return Def != nullptr;
}
