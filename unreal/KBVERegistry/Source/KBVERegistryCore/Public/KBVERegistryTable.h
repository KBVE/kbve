#pragma once

#include "CoreMinimal.h"
#include "Generated/KBVERegistryCoreProtoTypes.h"
#include "KBVERegistryWire.h"

KBVEREGISTRYCORE_API DECLARE_LOG_CATEGORY_EXTERN(LogKBVERegistry, Log, All);

/** One registry's rows as a game reads them, built off the game thread. */
struct FKBVERegistryTables
{
	virtual ~FKBVERegistryTables() = default;

	FKBVEGenRegistryMeta Meta;
};

/** Rows by ref, and by key where they have one. */
template <typename T>
class TKBVERegistryTable
{
public:
	/** False where the row has no ref or its ref is taken. A taken key stays with the first row, and this one is found by ref. */
	bool Add(const TCHAR* What, const FString& Ref, int32 Key, T Row)
	{
		const FName Name(*Ref);
		if (Name.IsNone())
		{
			UE_LOG(LogKBVERegistry, Error, TEXT("%s with key %d has no ref, so it is left out"), What, Key);
			return false;
		}
		if (ByRef.Contains(Name))
		{
			UE_LOG(LogKBVERegistry, Error, TEXT("%s '%s' (key %d) repeats an earlier ref, so it is left out"), What, *Ref, Key);
			return false;
		}
		const bool bKeyTaken = Key > 0 && ByKey.Contains(Key);
		if (bKeyTaken)
		{
			UE_LOG(LogKBVERegistry, Error, TEXT("%s '%s' repeats key %d, so it is found by ref alone"), What, *Ref, Key);
		}
		const int32 Index = Rows.Add(MoveTemp(Row));
		ByRef.Add(Name, Index);
		if (Key > 0 && !bKeyTaken) ByKey.Add(Key, Index);
		return true;
	}

	const T* Find(FName Ref) const
	{
		const int32* Index = ByRef.Find(Ref);
		return Index ? &Rows[*Index] : nullptr;
	}

	const T* Find(int32 Key) const
	{
		const int32* Index = ByKey.Find(Key);
		return Index ? &Rows[*Index] : nullptr;
	}

	const TArray<T>& All() const { return Rows; }
	int32 Num() const { return Rows.Num(); }

private:
	TArray<T> Rows;
	TMap<FName, int32> ByRef;
	TMap<int32, int32> ByKey;
};

namespace KBVERegistry
{
	/** The whole of `Bytes` as a registry message, or false where it does not parse. */
	template <typename TRegistry>
	bool Decode(TConstArrayView<uint8> Bytes, TRegistry& Out)
	{
		FKBVEWireReader In(Bytes);
		KBVEDecode(In, Out);
		return In.IsOk();
	}

	/** `ResourceNode` as `resource_node`, the way a content row spells it. */
	KBVEREGISTRYCORE_API FName Slug(const UEnum* Enum, int64 Value);

	/** As above, and none where the row left it unspecified. */
	template <typename TEnum>
	FName Slug(TEnum Value)
	{
		return static_cast<int64>(Value) == 0 ? FName() : Slug(StaticEnum<TEnum>(), static_cast<int64>(Value));
	}

	inline FName Name(const FString& Text)
	{
		return Text.IsEmpty() ? FName() : FName(*Text);
	}

	inline TArray<FName> Names(const TArray<FString>& Texts)
	{
		TArray<FName> Out;
		Out.Reserve(Texts.Num());
		for (const FString& Text : Texts)
		{
			if (!Text.IsEmpty()) Out.Add(FName(*Text));
		}
		return Out;
	}
}
