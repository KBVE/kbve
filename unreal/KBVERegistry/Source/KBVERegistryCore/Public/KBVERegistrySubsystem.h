#pragma once

#include "CoreMinimal.h"
#include "KBVERegistryTable.h"
#include "Subsystems/GameInstanceSubsystem.h"
#include "Templates/SharedPointer.h"
#include "KBVERegistrySubsystem.generated.h"

DECLARE_DYNAMIC_MULTICAST_DELEGATE_OneParam(FKBVEOnRegistryLoaded, bool, bSucceeded);

/**
 * Loads one published registry (kbve.com/api/registry/<name>.binpb), by default
 * from Content/Data/<name>.binpb as the game instance starts. That read is off
 * the game thread, so lookups find nothing until OnLoaded fires. A load that
 * fails leaves the rows of the last one in place, and one that succeeds
 * invalidates every row pointer handed out before it.
 */
UCLASS(Abstract)
class KBVEREGISTRYCORE_API UKBVERegistrySubsystem : public UGameInstanceSubsystem
{
	GENERATED_BODY()

public:
	virtual void Initialize(FSubsystemCollectionBase& Collection) override;
	virtual void Deinitialize() override;

	/** Fires on the game thread after every load, whether or not it worked. */
	UPROPERTY(BlueprintAssignable, Category = "KBVE|Registry")
	FKBVEOnRegistryLoaded OnLoaded;

	UFUNCTION(BlueprintCallable, Category = "KBVE|Registry")
	bool IsLoaded() const { return Loaded.IsValid(); }

	UFUNCTION(BlueprintCallable, Category = "KBVE|Registry")
	void LoadFromFileAsync(const FString& FilePath);

	/** Reads and decodes on the calling thread. */
	UFUNCTION(BlueprintCallable, Category = "KBVE|Registry")
	bool LoadFromFile(const FString& FilePath);

	bool LoadFromBytes(TConstArrayView<uint8> Bytes);

	/** The provenance the registry was published with. */
	UFUNCTION(BlueprintCallable, Category = "KBVE|Registry")
	FKBVEGenRegistryMeta GetMeta() const { return LoadedAs<FKBVERegistryTables>().Meta; }

protected:
	/** Null where the bytes do not parse. Called off the game thread. */
	using FDecode = TSharedPtr<const FKBVERegistryTables> (*)(TConstArrayView<uint8> Bytes);

	/** The registry's published name, e.g. "itemdb". */
	virtual FString GetRegistryName() const PURE_VIRTUAL(UKBVERegistrySubsystem::GetRegistryName, return FString(););
	virtual FDecode GetDecode() const PURE_VIRTUAL(UKBVERegistrySubsystem::GetDecode, return nullptr;);

	/** What is loaded, or empty tables where nothing is. */
	template <typename TTables>
	const TTables& LoadedAs() const
	{
		static const TTables Empty{};
		return Loaded.IsValid() ? static_cast<const TTables&>(*Loaded) : Empty;
	}

private:
	bool Finish(const FString& From, TSharedPtr<const FKBVERegistryTables> Tables);

	TSharedPtr<const FKBVERegistryTables> Loaded;

	/** Counts loads started, so a slow one cannot land over a later one. */
	int32 LoadsStarted = 0;
};
