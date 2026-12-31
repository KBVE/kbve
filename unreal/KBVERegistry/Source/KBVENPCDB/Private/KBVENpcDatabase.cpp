#include "KBVENpcDatabase.h"

#include "Generated/KBVENPCDBDecode.h"
#include "KBVENpcMap.h"

namespace
{
	struct FNpcTables : FKBVERegistryTables
	{
		TKBVERegistryTable<FKBVENpcDef> Npcs;
		TKBVERegistryTable<FKBVEGenNpc> Rows;
	};

	TSharedPtr<const FKBVERegistryTables> DecodeNpcs(TConstArrayView<uint8> Bytes)
	{
		FKBVEGenNpcRegistry Registry;
		if (!KBVERegistry::Decode(Bytes, Registry)) return nullptr;

		TSharedRef<FNpcTables> Tables = MakeShared<FNpcTables>();
		Tables->Meta = MoveTemp(Registry.Meta);
		for (FKBVEGenNpc& Row : Registry.Npcs)
		{
			const FString Ref = Row.Ref;
			if (Tables->Npcs.Add(TEXT("npc"), Ref, 0, KBVENpcMap::FromGen(Row)))
			{
				Tables->Rows.Add(TEXT("npc"), Ref, 0, MoveTemp(Row));
			}
		}
		return Tables;
	}
}

UKBVERegistrySubsystem::FDecode UKBVENpcDatabase::GetDecode() const
{
	return &DecodeNpcs;
}

const FKBVENpcDef* UKBVENpcDatabase::FindByRef(FName Ref) const
{
	return LoadedAs<FNpcTables>().Npcs.Find(Ref);
}

const FKBVEGenNpc* UKBVENpcDatabase::FindRow(FName Ref) const
{
	return LoadedAs<FNpcTables>().Rows.Find(Ref);
}

const TArray<FKBVENpcDef>& UKBVENpcDatabase::GetAll() const
{
	return LoadedAs<FNpcTables>().Npcs.All();
}

bool UKBVENpcDatabase::GetNpcByRef(FName Ref, FKBVENpcDef& OutDef) const
{
	const FKBVENpcDef* Def = FindByRef(Ref);
	if (Def) OutDef = *Def;
	return Def != nullptr;
}
