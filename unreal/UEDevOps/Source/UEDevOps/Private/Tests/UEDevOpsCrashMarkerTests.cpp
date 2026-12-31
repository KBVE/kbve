#if WITH_DEV_AUTOMATION_TESTS

#include "Misc/AutomationTest.h"
#include "Misc/Paths.h"
#include "UEDevOpsCrashMarker.h"

IMPLEMENT_SIMPLE_AUTOMATION_TEST(
	FUEDevOpsCrashMarkerRoundTripTest,
	"KBVE.UEDevOps.CrashMarker.RoundTrip",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::EngineFilter)

bool FUEDevOpsCrashMarkerRoundTripTest::RunTest(const FString& Parameters)
{
	const FString Path = FPaths::Combine(FPaths::AutomationTransientDir(), TEXT("UEDevOps"), TEXT("PendingCrash.txt"));
	const FString SessionId = TEXT("0f8fad5b-d9cb-469f-a165-70867728950e");
	const FString Timestamp = TEXT("2026-12-01T10:00:00.000Z");

	TestTrue("marker written", UEDevOpsCrashMarker::Write(Path, SessionId, Timestamp));

	FString ReadSessionId;
	FString ReadTimestamp;
	TestTrue("marker read back", UEDevOpsCrashMarker::Take(Path, ReadSessionId, ReadTimestamp));
	TestEqual("session id survives", ReadSessionId, SessionId);
	TestEqual("timestamp survives", ReadTimestamp, Timestamp);
	TestFalse("marker deleted after take", FPaths::FileExists(Path));
	TestFalse("second take finds nothing", UEDevOpsCrashMarker::Take(Path, ReadSessionId, ReadTimestamp));
	return true;
}

#endif
