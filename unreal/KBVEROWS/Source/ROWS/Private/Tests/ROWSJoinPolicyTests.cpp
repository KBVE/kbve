#include "ROWSJoinPolicy.h"

#if WITH_DEV_AUTOMATION_TESTS

#include "Misc/AutomationTest.h"

IMPLEMENT_SIMPLE_AUTOMATION_TEST(FROWSJoinRetryDelayTest, "KBVE.ROWS.Join.RetryDelay",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::ClientContext | EAutomationTestFlags::EngineFilter)

bool FROWSJoinRetryDelayTest::RunTest(const FString& Parameters)
{
	TestEqual(TEXT("the header's seconds"), ROWSJoin::RetryDelay(503, TEXT("5")).Get(-1.0f), 5.0f);
	TestEqual(TEXT("at least a second"), ROWSJoin::RetryDelay(503, TEXT("0")).Get(-1.0f), 1.0f);
	TestEqual(TEXT("at most half a minute"), ROWSJoin::RetryDelay(503, TEXT("3600")).Get(-1.0f), 30.0f);
	TestEqual(TEXT("a date"), ROWSJoin::RetryDelay(503, TEXT("Wed, 21 Oct 2026 07:28:00 GMT")).Get(-1.0f), 5.0f);

	TestFalse(TEXT("a 503 without the header is a failure"), ROWSJoin::RetryDelay(503, TEXT("")).IsSet());
	TestFalse(TEXT("a dropped connection is a failure"), ROWSJoin::RetryDelay(0, TEXT("")).IsSet());
	for (const int32 Code : {200, 401, 403, 404, 429, 500, 504})
	{
		TestFalse(FString::Printf(TEXT("%d is not asked again"), Code), ROWSJoin::RetryDelay(Code, TEXT("5")).IsSet());
	}
	return true;
}

#endif
