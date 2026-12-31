#include "KBVEProfessionDBDatabase.h"

#include "Generated/KBVEProfessionDBDecode.h"
#include "KBVEProfessionMap.h"

namespace
{
	struct FProfessionTables : FKBVERegistryTables
	{
		TKBVERegistryTable<FKBVEProfessionActionDef> Actions;
		TKBVERegistryTable<FKBVEProfessionDef> Professions;
		TKBVERegistryTable<FKBVEGenProfession> Rows;
	};

	TSharedPtr<const FKBVERegistryTables> DecodeProfessions(TConstArrayView<uint8> Bytes)
	{
		FKBVEGenProfessionRegistry Registry;
		if (!KBVERegistry::Decode(Bytes, Registry)) return nullptr;

		TSharedRef<FProfessionTables> Tables = MakeShared<FProfessionTables>();
		Tables->Meta = MoveTemp(Registry.Meta);
		for (FKBVEGenProfession& Row : Registry.Professions)
		{
			const FString Ref = Row.Ref;
			const int32 Key = Row.Key;
			if (!Tables->Professions.Add(TEXT("profession"), Ref, Key, KBVEProfessionMap::FromGen(Row))) continue;

			for (const FKBVEGenProfessionAction& Action : Row.Actions)
			{
				Tables->Actions.Add(TEXT("profession action"), Action.Ref, Action.Key, KBVEProfessionMap::FromGen(Row, Action));
			}
			Tables->Rows.Add(TEXT("profession"), Ref, Key, MoveTemp(Row));
		}
		return Tables;
	}
}

UKBVERegistrySubsystem::FDecode UKBVEProfessionDBDatabase::GetDecode() const
{
	return &DecodeProfessions;
}

const FKBVEProfessionActionDef* UKBVEProfessionDBDatabase::LookupActionByRef(FName Ref) const
{
	return LoadedAs<FProfessionTables>().Actions.Find(Ref);
}

const TArray<FKBVEProfessionActionDef>& UKBVEProfessionDBDatabase::GetAllActions() const
{
	return LoadedAs<FProfessionTables>().Actions.All();
}

const FKBVEProfessionDef* UKBVEProfessionDBDatabase::FindProfessionByRef(FName Ref) const
{
	return LoadedAs<FProfessionTables>().Professions.Find(Ref);
}

const FKBVEGenProfession* UKBVEProfessionDBDatabase::FindRow(FName Ref) const
{
	return LoadedAs<FProfessionTables>().Rows.Find(Ref);
}

const TArray<FKBVEProfessionDef>& UKBVEProfessionDBDatabase::GetAllProfessions() const
{
	return LoadedAs<FProfessionTables>().Professions.All();
}

bool UKBVEProfessionDBDatabase::GetActionByRef(FName Ref, FKBVEProfessionActionDef& OutDef) const
{
	const FKBVEProfessionActionDef* Def = LookupActionByRef(Ref);
	if (Def) OutDef = *Def;
	return Def != nullptr;
}

TArray<FKBVEProfessionActionDef> UKBVEProfessionDBDatabase::GetActionsByProfession(FName ProfessionRef) const
{
	return GetAllActions().FilterByPredicate([ProfessionRef](const FKBVEProfessionActionDef& Action)
	{
		return Action.ProfessionRef == ProfessionRef;
	});
}

bool UKBVEProfessionDBDatabase::GetProfessionByRef(FName Ref, FKBVEProfessionDef& OutDef) const
{
	const FKBVEProfessionDef* Def = FindProfessionByRef(Ref);
	if (Def) OutDef = *Def;
	return Def != nullptr;
}
