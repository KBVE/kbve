#include "ROWSInstanceSubsystem.h"
#include "ROWSSubsystem.h"
#include "ROWSJoinPolicy.h"
#include "Engine/GameInstance.h"
#include "Engine/World.h"
#include "Subsystems/SubsystemCollection.h"
#include "JsonObjectConverter.h"
#include "Serialization/JsonSerializer.h"

void UROWSInstanceSubsystem::Initialize(FSubsystemCollectionBase& Collection)
{
	Super::Initialize(Collection);
	Collection.InitializeDependency<UROWSSubsystem>();
	Core = GetGameInstance()->GetSubsystem<UROWSSubsystem>();
	WorldCleanupHandle = FWorldDelegates::OnWorldCleanup.AddUObject(this, &UROWSInstanceSubsystem::OnWorldCleanup);
}

void UROWSInstanceSubsystem::Deinitialize()
{
	StopPlayerCountHeartbeat();
	CancelJoin();
	FWorldDelegates::OnWorldCleanup.Remove(WorldCleanupHandle);
	Super::Deinitialize();
}

// ---------------------------------------------------------------------------
// Heartbeat
// ---------------------------------------------------------------------------

void UROWSInstanceSubsystem::StartPlayerCountHeartbeat(int32 ZoneInstanceID, float IntervalSeconds)
{
	StopPlayerCountHeartbeat();
	HeartbeatZoneInstanceID = ZoneInstanceID;
	HeartbeatTickerHandle = FTSTicker::GetCoreTicker().AddTicker(
		FTickerDelegate::CreateUObject(this, &UROWSInstanceSubsystem::HeartbeatTick), IntervalSeconds);
	UE_LOG(LogROWS, Log, TEXT("ROWS heartbeat started — zone %d every %.0fs"), ZoneInstanceID, IntervalSeconds);
}

void UROWSInstanceSubsystem::StopPlayerCountHeartbeat()
{
	if (HeartbeatTickerHandle.IsValid())
	{
		FTSTicker::GetCoreTicker().RemoveTicker(HeartbeatTickerHandle);
		HeartbeatTickerHandle.Reset();
	}
}

bool UROWSInstanceSubsystem::HeartbeatTick(float DeltaTime)
{
	UpdateNumberOfPlayers(HeartbeatZoneInstanceID, ReportedPlayerCount);
	return true;
}

// ---------------------------------------------------------------------------
// Instance API
// ---------------------------------------------------------------------------

void UROWSInstanceSubsystem::RegisterLauncher(const FString& ServerIP, int32 Port, int32 MaxInstances)
{
	FString LauncherGUID = FPlatformMisc::GetEnvironmentVariable(TEXT("HOSTNAME"));
	if (LauncherGUID.IsEmpty())
	{
		LauncherGUID = FGuid::NewGuid().ToString();
	}

	FString Body = FString::Printf(
		TEXT("{\"request\":{\"launcherGUID\":\"%s\",\"serverIP\":\"%s\",\"maxNumberOfInstances\":%d,\"internalServerIP\":\"%s\",\"startingInstancePort\":%d}}"),
		*LauncherGUID, *ServerIP, MaxInstances, *ServerIP, Port);

	UE_LOG(LogROWS, Log, TEXT("RegisterLauncher — IP: %s, Port: %d"), *ServerIP, Port);

	Core->PostRequest(Core->GetInstanceManagementPath(), TEXT("api/Instance/RegisterLauncher"), Body,
		FHttpRequestCompleteDelegate::CreateUObject(this, &UROWSInstanceSubsystem::OnRegisterLauncherResponse));
}

void UROWSInstanceSubsystem::GetZoneInstance(int32 ZoneInstanceID)
{
	TSharedPtr<FJsonObject> Json = MakeShareable(new FJsonObject);
	Json->SetNumberField(TEXT("zoneInstanceId"), ZoneInstanceID);

	FString Body;
	TSharedRef<TJsonWriter<>> Writer = TJsonWriterFactory<>::Create(&Body);
	FJsonSerializer::Serialize(Json.ToSharedRef(), Writer);

	FROWSRequestOptions Options;
	Options.MaxRetries = 2;
	Core->PostRequest(Core->GetInstanceManagementPath(), TEXT("api/Instance/GetZoneInstance"), Body,
		FHttpRequestCompleteDelegate::CreateUObject(this, &UROWSInstanceSubsystem::OnGetZoneInstanceResponse), Options);
}

void UROWSInstanceSubsystem::UpdateNumberOfPlayers(int32 ZoneInstanceID, int32 NumberOfPlayers)
{
	TSharedPtr<FJsonObject> Payload = MakeShareable(new FJsonObject);
	Payload->SetNumberField(TEXT("zoneInstanceId"), ZoneInstanceID);
	Payload->SetNumberField(TEXT("numberOfConnectedPlayers"), NumberOfPlayers);

	TSharedPtr<FJsonObject> Json = MakeShareable(new FJsonObject);
	Json->SetObjectField(TEXT("request"), Payload);

	FString Body;
	TSharedRef<TJsonWriter<>> Writer = TJsonWriterFactory<>::Create(&Body);
	FJsonSerializer::Serialize(Json.ToSharedRef(), Writer);

	FROWSRequestOptions Options;
	Options.TimeoutSeconds = 10.0f;
	Options.MaxRetries = 2;
	Core->PostRequest(Core->GetInstanceManagementPath(), TEXT("api/Instance/UpdateNumberOfPlayers"), Body,
		FHttpRequestCompleteDelegate::CreateUObject(this, &UROWSInstanceSubsystem::OnUpdateNumberOfPlayersResponse), Options);
}

void UROWSInstanceSubsystem::GetServerToConnectTo(const FString& CharacterName, const FString& ZoneName)
{
	if (bJoinPending && JoinCharacterName == CharacterName && JoinZoneName == ZoneName)
	{
		UE_LOG(LogROWS, Log, TEXT("GetServerToConnectTo: already asking for %s"), *ZoneName);
		return;
	}

	CancelJoin();
	bJoinPending = true;
	JoinRetries = 0;
	JoinCharacterName = CharacterName;
	JoinZoneName = ZoneName;
	JoinWorld = GetGameInstance()->GetWorld();
	SendJoin();
}

void UROWSInstanceSubsystem::CancelJoin()
{
	// The request itself runs on: rows would drop a half-made allocation with the connection.
	bJoinPending = false;
	++CurrentJoinId;
	FTSTicker::RemoveTicker(JoinRetryHandle);
	JoinRetryHandle.Reset();
}

void UROWSInstanceSubsystem::OnWorldCleanup(UWorld* World, bool bSessionEnded, bool bCleanupResources)
{
	if (bJoinPending && World && JoinWorld == World)
	{
		CancelJoin();
	}
}

void UROWSInstanceSubsystem::SendJoin()
{
	TSharedPtr<FJsonObject> Json = MakeShareable(new FJsonObject);
	Json->SetStringField(TEXT("characterName"), JoinCharacterName);
	Json->SetStringField(TEXT("zoneName"), JoinZoneName);
	Json->SetNumberField(TEXT("playerGroupType"), 0);

	FString Body;
	TSharedRef<TJsonWriter<>> Writer = TJsonWriterFactory<>::Create(&Body);
	FJsonSerializer::Serialize(Json.ToSharedRef(), Writer);

	FROWSRequestOptions Options;
	Options.TimeoutSeconds = ROWSJoin::TimeoutSeconds;
	Core->PostRequest(Core->GetAPIPath(), TEXT("api/Users/GetServerToConnectTo"), Body,
		FHttpRequestCompleteDelegate::CreateUObject(this, &UROWSInstanceSubsystem::OnGetServerToConnectToResponse, CurrentJoinId), Options);
}

// ---------------------------------------------------------------------------
// Response Handlers
// ---------------------------------------------------------------------------

void UROWSInstanceSubsystem::OnRegisterLauncherResponse(FHttpRequestPtr Request, FHttpResponsePtr Response, bool bWasSuccessful)
{
	FString ErrorMsg;
	TSharedPtr<FJsonObject> Json;

	if (!Core->ParseJsonResponse(Request, Response, bWasSuccessful, TEXT("RegisterLauncher"), ErrorMsg, Json))
	{
		OnRegisterLauncherError.Broadcast(ErrorMsg);
		return;
	}

	UE_LOG(LogROWS, Log, TEXT("RegisterLauncher response: %s"), *Response->GetContentAsString());
	OnRegisterLauncherSuccess.Broadcast(Response->GetContentAsString());
}

void UROWSInstanceSubsystem::OnGetZoneInstanceResponse(FHttpRequestPtr Request, FHttpResponsePtr Response, bool bWasSuccessful)
{
	FString ErrorMsg;
	TSharedPtr<FJsonObject> Json;

	if (!Core->ParseJsonResponse(Request, Response, bWasSuccessful, TEXT("GetZoneInstance"), ErrorMsg, Json))
	{
		OnGetZoneInstanceError.Broadcast(ErrorMsg);
		return;
	}

	FROWSZoneInstance Zone;
	if (!Core->JsonObjectToStruct(Json, Zone))
	{
		OnGetZoneInstanceError.Broadcast(TEXT("Failed to deserialize zone instance"));
		return;
	}

	UE_LOG(LogROWS, Log, TEXT("GetZoneInstance: %s (%s:%d)"), *Zone.ZoneName, *Zone.ServerIP, Zone.Port);
	OnGetZoneInstanceSuccess.Broadcast(Zone);
}

void UROWSInstanceSubsystem::OnUpdateNumberOfPlayersResponse(FHttpRequestPtr Request, FHttpResponsePtr Response, bool bWasSuccessful)
{
	FString ErrorMsg;
	TSharedPtr<FJsonObject> Json;

	if (!Core->ParseJsonResponse(Request, Response, bWasSuccessful, TEXT("UpdateNumberOfPlayers"), ErrorMsg, Json))
	{
		OnUpdateServerStatusError.Broadcast(ErrorMsg);
		return;
	}

	FROWSServerStatus Status;
	Status.Success = true;
	OnUpdateServerStatusSuccess.Broadcast(Status);
}

void UROWSInstanceSubsystem::OnGetServerToConnectToResponse(FHttpRequestPtr Request, FHttpResponsePtr Response, bool bWasSuccessful, int32 JoinId)
{
	if (!bJoinPending || JoinId != CurrentJoinId)
	{
		return;
	}

	TOptional<float> RetryDelay;
	if (bWasSuccessful && Response.IsValid())
	{
		RetryDelay = ROWSJoin::RetryDelay(Response->GetResponseCode(), Response->GetHeader(TEXT("Retry-After")));
	}
	if (RetryDelay.IsSet() && JoinRetries < ROWSJoin::MaxRetries)
	{
		++JoinRetries;
		// Spread out, because a freeze turns every player away at once.
		const float Delay = RetryDelay.GetValue() + FMath::FRandRange(0.0f, 1.0f);
		UE_LOG(LogROWS, Warning, TEXT("GetServerToConnectTo: no server yet, retry %d/%d in %.1fs"),
			JoinRetries, ROWSJoin::MaxRetries, Delay);
		JoinRetryHandle = FTSTicker::GetCoreTicker().AddTicker(FTickerDelegate::CreateWeakLambda(this, [this](float) -> bool
		{
			JoinRetryHandle.Reset();
			SendJoin();
			return false;
		}), Delay);
		OnJoinWaiting.Broadcast(Response->GetContentAsString(), Delay);
		return;
	}

	FString ErrorMsg;
	TSharedPtr<FJsonObject> Json;

	if (!Core->ParseJsonResponse(Request, Response, bWasSuccessful, TEXT("GetServerToConnectTo"), ErrorMsg, Json))
	{
		FailJoin(ErrorMsg, RetryDelay.IsSet());
		return;
	}

	bJoinPending = false;
	FROWSZoneInstance Zone;
	Zone.ServerIP = Json->GetStringField(TEXT("serverip"));
	Zone.Port = Json->GetIntegerField(TEXT("port"));

	UE_LOG(LogROWS, Log, TEXT("GetServerToConnectTo: %s:%d"), *Zone.ServerIP, Zone.Port);
	OnGetZoneInstanceSuccess.Broadcast(Zone);
}

void UROWSInstanceSubsystem::FailJoin(const FString& ErrorMessage, bool bNoServerYet)
{
	bJoinPending = false;
	OnJoinError.Broadcast(ErrorMessage, bNoServerYet);
	OnGetZoneInstanceError.Broadcast(ErrorMessage);
}
