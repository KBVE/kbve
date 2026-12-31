#pragma once

#include "CoreMinimal.h"

namespace UEDevOpsRetryPolicy
{
	inline bool ShouldRetry(int32 RetriesMade, int32 MaxRetries)
	{
		return RetriesMade < MaxRetries;
	}

	inline float DelaySeconds(float BaseSeconds, int32 RetriesMade)
	{
		return BaseSeconds * FMath::Pow(2.0f, static_cast<float>(RetriesMade));
	}
}
