#if WITH_DEV_AUTOMATION_TESTS

#include "KBVEUnr.h"
#include "Misc/AutomationTest.h"

THIRD_PARTY_INCLUDES_START
#include "unr.h"
THIRD_PARTY_INCLUDES_END

IMPLEMENT_SIMPLE_AUTOMATION_TEST(
	FKBVEUnrProbeTest,
	"KBVE.Unr.Probe",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::EngineFilter)

bool FKBVEUnrProbeTest::RunTest(const FString& Parameters)
{
	TestEqual("the library's ABI is the header's", unr_abi_version(), static_cast<uint32>(UNR_ABI_VERSION));
	TestFalse("version is set", FKBVEUnr::Version().IsEmpty());
	TestEqual("add", FKBVEUnr::Add(2, 40), 42);
	TestEqual("the tokio runtime runs", FKBVEUnr::RuntimeProbe(10), static_cast<uint64>(45));
	return true;
}

#endif
