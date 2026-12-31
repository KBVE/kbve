#include "KBVEAgonesBridgeSubsystem.h"
#include "AgonesSubsystem.h"
#include "ROWSInstanceSubsystem.h"
#include "Engine/GameInstance.h"
#include "Dom/JsonObject.h"
#include "Serialization/JsonReader.h"
#include "Serialization/JsonSerializer.h"

DEFINE_LOG_CATEGORY_STATIC(LogKBVEAgones, Log, All);

bool UKBVEAgonesBridgeSubsystem::ShouldCreateSubsystem(UObject* Outer) const
{
	return IsRunningDedicatedServer();
}

void UKBVEAgonesBridgeSubsystem::Initialize(FSubsystemCollectionBase& Collection)
{
	Super::Initialize(Collection);

	Collection.InitializeDependency(UAgonesSubsystem::StaticClass());
	Collection.InitializeDependency(UROWSInstanceSubsystem::StaticClass());

	UGameInstance* GI = GetGameInstance();
	if (!GI)
	{
		UE_LOG(LogKBVEAgones, Warning, TEXT("No GameInstance; bridge inactive"));
		return;
	}

	Agones = GI->GetSubsystem<UAgonesSubsystem>();
	RowsInstance = GI->GetSubsystem<UROWSInstanceSubsystem>();
	if (!Agones || !RowsInstance)
	{
		UE_LOG(LogKBVEAgones, Warning, TEXT("Agones or ROWS instance subsystem unavailable; bridge inactive"));
		return;
	}

	RowsInstance->OnRegisterLauncherSuccess.AddDynamic(this, &UKBVEAgonesBridgeSubsystem::HandleRegisterSuccess);
	RowsInstance->OnRegisterLauncherError.AddDynamic(this, &UKBVEAgonesBridgeSubsystem::HandleRegisterError);
	Agones->ConnectedDelegate.AddDynamic(this, &UKBVEAgonesBridgeSubsystem::HandleGameServer);

	UE_LOG(LogKBVEAgones, Log, TEXT("KBVE Agones bridge active; awaiting Agones connect"));
}

void UKBVEAgonesBridgeSubsystem::Deinitialize()
{
	CancelRetry();

	if (RowsInstance)
	{
		RowsInstance->OnRegisterLauncherSuccess.RemoveDynamic(this, &UKBVEAgonesBridgeSubsystem::HandleRegisterSuccess);
		RowsInstance->OnRegisterLauncherError.RemoveDynamic(this, &UKBVEAgonesBridgeSubsystem::HandleRegisterError);
	}
	if (Agones)
	{
		Agones->ConnectedDelegate.RemoveDynamic(this, &UKBVEAgonesBridgeSubsystem::HandleGameServer);
	}

	Super::Deinitialize();
}

void UKBVEAgonesBridgeSubsystem::HandleGameServer(const FGameServerResponse& Response)
{
	const FString Address = Response.Status.Address;
	const TArray<FPort>& Ports = Response.Status.Ports;

	int32 Port = 0;
	if (GamePortName.IsEmpty())
	{
		if (Ports.Num() == 1)
		{
			Port = Ports[0].Port;
		}
		else if (Ports.Num() > 1)
		{
			UE_LOG(LogKBVEAgones, Error, TEXT("GameServer exposes %d ports and GamePortName is unset; ROWS registration skipped"), Ports.Num());
			return;
		}
	}
	else
	{
		for (const FPort& Candidate : Ports)
		{
			if (Candidate.Name == GamePortName)
			{
				Port = Candidate.Port;
				break;
			}
		}
	}

	if (Address.IsEmpty() || Port == 0)
	{
		UE_LOG(LogKBVEAgones, Error, TEXT("GameServer identity missing address or port '%s' (addr='%s' port=%d); ROWS registration skipped"),
			*GamePortName, *Address, Port);
		return;
	}

	RegisteredAddress = Address;
	RegisteredPort = Port;
	RegisterAttempt = 0;
	WorldServerId = 0;
	UE_LOG(LogKBVEAgones, Log, TEXT("Registering with ROWS as %s:%d (gameserver %s)"), *Address, Port, *Response.ObjectMeta.Name);
	SendRegister();
}

void UKBVEAgonesBridgeSubsystem::CancelRetry()
{
	FTSTicker::RemoveTicker(RetryHandle);
	RetryHandle.Reset();
}

void UKBVEAgonesBridgeSubsystem::SendRegister()
{
	CancelRetry();
	if (RowsInstance)
	{
		RowsInstance->RegisterLauncher(RegisteredAddress, RegisteredPort, MaxInstances);
	}
}

void UKBVEAgonesBridgeSubsystem::HandleRegisterSuccess(const FString& ResponseBody)
{
	TSharedPtr<FJsonObject> Json;
	const TSharedRef<TJsonReader<>> Reader = TJsonReaderFactory<>::Create(ResponseBody);
	int32 Id = 0;
	if (!FJsonSerializer::Deserialize(Reader, Json) || !Json.IsValid() || !Json->TryGetNumberField(TEXT("worldServerId"), Id) || Id <= 0)
	{
		HandleRegisterError(TEXT("RegisterLauncher answered without a worldServerId"));
		return;
	}

	CancelRetry();
	WorldServerId = Id;
	RegisterAttempt = 0;
	UE_LOG(LogKBVEAgones, Log, TEXT("ROWS RegisterLauncher succeeded — worldServerId %d"), WorldServerId);
}

void UKBVEAgonesBridgeSubsystem::HandleRegisterError(const FString& ErrorMessage)
{
	if (RegisteredAddress.IsEmpty() || WorldServerId > 0 || RetryHandle.IsValid())
	{
		return;
	}

	const float Delay = FMath::Min(60.0f, 2.0f * FMath::Pow(2.0f, static_cast<float>(FMath::Min(RegisterAttempt, 5))))
		+ FMath::FRandRange(0.0f, 1.0f);
	++RegisterAttempt;
	UE_LOG(LogKBVEAgones, Warning, TEXT("ROWS RegisterLauncher failed: %s — retry %d in %.1fs"), *ErrorMessage, RegisterAttempt, Delay);

	TWeakObjectPtr<UKBVEAgonesBridgeSubsystem> WeakThis(this);
	RetryHandle = FTSTicker::GetCoreTicker().AddTicker(FTickerDelegate::CreateLambda([WeakThis](float) -> bool
	{
		if (UKBVEAgonesBridgeSubsystem* Self = WeakThis.Get())
		{
			Self->SendRegister();
		}
		return false;
	}), Delay);
}
