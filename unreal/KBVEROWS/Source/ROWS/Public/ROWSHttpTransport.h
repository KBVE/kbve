#pragma once

#include "CoreMinimal.h"
#include "ROWSTransport.h"
#include "Containers/Ticker.h"

/**
 * REST-over-HTTP transport. Applies a per-request timeout and retries transient
 * failures (network error, HTTP 0/429/5xx) with exponential backoff + jitter, up
 * to FROWSRequestOptions::MaxRetries. Non-transient responses (4xx) are delivered
 * to the caller immediately without retry.
 */
class FROWSHttpTransport : public IROWSTransport
{
public:
	virtual ~FROWSHttpTransport() override;

	virtual void Send(
		const FString& BasePath,
		const FString& Endpoint,
		const FString& PostContent,
		const FROWSRequestContext& Context,
		const FROWSRequestOptions& Options,
		const FHttpRequestCompleteDelegate& Callback) override;

private:
	void SendAttempt(
		const FString& BasePath,
		const FString& Endpoint,
		const FString& PostContent,
		const FROWSRequestContext& Context,
		const FROWSRequestOptions& Options,
		const FHttpRequestCompleteDelegate& Callback,
		int32 Attempt);

	static bool IsTransient(bool bWasSuccessful, int32 ResponseCode);
	static float BackoffSeconds(int32 Attempt);

	/** Expires with the transport, so a late reply or retry never touches it. */
	TSharedRef<int32, ESPMode::ThreadSafe> Alive = MakeShared<int32, ESPMode::ThreadSafe>(0);
	TMap<int32, FTSTicker::FDelegateHandle> PendingRetries;
	int32 NextRetryId = 0;
};
