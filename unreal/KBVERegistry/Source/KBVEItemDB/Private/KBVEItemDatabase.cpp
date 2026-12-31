#include "KBVEItemDatabase.h"

#include "Generated/KBVEItemDBDecode.h"
#include "KBVEItemCatalogStore.h"
#include "KBVEItemMap.h"

namespace
{
	struct FItemTables : FKBVERegistryTables
	{
		TKBVERegistryTable<FKBVEItemDef> Items;
		TKBVERegistryTable<FKBVEGenItem> Rows;
	};

	TSharedPtr<const FKBVERegistryTables> DecodeItems(TConstArrayView<uint8> Bytes)
	{
		FKBVEGenItemRegistry Registry;
		if (!KBVERegistry::Decode(Bytes, Registry)) return nullptr;

		TSharedRef<FItemTables> Tables = MakeShared<FItemTables>();
		Tables->Meta = MoveTemp(Registry.Meta);
		for (FKBVEGenItem& Row : Registry.Items)
		{
			const FString Ref = Row.Ref;
			const int32 Key = Row.Key;
			if (Tables->Items.Add(TEXT("item"), Ref, Key, KBVEItemMap::FromGen(Row)))
			{
				Tables->Rows.Add(TEXT("item"), Ref, Key, MoveTemp(Row));
			}
		}
		return Tables;
	}
}

UKBVERegistrySubsystem::FDecode UKBVEItemDatabase::GetDecode() const
{
	return &DecodeItems;
}

const FKBVEItemDef* UKBVEItemDatabase::LookupByKey(int32 Key) const
{
	return LoadedAs<FItemTables>().Items.Find(Key);
}

const FKBVEItemDef* UKBVEItemDatabase::LookupByRef(FName Ref) const
{
	return LoadedAs<FItemTables>().Items.Find(Ref);
}

const FKBVEGenItem* UKBVEItemDatabase::FindRow(FName Ref) const
{
	return LoadedAs<FItemTables>().Rows.Find(Ref);
}

const TArray<FKBVEItemDef>& UKBVEItemDatabase::GetAll() const
{
	return LoadedAs<FItemTables>().Items.All();
}

bool UKBVEItemDatabase::GetItemByKey(int32 Key, FKBVEItemDef& OutDef) const
{
	const FKBVEItemDef* Def = LookupByKey(Key);
	if (Def) OutDef = *Def;
	return Def != nullptr;
}

bool UKBVEItemDatabase::GetItemByRef(FName Ref, FKBVEItemDef& OutDef) const
{
	const FKBVEItemDef* Def = LookupByRef(Ref);
	if (Def) OutDef = *Def;
	return Def != nullptr;
}

bool UKBVEItemDatabase::PersistCatalogToDb(const FString& DbPath) const
{
	FKBVEItemCatalogStore Store;
	if (!Store.Open(DbPath))
	{
		return false;
	}
	const bool bOk = Store.SaveCatalog(GetAll());
	Store.Close();
	return bOk;
}
