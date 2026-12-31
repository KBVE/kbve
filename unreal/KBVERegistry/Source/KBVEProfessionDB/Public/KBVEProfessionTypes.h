#pragma once

#include "CoreMinimal.h"
#include "KBVEProfessionTypes.generated.h"

USTRUCT(BlueprintType)
struct FKBVEProfessionResource
{
	GENERATED_BODY()

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "KBVE|ProfessionDB")
	FName ItemRef;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "KBVE|ProfessionDB")
	FString ItemName;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "KBVE|ProfessionDB")
	int32 Quantity = 1;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "KBVE|ProfessionDB")
	float Chance = 1.f;

	/** Whether performing the action uses it up. */
	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "KBVE|ProfessionDB")
	bool bConsumed = true;
};

USTRUCT(BlueprintType)
struct FKBVEProfessionActionDef
{
	GENERATED_BODY()

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "KBVE|ProfessionDB")
	FName Ref;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "KBVE|ProfessionDB")
	FName ProfessionRef;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "KBVE|ProfessionDB")
	FString Name;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "KBVE|ProfessionDB")
	FString Description;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "KBVE|ProfessionDB")
	int32 RequiredLevel = 0;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "KBVE|ProfessionDB")
	int32 XpReward = 0;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "KBVE|ProfessionDB")
	int32 DurationMs = 0;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "KBVE|ProfessionDB")
	int32 Key = 0;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "KBVE|ProfessionDB")
	TArray<FName> FacilityRefs;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "KBVE|ProfessionDB")
	FName ResourceNodeRef;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "KBVE|ProfessionDB")
	TArray<FName> ToolRefs;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "KBVE|ProfessionDB")
	TArray<FKBVEProfessionResource> Inputs;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "KBVE|ProfessionDB")
	TArray<FKBVEProfessionResource> Outputs;

	/** The level from which it teaches nothing, or zero where it never stops. */
	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "KBVE|ProfessionDB")
	int32 OutgrownLevel = 0;

	/** For each level past RequiredLevel: the share taken off DurationMs, */
	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "KBVE|ProfessionDB")
	float HastePerLevel = 0.f;

	/** the chance of one more of the first output, */
	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "KBVE|ProfessionDB")
	float SparePerLevel = 0.f;

	/** and the chance a use leaves the tool unworn. */
	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "KBVE|ProfessionDB")
	float CarePerLevel = 0.f;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "KBVE|ProfessionDB")
	TArray<FName> Mends;

	bool IsValid() const { return !Ref.IsNone(); }
};

USTRUCT(BlueprintType)
struct FKBVEProfessionDef
{
	GENERATED_BODY()

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "KBVE|ProfessionDB")
	FName Ref;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "KBVE|ProfessionDB")
	int32 Key = 0;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "KBVE|ProfessionDB")
	FString Id;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "KBVE|ProfessionDB")
	FString Name;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "KBVE|ProfessionDB")
	FString Description;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "KBVE|ProfessionDB")
	FString Category;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "KBVE|ProfessionDB")
	TArray<FName> Tags;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "KBVE|ProfessionDB")
	int32 MaxLevel = 0;

	/** The level a hired hand works at, or zero where the row does not say. */
	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "KBVE|ProfessionDB")
	int32 TradeLevel = 0;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "KBVE|ProfessionDB")
	TArray<FName> ActionRefs;

	bool IsValid() const { return !Ref.IsNone(); }
};
