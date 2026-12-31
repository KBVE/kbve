#if WITH_DEV_AUTOMATION_TESTS

#include "Misc/AutomationTest.h"
#include "UEDevOpsLogFilter.h"

IMPLEMENT_SIMPLE_AUTOMATION_TEST(
	FUEDevOpsLogFilterCategoryTest,
	"KBVE.UEDevOps.LogFilter.Category",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::EngineFilter)

bool FUEDevOpsLogFilterCategoryTest::RunTest(const FString& Parameters)
{
	const TArray<FName> None;
	const TArray<FName> Excluded = {FName(TEXT("LogOnline"))};

	TestFalse("LogHttp dropped", UEDevOpsLogFilter::ShouldCapture(FName(TEXT("LogHttp")), None));
	TestFalse("LogUEDevOps dropped", UEDevOpsLogFilter::ShouldCapture(FName(TEXT("LogUEDevOps")), None));
	TestFalse("configured category dropped", UEDevOpsLogFilter::ShouldCapture(FName(TEXT("LogOnline")), Excluded));
	TestTrue("other category kept", UEDevOpsLogFilter::ShouldCapture(FName(TEXT("LogTemp")), Excluded));
	return true;
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(
	FUEDevOpsLogFilterScrubTest,
	"KBVE.UEDevOps.LogFilter.Scrub",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::EngineFilter)

bool FUEDevOpsLogFilterScrubTest::RunTest(const FString& Parameters)
{
	using UEDevOpsLogFilter::Scrub;

	TestEqual("email", Scrub(TEXT("login failed for jane.doe+x@mail.example.com.")), FString(TEXT("login failed for <email>.")));
	TestEqual("not an email", Scrub(TEXT("ptr@0x1f")), FString(TEXT("ptr@0x1f")));
	TestEqual("mac home", Scrub(TEXT("open /Users/jane/Game/Saved/x.sav")), FString(TEXT("open /Users/<user>/Game/Saved/x.sav")));
	TestEqual("windows home", Scrub(TEXT("C:\\users\\Jane\\x")), FString(TEXT("C:\\users\\<user>\\x")));
	TestEqual("linux home", Scrub(TEXT("'/home/jane'")), FString(TEXT("'/home/<user>'")));
	TestEqual("ipv4", Scrub(TEXT("connect to 192.168.1.20:7777 failed")), FString(TEXT("connect to <ip>:7777 failed")));
	TestEqual("not an ip", Scrub(TEXT("v1.2.3.4.5 and 300.1.1.1")), FString(TEXT("v1.2.3.4.5 and 300.1.1.1")));
	TestEqual("capped", Scrub(FString::ChrN(UEDevOpsLogFilter::MaxMessageLength + 10, TEXT('a'))).Len(), UEDevOpsLogFilter::MaxMessageLength + 3);
	return true;
}

#endif
