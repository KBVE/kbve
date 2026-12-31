#pragma once

#include "CoreMinimal.h"
#include "Generated/KBVESpellDBProtoTypes.h"
#include "KBVERegistrySubsystem.h"
#include "KBVESpellDatabase.generated.h"

UCLASS()
class KBVESPELLDB_API UKBVESpellDatabase : public UKBVERegistrySubsystem
{
	GENERATED_BODY()

public:
	const FKBVEGenSpell* LookupByRef(FName Ref) const;
	const FKBVEGenSpell* LookupByKey(int32 Key) const;

	UFUNCTION(BlueprintCallable, Category = "KBVE|SpellDB")
	bool GetSpellByRef(FName Ref, FKBVEGenSpell& OutSpell) const;

	UFUNCTION(BlueprintCallable, Category = "KBVE|SpellDB")
	bool GetSpellByKey(int32 Key, FKBVEGenSpell& OutSpell) const;

	const TArray<FKBVEGenSpell>& GetAll() const;

	UFUNCTION(BlueprintCallable, Category = "KBVE|SpellDB")
	int32 Num() const { return GetAll().Num(); }

protected:
	virtual FString GetRegistryName() const override { return TEXT("spelldb"); }
	virtual FDecode GetDecode() const override;
};
