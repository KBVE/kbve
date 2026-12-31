#pragma once

#include "CoreMinimal.h"

namespace ROWSJoin
{
	/** Longer than the 90s after which services/rows ends any request, and the 95s of its public route. */
	inline constexpr float TimeoutSeconds = 100.0f;

	inline constexpr int32 MaxRetries = 3;

	/** Seconds to wait before asking again, or unset when the answer is not "no server yet, try again". */
	TOptional<float> RetryDelay(int32 ResponseCode, const FString& RetryAfter);
}
