#include "KBVEPerf.h"
#include "KBVEPerfSubsystem.h"
#include "HAL/PlatformTime.h"
#include "Misc/ScopeRWLock.h"

#include <atomic>

namespace
{
	std::atomic<int32> GMasterEnabled{ 0 };
	std::atomic<bool> GAllCategories{ true };
	FCriticalSection GCategoryLock;
	TSet<FName> GCategories;
	FRWLock GStatsLock;
	TSharedPtr<FKBVEPerfStats, ESPMode::ThreadSafe> GStats;

	TSharedPtr<FKBVEPerfStats, ESPMode::ThreadSafe> CurrentStats()
	{
		FRWScopeLock Lock(GStatsLock, SLT_ReadOnly);
		return GStats;
	}

	FName CategoryOf(const FName Name)
	{
		const FString S = Name.ToString();
		int32 Dot = INDEX_NONE;
		if (S.FindChar(TEXT('.'), Dot) && Dot > 0)
		{
			return FName(*S.Left(Dot));
		}
		return Name;
	}
}

FKBVEPerfName::FKBVEPerfName(const TCHAR* InName)
	: Name(InName)
	, Category(CategoryOf(Name))
{
}

bool FKBVEPerf::IsEnabled()
{
	return GMasterEnabled.load(std::memory_order_relaxed) != 0;
}

bool FKBVEPerf::IsCategoryEnabled(FName Category)
{
	if (GAllCategories.load(std::memory_order_relaxed))
	{
		return true;
	}
	FScopeLock Lock(&GCategoryLock);
	return GCategories.Contains(Category);
}

void FKBVEPerf::SubmitScope(FName Name, FName Category, double Ms)
{
	if (const TSharedPtr<FKBVEPerfStats, ESPMode::ThreadSafe> Stats = CurrentStats())
	{
		Stats->SubmitScope(Name, Ms);
	}
}

void FKBVEPerf::SubmitCount(const FKBVEPerfName& Name, double Value)
{
	if (!IsEnabled() || !IsCategoryEnabled(Name.Category))
	{
		return;
	}
	if (const TSharedPtr<FKBVEPerfStats, ESPMode::ThreadSafe> Stats = CurrentStats())
	{
		Stats->SubmitCount(Name.Name, Value);
	}
}

void FKBVEPerf::SetStats(const TSharedPtr<FKBVEPerfStats, ESPMode::ThreadSafe>& InStats)
{
	FRWScopeLock Lock(GStatsLock, SLT_Write);
	GStats = InStats;
}

void FKBVEPerf::SetMasterEnabled(bool bEnabled)
{
	GMasterEnabled.store(bEnabled ? 1 : 0, std::memory_order_relaxed);
}

void FKBVEPerf::SetCategories(const TSet<FName>& InCategories, bool bAll)
{
	{
		FScopeLock Lock(&GCategoryLock);
		GCategories = InCategories;
	}
	GAllCategories.store(bAll, std::memory_order_relaxed);
}

#if KBVEPERF_ENABLED

FKBVEPerfScope::FKBVEPerfScope(const FKBVEPerfName& InName)
	: Name(InName)
{
	if (!FKBVEPerf::IsEnabled())
	{
		return;
	}
	if (!FKBVEPerf::IsCategoryEnabled(Name.Category))
	{
		return;
	}
	bActive = true;
	Start = FPlatformTime::Seconds();
}

FKBVEPerfScope::~FKBVEPerfScope()
{
	if (!bActive)
	{
		return;
	}
	const double Ms = (FPlatformTime::Seconds() - Start) * 1000.0;
	FKBVEPerf::SubmitScope(Name.Name, Name.Category, Ms);
}

#endif
