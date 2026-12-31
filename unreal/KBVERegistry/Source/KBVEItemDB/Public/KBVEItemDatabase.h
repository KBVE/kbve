#pragma once

#include "CoreMinimal.h"
#include "Generated/KBVEItemDBProtoTypes.h"
#include "KBVEItemTypes.h"
#include "KBVERegistrySubsystem.h"
#include "KBVEItemDatabase.generated.h"

UCLASS()
class KBVEITEMDB_API UKBVEItemDatabase : public UKBVERegistrySubsystem
{
	GENERATED_BODY()

public:
	const FKBVEItemDef* LookupByKey(int32 Key) const;
	const FKBVEItemDef* LookupByRef(FName Ref) const;

	/** The whole published row, for the facets FKBVEItemDef does not carry. */
	const FKBVEGenItem* FindRow(FName Ref) const;

	UFUNCTION(BlueprintCallable, Category = "KBVE|Item")
	bool GetItemByKey(int32 Key, FKBVEItemDef& OutDef) const;

	UFUNCTION(BlueprintCallable, Category = "KBVE|Item")
	bool GetItemByRef(FName Ref, FKBVEItemDef& OutDef) const;

	const TArray<FKBVEItemDef>& GetAll() const;

	UFUNCTION(BlueprintCallable, Category = "KBVE|Item")
	int32 Num() const { return GetAll().Num(); }

	UFUNCTION(BlueprintCallable, Category = "KBVE|Item")
	bool PersistCatalogToDb(const FString& DbPath) const;

protected:
	virtual FString GetRegistryName() const override { return TEXT("itemdb"); }
	virtual FDecode GetDecode() const override;
};
