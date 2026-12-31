#pragma once

#include "CoreMinimal.h"
#include "Generated/KBVEProfessionDBProtoTypes.h"
#include "KBVEProfessionTypes.h"
#include "KBVERegistrySubsystem.h"
#include "KBVEProfessionDBDatabase.generated.h"

UCLASS()
class KBVEPROFESSIONDB_API UKBVEProfessionDBDatabase : public UKBVERegistrySubsystem
{
	GENERATED_BODY()

public:
	const FKBVEProfessionActionDef* LookupActionByRef(FName Ref) const;

	UFUNCTION(BlueprintCallable, Category = "KBVE|ProfessionDB")
	bool GetActionByRef(FName Ref, FKBVEProfessionActionDef& OutDef) const;

	const TArray<FKBVEProfessionActionDef>& GetAllActions() const;

	UFUNCTION(BlueprintCallable, Category = "KBVE|ProfessionDB")
	int32 Num() const { return GetAllActions().Num(); }

	UFUNCTION(BlueprintCallable, Category = "KBVE|ProfessionDB")
	TArray<FKBVEProfessionActionDef> GetActionsByProfession(FName ProfessionRef) const;

	const FKBVEProfessionDef* FindProfessionByRef(FName Ref) const;

	/** The whole published row, for the facets FKBVEProfessionDef does not carry. */
	const FKBVEGenProfession* FindRow(FName Ref) const;

	UFUNCTION(BlueprintCallable, Category = "KBVE|ProfessionDB")
	bool GetProfessionByRef(FName Ref, FKBVEProfessionDef& OutDef) const;

	const TArray<FKBVEProfessionDef>& GetAllProfessions() const;

protected:
	virtual FString GetRegistryName() const override { return TEXT("professiondb"); }
	virtual FDecode GetDecode() const override;
};
