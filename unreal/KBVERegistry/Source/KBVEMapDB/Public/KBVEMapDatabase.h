#pragma once

#include "CoreMinimal.h"
#include "Generated/KBVEMapDBProtoTypes.h"
#include "KBVEMapTypes.h"
#include "KBVERegistrySubsystem.h"
#include "KBVEMapDatabase.generated.h"

UCLASS()
class KBVEMAPDB_API UKBVEMapDatabase : public UKBVERegistrySubsystem
{
	GENERATED_BODY()

public:
	const FKBVEWorldObjectDef* FindObjectByRef(FName Ref) const;

	/** The whole published row, for the facets FKBVEWorldObjectDef does not carry. */
	const FKBVEGenMapWorldObjectDef* FindRow(FName Ref) const;

	UFUNCTION(BlueprintCallable, Category = "KBVE|Map")
	bool GetObjectByRef(FName Ref, FKBVEWorldObjectDef& OutDef) const;

	const TArray<FKBVEWorldObjectDef>& GetAllObjects() const;

	UFUNCTION(BlueprintCallable, Category = "KBVE|Map")
	int32 NumObjects() const { return GetAllObjects().Num(); }

protected:
	virtual FString GetRegistryName() const override { return TEXT("mapdb"); }
	virtual FDecode GetDecode() const override;
};
