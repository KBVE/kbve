#pragma once

#include "CoreMinimal.h"
#include "Generated/KBVENPCDBProtoTypes.h"
#include "KBVENpcTypes.h"
#include "KBVERegistrySubsystem.h"
#include "KBVENpcDatabase.generated.h"

UCLASS()
class KBVENPCDB_API UKBVENpcDatabase : public UKBVERegistrySubsystem
{
	GENERATED_BODY()

public:
	UFUNCTION(BlueprintCallable, Category = "KBVE|NPC")
	bool GetNpcByRef(FName Ref, FKBVENpcDef& OutDef) const;

	const FKBVENpcDef* FindByRef(FName Ref) const;

	/** The whole published row, for the facets FKBVENpcDef does not carry. */
	const FKBVEGenNpc* FindRow(FName Ref) const;

	const TArray<FKBVENpcDef>& GetAll() const;

	UFUNCTION(BlueprintCallable, Category = "KBVE|NPC")
	int32 Num() const { return GetAll().Num(); }

protected:
	virtual FString GetRegistryName() const override { return TEXT("npcdb"); }
	virtual FDecode GetDecode() const override;
};
