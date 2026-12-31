#pragma once

#include "CoreMinimal.h"
#include "KBVERegistryTypes.generated.h"

/** kbve.type.v1.Ulid: 16 bytes, or none where the row carries no id. */
USTRUCT(BlueprintType)
struct KBVEREGISTRYCORE_API FKBVERegistryUlid
{
	GENERATED_BODY()

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "KBVE|Registry")
	TArray<uint8> Value;

	bool IsValid() const { return Value.Num() == 16; }

	/** 26 characters of Crockford base32, or empty where it is not valid. */
	FString ToString() const;
};

/** google.protobuf.Struct, one level deep. */
USTRUCT(BlueprintType)
struct KBVEREGISTRYCORE_API FKBVERegistryStruct
{
	GENERATED_BODY()

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "KBVE|Registry")
	TMap<FString, double> Numbers;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "KBVE|Registry")
	TMap<FString, bool> Flags;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "KBVE|Registry")
	TMap<FString, FString> Strings;

	/** Keys holding a null, a list or another struct, whose values are not kept. */
	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "KBVE|Registry")
	TArray<FString> Unread;
};
