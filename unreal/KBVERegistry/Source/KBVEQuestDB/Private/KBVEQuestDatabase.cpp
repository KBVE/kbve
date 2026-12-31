#include "KBVEQuestDatabase.h"

#include "Generated/KBVEQuestDBDecode.h"
#include "KBVEQuestMap.h"

namespace
{
	struct FQuestTables : FKBVERegistryTables
	{
		TKBVERegistryTable<FKBVEQuestDef> Quests;
		TKBVERegistryTable<FKBVEQuestChainDef> Chains;
	};

	TSharedPtr<const FKBVERegistryTables> DecodeQuests(TConstArrayView<uint8> Bytes)
	{
		FKBVEGenQuestRegistry Registry;
		if (!KBVERegistry::Decode(Bytes, Registry)) return nullptr;

		TSharedRef<FQuestTables> Tables = MakeShared<FQuestTables>();
		Tables->Meta = MoveTemp(Registry.Meta);
		for (const FKBVEGenQuest& Row : Registry.Quests)
		{
			Tables->Quests.Add(TEXT("quest"), Row.Ref, 0, KBVEQuestMap::FromGen(Row));
		}
		for (const FKBVEGenQuestChain& Row : Registry.Chains)
		{
			Tables->Chains.Add(TEXT("quest chain"), Row.Ref, 0, KBVEQuestMap::FromGen(Row));
		}
		return Tables;
	}
}

UKBVERegistrySubsystem::FDecode UKBVEQuestDatabase::GetDecode() const
{
	return &DecodeQuests;
}

const FKBVEQuestDef* UKBVEQuestDatabase::FindByRef(FName Ref) const
{
	return LoadedAs<FQuestTables>().Quests.Find(Ref);
}

const TArray<FKBVEQuestDef>& UKBVEQuestDatabase::GetAll() const
{
	return LoadedAs<FQuestTables>().Quests.All();
}

const FKBVEQuestChainDef* UKBVEQuestDatabase::FindChainByRef(FName Ref) const
{
	return LoadedAs<FQuestTables>().Chains.Find(Ref);
}

const TArray<FKBVEQuestChainDef>& UKBVEQuestDatabase::GetAllChains() const
{
	return LoadedAs<FQuestTables>().Chains.All();
}

bool UKBVEQuestDatabase::GetQuestByRef(FName Ref, FKBVEQuestDef& OutDef) const
{
	const FKBVEQuestDef* Def = FindByRef(Ref);
	if (Def) OutDef = *Def;
	return Def != nullptr;
}

bool UKBVEQuestDatabase::GetChainByRef(FName Ref, FKBVEQuestChainDef& OutDef) const
{
	const FKBVEQuestChainDef* Def = FindChainByRef(Ref);
	if (Def) OutDef = *Def;
	return Def != nullptr;
}

TArray<FKBVEQuestDef> UKBVEQuestDatabase::GetQuestsByCategory(EKBVEQuestCategory Category) const
{
	return GetAll().FilterByPredicate([Category](const FKBVEQuestDef& Quest) { return Quest.Category == Category; });
}

TArray<FKBVEQuestDef> UKBVEQuestDatabase::GetQuestsByTag(FName Tag) const
{
	return GetAll().FilterByPredicate([Tag](const FKBVEQuestDef& Quest) { return Quest.Tags.Contains(Tag); });
}

TArray<FKBVEQuestDef> UKBVEQuestDatabase::GetQuestsByGiverNpc(FName NpcRef) const
{
	return GetAll().FilterByPredicate([NpcRef](const FKBVEQuestDef& Quest) { return Quest.GiverNpcRefs.Contains(NpcRef); });
}
