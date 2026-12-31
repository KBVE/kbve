#pragma once

#include "CoreMinimal.h"

/** A crash recorded to disk by the crashing process and sent by the next launch. */
namespace UEDevOpsCrashMarker
{
	FString DefaultPath();

	/** File write only, no HTTP: this runs on whichever thread is crashing. */
	bool Write(const FString& Path, const FString& SessionId, const FString& Timestamp);

	/** Reads and deletes the marker; false if there was none or it was unreadable. */
	bool Take(const FString& Path, FString& OutSessionId, FString& OutTimestamp);
}
