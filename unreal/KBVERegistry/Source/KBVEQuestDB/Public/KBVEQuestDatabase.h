#pragma once

#include "CoreMinimal.h"
#include "KBVEQuestTypes.h"
#include "KBVERegistrySubsystem.h"
#include "KBVEQuestDatabase.generated.h"

UCLASS()
class KBVEQUESTDB_API UKBVEQuestDatabase : public UKBVERegistrySubsystem
{
	GENERATED_BODY()

public:
	const FKBVEQuestDef* FindByRef(FName Ref) const;

	UFUNCTION(BlueprintCallable, Category = "KBVE|Quest")
	bool GetQuestByRef(FName Ref, FKBVEQuestDef& OutDef) const;

	const TArray<FKBVEQuestDef>& GetAll() const;

	UFUNCTION(BlueprintCallable, Category = "KBVE|Quest")
	int32 Num() const { return GetAll().Num(); }

	const FKBVEQuestChainDef* FindChainByRef(FName Ref) const;

	UFUNCTION(BlueprintCallable, Category = "KBVE|Quest")
	bool GetChainByRef(FName Ref, FKBVEQuestChainDef& OutDef) const;

	const TArray<FKBVEQuestChainDef>& GetAllChains() const;

	UFUNCTION(BlueprintCallable, Category = "KBVE|Quest")
	TArray<FKBVEQuestDef> GetQuestsByCategory(EKBVEQuestCategory Category) const;

	UFUNCTION(BlueprintCallable, Category = "KBVE|Quest")
	TArray<FKBVEQuestDef> GetQuestsByTag(FName Tag) const;

	UFUNCTION(BlueprintCallable, Category = "KBVE|Quest")
	TArray<FKBVEQuestDef> GetQuestsByGiverNpc(FName NpcRef) const;

protected:
	virtual FString GetRegistryName() const override { return TEXT("questdb"); }
	virtual FDecode GetDecode() const override;
};
