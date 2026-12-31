#include "KBVERegistrySubsystem.h"

#include "Async/Async.h"
#include "Misc/FileHelper.h"
#include "Misc/Paths.h"
#include "Tasks/Task.h"
#include "UObject/WeakObjectPtr.h"

DEFINE_LOG_CATEGORY(LogKBVERegistry);

namespace KBVERegistry
{
	FName Slug(const UEnum* Enum, int64 Value)
	{
		const FString Pascal = Enum ? Enum->GetNameStringByValue(Value) : FString();
		FString Snake;
		for (int32 Index = 0; Index < Pascal.Len(); ++Index)
		{
			const TCHAR Char = Pascal[Index];
			if (Index > 0 && FChar::IsUpper(Char)) Snake.AppendChar(TEXT('_'));
			Snake.AppendChar(FChar::ToLower(Char));
		}
		return Name(Snake);
	}
}

void UKBVERegistrySubsystem::Initialize(FSubsystemCollectionBase& Collection)
{
	Super::Initialize(Collection);

	const FString DefaultPath = FPaths::ProjectContentDir() / TEXT("Data") / (GetRegistryName() + TEXT(".binpb"));
	if (FPaths::FileExists(DefaultPath))
	{
		LoadFromFileAsync(DefaultPath);
	}
	else
	{
		UE_LOG(LogKBVERegistry, Log, TEXT("%s: no %s, so nothing is loaded until LoadFromFile"), *GetRegistryName(), *DefaultPath);
	}
}

void UKBVERegistrySubsystem::Deinitialize()
{
	++LoadsStarted;
	Loaded.Reset();
	Super::Deinitialize();
}

void UKBVERegistrySubsystem::LoadFromFileAsync(const FString& FilePath)
{
	const int32 Load = ++LoadsStarted;
	const FDecode Decode = GetDecode();
	UE::Tasks::Launch(UE_SOURCE_LOCATION, [WeakThis = TWeakObjectPtr<UKBVERegistrySubsystem>(this), Load, Decode, FilePath]()
	{
		TArray<uint8> Bytes;
		TSharedPtr<const FKBVERegistryTables> Tables;
		if (FFileHelper::LoadFileToArray(Bytes, *FilePath))
		{
			Tables = Decode(Bytes);
		}
		AsyncTask(ENamedThreads::GameThread, [WeakThis, Load, FilePath, Tables = MoveTemp(Tables)]()
		{
			UKBVERegistrySubsystem* This = WeakThis.Get();
			if (This && This->LoadsStarted == Load)
			{
				This->Finish(FilePath, Tables);
			}
		});
	});
}

bool UKBVERegistrySubsystem::LoadFromFile(const FString& FilePath)
{
	++LoadsStarted;
	TArray<uint8> Bytes;
	const bool bRead = FFileHelper::LoadFileToArray(Bytes, *FilePath);
	return Finish(FilePath, bRead ? GetDecode()(Bytes) : nullptr);
}

bool UKBVERegistrySubsystem::LoadFromBytes(TConstArrayView<uint8> Bytes)
{
	++LoadsStarted;
	return Finish(TEXT("memory"), GetDecode()(Bytes));
}

bool UKBVERegistrySubsystem::Finish(const FString& From, TSharedPtr<const FKBVERegistryTables> Tables)
{
	const bool bSucceeded = Tables.IsValid();
	if (bSucceeded)
	{
		Loaded = MoveTemp(Tables);
		UE_LOG(LogKBVERegistry, Log, TEXT("%s: loaded from %s, content %s"), *GetRegistryName(), *From, *Loaded->Meta.ContentVersion);
	}
	else
	{
		UE_LOG(LogKBVERegistry, Error, TEXT("%s: %s cannot be read as a registry"), *GetRegistryName(), *From);
	}
	OnLoaded.Broadcast(bSucceeded);
	return bSucceeded;
}
