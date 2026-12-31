#pragma once

#include "CoreMinimal.h"
#include "ProfilingDebugging/CpuProfilerTrace.h"

#ifndef KBVEPERF_ENABLED
#define KBVEPERF_ENABLED 1
#endif

struct FKBVEPerfStats;

/** A scope or counter name with its category, made once per call site. */
struct KBVEPERF_API FKBVEPerfName
{
	FName Name;
	FName Category;

	explicit FKBVEPerfName(const TCHAR* InName);
};

class KBVEPERF_API FKBVEPerf
{
public:
	static bool IsEnabled();
	static bool IsCategoryEnabled(FName Category);

	static void SubmitScope(FName Name, FName Category, double Ms);
	static void SubmitCount(const FKBVEPerfName& Name, double Value);

	static void SetStats(const TSharedPtr<FKBVEPerfStats, ESPMode::ThreadSafe>& InStats);

	static void SetMasterEnabled(bool bEnabled);
	static void SetCategories(const TSet<FName>& InCategories, bool bAll);
};

#if KBVEPERF_ENABLED

struct KBVEPERF_API FKBVEPerfScope
{
	const FKBVEPerfName& Name;
	double Start = 0.0;
	bool bActive = false;

	/** InName must outlive the scope. */
	explicit FKBVEPerfScope(const FKBVEPerfName& InName);
	~FKBVEPerfScope();
};

#define KBVEPERF_JOIN2(a, b) a##b
#define KBVEPERF_JOIN(a, b) KBVEPERF_JOIN2(a, b)
#define KBVEPERF_SCOPE(NameLit) \
	TRACE_CPUPROFILER_EVENT_SCOPE_STR(NameLit); \
	static const FKBVEPerfName KBVEPERF_JOIN(_kbveperf_name_, __LINE__)(TEXT(NameLit)); \
	FKBVEPerfScope KBVEPERF_JOIN(_kbveperf_scope_, __LINE__)(KBVEPERF_JOIN(_kbveperf_name_, __LINE__))
#define KBVEPERF_COUNT(NameLit, Value) \
	do \
	{ \
		if (FKBVEPerf::IsEnabled()) \
		{ \
			static const FKBVEPerfName _kbveperf_count_name(TEXT(NameLit)); \
			FKBVEPerf::SubmitCount(_kbveperf_count_name, static_cast<double>(Value)); \
		} \
	} while (false)

#else

#define KBVEPERF_SCOPE(NameLit)
#define KBVEPERF_COUNT(NameLit, Value)

#endif
