#if WITH_DEV_AUTOMATION_TESTS

#include "Misc/AutomationTest.h"
#include "UEDevOpsDedup.h"
#include "UEDevOpsRetryPolicy.h"
#include "UEDevOpsSettings.h"

IMPLEMENT_SIMPLE_AUTOMATION_TEST(
	FUEDevOpsTelemetryDedupTest,
	"KBVE.UEDevOps.Telemetry.Dedup",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::EngineFilter)

bool FUEDevOpsTelemetryDedupTest::RunTest(const FString& Parameters)
{
	auto MakeEvent = [](const TCHAR* Message)
	{
		FDevOpsTelemetryEvent Event;
		Event.Category = TEXT("error");
		Event.Message = Message;
		return Event;
	};

	TMap<uint64, FDevOpsDedupEntry> Map;
	TArray<FDevOpsTelemetryEvent> Out;

	UEDevOpsDedup::Add(Map, MakeEvent(TEXT("once")), 0.0, 30.0, Out);
	for (int32 Index = 0; Index < 3; ++Index)
	{
		UEDevOpsDedup::Add(Map, MakeEvent(TEXT("thrice")), 1.0, 30.0, Out);
	}
	TestEqual("held until drained", Out.Num(), 0);

	UEDevOpsDedup::Drain(Map, Out);
	TestEqual("each event leaves once", Out.Num(), 2);
	TestEqual("map emptied", Map.Num(), 0);
	for (const FDevOpsTelemetryEvent& Event : Out)
	{
		const FString Expected = Event.Message == TEXT("thrice") ? TEXT("3") : TEXT("");
		TestEqual("repeats are counted", Event.Metadata.FindRef(TEXT("occurrences")), Expected);
	}

	Out.Reset();
	UEDevOpsDedup::Add(Map, MakeEvent(TEXT("late")), 0.0, 30.0, Out);
	UEDevOpsDedup::Add(Map, MakeEvent(TEXT("late")), 31.0, 30.0, Out);
	TestEqual("expired window emits the old event", Out.Num(), 1);
	UEDevOpsDedup::Drain(Map, Out);
	TestEqual("the new event is emitted once", Out.Num(), 2);
	return true;
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(
	FUEDevOpsTelemetryRetryTest,
	"KBVE.UEDevOps.Telemetry.Retry",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::EngineFilter)

bool FUEDevOpsTelemetryRetryTest::RunTest(const FString& Parameters)
{
	int32 RetriesMade = 0;
	float TotalDelay = 0.0f;
	while (RetriesMade < 100 && UEDevOpsRetryPolicy::ShouldRetry(RetriesMade, 3))
	{
		TotalDelay += UEDevOpsRetryPolicy::DelaySeconds(2.0f, RetriesMade);
		++RetriesMade;
	}
	TestEqual("stops at the cap", RetriesMade, 3);
	TestEqual("delay doubles: 2 + 4 + 8", TotalDelay, 14.0f);
	TestFalse("zero means no retry", UEDevOpsRetryPolicy::ShouldRetry(0, 0));
	return true;
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(
	FUEDevOpsTelemetryCompressionDefaultTest,
	"KBVE.UEDevOps.Telemetry.CompressionDefault",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::EngineFilter)

bool FUEDevOpsTelemetryCompressionDefaultTest::RunTest(const FString& Parameters)
{
	TestFalse("compression is off", GetDefault<UUEDevOpsSettings>()->bCompressPayload);
	return true;
}

#endif
