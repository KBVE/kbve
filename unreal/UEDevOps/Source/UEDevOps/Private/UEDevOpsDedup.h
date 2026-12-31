#pragma once

#include "CoreMinimal.h"
#include "KBVEXXHash.h"
#include "UEDevOpsTelemetrySubsystem.h"

namespace UEDevOpsDedup
{
	inline void Emit(FDevOpsDedupEntry& Entry, TArray<FDevOpsTelemetryEvent>& Out)
	{
		if (Entry.Count > 1)
		{
			Entry.Event.Metadata.Add(TEXT("occurrences"), FString::FromInt(Entry.Count));
		}
		Out.Add(MoveTemp(Entry.Event));
	}

	/** The map owns an event until it is emitted to Out, so it is sent once. */
	inline void Add(
		TMap<uint64, FDevOpsDedupEntry>& Map,
		FDevOpsTelemetryEvent&& Event,
		double Now,
		double WindowSeconds,
		TArray<FDevOpsTelemetryEvent>& Out)
	{
		const FString Key = Event.Category + TEXT("|") + Event.Message + TEXT("|") + Event.Severity;
		const auto KeyUtf8 = StringCast<UTF8CHAR>(*Key);
		const uint64 Hash = XXH64(KeyUtf8.Get(), KeyUtf8.Length(), 0);

		if (FDevOpsDedupEntry* Existing = Map.Find(Hash))
		{
			if ((Now - Existing->FirstSeenTime) < WindowSeconds)
			{
				Existing->Count++;
				return;
			}
			Emit(*Existing, Out);
		}

		FDevOpsDedupEntry Entry;
		Entry.Event = MoveTemp(Event);
		Entry.Count = 1;
		Entry.FirstSeenTime = Now;
		Map.Add(Hash, MoveTemp(Entry));
	}

	inline void Drain(TMap<uint64, FDevOpsDedupEntry>& Map, TArray<FDevOpsTelemetryEvent>& Out)
	{
		for (auto& Pair : Map)
		{
			Emit(Pair.Value, Out);
		}
		Map.Reset();
	}
}
