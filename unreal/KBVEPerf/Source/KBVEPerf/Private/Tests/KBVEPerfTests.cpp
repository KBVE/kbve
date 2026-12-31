#if WITH_DEV_AUTOMATION_TESTS

#include "KBVEPerf.h"
#include "Misc/AutomationTest.h"

IMPLEMENT_SIMPLE_AUTOMATION_TEST(
	FKBVEPerfNameTest,
	"KBVE.Perf.Name",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::EngineFilter)

bool FKBVEPerfNameTest::RunTest(const FString& Parameters)
{
	const FKBVEPerfName Dotted(TEXT("Grass.AddChunk"));
	TestEqual("name", Dotted.Name, FName(TEXT("Grass.AddChunk")));
	TestEqual("category is the prefix", Dotted.Category, FName(TEXT("Grass")));

	const FKBVEPerfName Plain(TEXT("Frame"));
	TestEqual("no dot is its own category", Plain.Category, FName(TEXT("Frame")));
	return true;
}

#endif
