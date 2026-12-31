#include "KBVESpellDatabase.h"

#include "Generated/KBVESpellDBDecode.h"

namespace
{
	struct FSpellTables : FKBVERegistryTables
	{
		TKBVERegistryTable<FKBVEGenSpell> Spells;
	};

	TSharedPtr<const FKBVERegistryTables> DecodeSpells(TConstArrayView<uint8> Bytes)
	{
		FKBVEGenSpellRegistry Registry;
		if (!KBVERegistry::Decode(Bytes, Registry)) return nullptr;

		TSharedRef<FSpellTables> Tables = MakeShared<FSpellTables>();
		Tables->Meta = MoveTemp(Registry.Meta);
		for (FKBVEGenSpell& Row : Registry.Spells)
		{
			const FString Ref = Row.Ref;
			const int32 Key = Row.Key;
			Tables->Spells.Add(TEXT("spell"), Ref, Key, MoveTemp(Row));
		}
		return Tables;
	}
}

UKBVERegistrySubsystem::FDecode UKBVESpellDatabase::GetDecode() const
{
	return &DecodeSpells;
}

const FKBVEGenSpell* UKBVESpellDatabase::LookupByRef(FName Ref) const
{
	return LoadedAs<FSpellTables>().Spells.Find(Ref);
}

const FKBVEGenSpell* UKBVESpellDatabase::LookupByKey(int32 Key) const
{
	return LoadedAs<FSpellTables>().Spells.Find(Key);
}

const TArray<FKBVEGenSpell>& UKBVESpellDatabase::GetAll() const
{
	return LoadedAs<FSpellTables>().Spells.All();
}

bool UKBVESpellDatabase::GetSpellByRef(FName Ref, FKBVEGenSpell& OutSpell) const
{
	const FKBVEGenSpell* Row = LookupByRef(Ref);
	if (Row) OutSpell = *Row;
	return Row != nullptr;
}

bool UKBVESpellDatabase::GetSpellByKey(int32 Key, FKBVEGenSpell& OutSpell) const
{
	const FKBVEGenSpell* Row = LookupByKey(Key);
	if (Row) OutSpell = *Row;
	return Row != nullptr;
}
