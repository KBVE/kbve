#pragma once

#include "CoreMinimal.h"
#include "Subsystems/GameInstanceSubsystem.h"
#include "Interfaces/IHttpRequest.h"
#include "Interfaces/IHttpResponse.h"
#include "ROWSTypes.h"
#include "ROWSTransport.h"
#include "JsonObjectConverter.h"
#include "ROWSSubsystem.generated.h"

ROWS_API DECLARE_LOG_CATEGORY_EXTERN(LogROWS, Log, All);

/**
 * UROWSSubsystem
 *
 * Core GameInstance subsystem — owns all ROWS backend configuration, HTTP
 * plumbing, and session state. Domain subsystems (Auth, Instance, Character)
 * delegate HTTP calls here rather than managing their own connections.
 *
 * Reads config from DefaultGame.ini (OWS* keys) with env var overrides
 * for Kubernetes deployments. This is the single source of truth for
 * backend connectivity — mirrors what was spread across OWSLoginWidget,
 * OWSAPISubsystem, OWSGameInstance, and RIGameMode.
 */
UCLASS()
class ROWS_API UROWSSubsystem : public UGameInstanceSubsystem
{
	GENERATED_BODY()

public:
	virtual void Initialize(FSubsystemCollectionBase& Collection) override;
	virtual void Deinitialize() override;

	// --- Session State ---

	UFUNCTION(BlueprintCallable, BlueprintPure, Category = "ROWS|Session")
	FString GetUserSessionGUID() const { return UserSessionGUID; }

	UFUNCTION(BlueprintCallable, Category = "ROWS|Session")
	void SetUserSessionGUID(const FString& InGUID) { UserSessionGUID = InGUID; }

	UFUNCTION(BlueprintCallable, Category = "ROWS|Session")
	void ClearSession() { UserSessionGUID.Empty(); }

	UFUNCTION(BlueprintCallable, BlueprintPure, Category = "ROWS|Session")
	bool IsLoggedIn() const { return !UserSessionGUID.IsEmpty() || !SupabaseAccessToken.IsEmpty(); }

	UFUNCTION(BlueprintCallable, BlueprintPure, Category = "ROWS|Session")
	FString GetSupabaseAccessToken() const { return SupabaseAccessToken; }

	UFUNCTION(BlueprintCallable, Category = "ROWS|Session")
	void SetSupabaseAccessToken(const FString& InToken) { SupabaseAccessToken = InToken; }

	UFUNCTION(BlueprintCallable, BlueprintPure, Category = "ROWS|Session")
	FString GetSupabaseUserId() const { return SupabaseUserId; }

	UFUNCTION(BlueprintCallable, Category = "ROWS|Session")
	void SetSupabaseUserId(const FString& InId) { SupabaseUserId = InId; }

	// --- Config Accessors ---

	UFUNCTION(BlueprintCallable, BlueprintPure, Category = "ROWS|Config")
	FString GetAPIPath() const { return APIPath; }

	UFUNCTION(BlueprintCallable, BlueprintPure, Category = "ROWS|Config")
	FString GetInstanceManagementPath() const { return InstanceManagementPath; }

	UFUNCTION(BlueprintCallable, BlueprintPure, Category = "ROWS|Config")
	FString GetCharacterPersistencePath() const { return CharacterPersistencePath; }

	UFUNCTION(BlueprintCallable, BlueprintPure, Category = "ROWS|Config")
	FString GetGlobalDataPath() const { return GlobalDataPath; }

	UFUNCTION(BlueprintCallable, BlueprintPure, Category = "ROWS|Config")
	FString GetCustomerKey() const { return CustomerKey; }

	// --- Service Key (dedicated server only) ---

	/// True when a server-to-server service key is loaded. Only populated on a dedicated server
	/// build from the OWS_SERVICE_KEY env var; never read into a client build. The plaintext key is
	/// intentionally not exposed via Blueprint to keep it off the client/log surface.
	bool HasServiceKey() const { return !ServiceKey.IsEmpty(); }

	// --- HTTP Helpers (used by domain subsystems) ---

	void PostRequest(
		const FString& BasePath,
		const FString& Endpoint,
		const FString& PostContent,
		const FHttpRequestCompleteDelegate& Callback,
		const FROWSRequestOptions& Options = FROWSRequestOptions()
	);

	bool ParseJsonResponse(
		FHttpRequestPtr Request,
		FHttpResponsePtr Response,
		bool bWasSuccessful,
		const FString& CallerName,
		FString& OutErrorMsg,
		TSharedPtr<FJsonObject>& OutJsonObject
	);

	bool ParseJsonArrayResponse(
		FHttpResponsePtr Response,
		bool bWasSuccessful,
		const FString& CallerName,
		FString& OutErrorMsg,
		TArray<TSharedPtr<FJsonValue>>& OutJsonArray
	);

	template<typename T>
	bool JsonObjectToStruct(const TSharedPtr<FJsonObject>& JsonObject, T& OutStruct)
	{
		return FJsonObjectConverter::JsonObjectToUStruct(JsonObject.ToSharedRef(), &OutStruct);
	}

protected:
	bool CheckHttpResponse(FHttpResponsePtr Response, bool bWasSuccessful, const FString& CallerName, FString& OutErrorMsg) const;

	/// Snapshots the current auth/identity headers for a single request.
	FROWSRequestContext BuildRequestContext() const;

	// Config — loaded once at init
	FString CustomerKey;
	FString APIPath;
	FString InstanceManagementPath;
	FString CharacterPersistencePath;
	FString GlobalDataPath;
	FString ServiceKey;

	// Session
	FString UserSessionGUID;
	FString SupabaseAccessToken;
	FString SupabaseUserId;

	// Transport (HTTP today; gRPC slots in behind IROWSTransport)
	EROWSTransport TransportMode = EROWSTransport::Http;
	TUniquePtr<IROWSTransport> Transport;
};
