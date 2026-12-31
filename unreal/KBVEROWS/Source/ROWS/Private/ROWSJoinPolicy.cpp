#include "ROWSJoinPolicy.h"

TOptional<float> ROWSJoin::RetryDelay(int32 ResponseCode, const FString& RetryAfter)
{
	const FString Value = RetryAfter.TrimStartAndEnd();
	if (ResponseCode != 503 || Value.IsEmpty())
	{
		return {};
	}

	// Retry-After may also be a date, which gets the 5s that rows sends.
	const float Seconds = Value.IsNumeric() ? FCString::Atof(*Value) : 5.0f;
	return FMath::Clamp(Seconds, 1.0f, 30.0f);
}
