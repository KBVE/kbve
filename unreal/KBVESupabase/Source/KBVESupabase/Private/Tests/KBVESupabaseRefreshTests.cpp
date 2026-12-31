#if WITH_DEV_AUTOMATION_TESTS

#include "Misc/AutomationTest.h"
#include "KBVESupabaseRefreshGate.h"

IMPLEMENT_SIMPLE_AUTOMATION_TEST(
	FKBVESupabaseRefreshGateTest,
	"KBVE.Supabase.Refresh.SingleFlight",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::EngineFilter)

bool FKBVESupabaseRefreshGateTest::RunTest(const FString& Parameters)
{
	FKBVESupabaseRefreshGate Gate;
	int32 Answered = 0;
	int32 Failed = 0;
	auto Waiter = [&Answered, &Failed](bool bRefreshed)
	{
		++Answered;
		Failed += bRefreshed ? 0 : 1;
	};

	const uint32 First = Gate.Begin(TEXT("rt1"), nullptr);
	TestTrue("the first caller sends", First != 0);
	TestTrue("a second caller joins", Gate.Begin(TEXT("rt1"), Waiter) == 0);
	TestTrue("a third caller joins", Gate.Begin(TEXT("rt1"), Waiter) == 0);
	TestTrue("the refresh is out", Gate.IsCurrent(First));

	for (const FKBVESupabaseRefreshGate::FWaiter& Each : Gate.Finish())
	{
		Each(true);
	}
	TestEqual("both waiters are answered", Answered, 2);
	TestEqual("neither failed", Failed, 0);
	TestFalse("a finished refresh's late answer is ignored", Gate.IsCurrent(First));

	const uint32 Second = Gate.Begin(TEXT("rt2"), Waiter);
	TestTrue("the next refresh sends", Second != 0 && Second != First);

	const uint32 Third = Gate.Begin(TEXT("RT2"), nullptr);
	TestTrue("a token differing only in case is another token", Third != 0);
	TestEqual("the superseded waiter is answered", Answered, 3);
	TestEqual("and told it failed", Failed, 1);
	TestFalse("the superseded answer is ignored", Gate.IsCurrent(Second));
	TestTrue("the new one stands", Gate.IsCurrent(Third));
	return true;
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(
	FKBVESupabaseRefreshFailureTest,
	"KBVE.Supabase.Refresh.Failure",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::EngineFilter)

bool FKBVESupabaseRefreshFailureTest::RunTest(const FString& Parameters)
{
	for (const int32 Code : { 400, 401 })
	{
		TestTrue(FString::Printf(TEXT("%d ends the session"), Code),
			KBVESupabaseRefreshFailure(Code) == EKBVESupabaseRefreshFailure::Rejected);
	}
	for (const int32 Code : { 0, 429, 500, 502, 503 })
	{
		TestTrue(FString::Printf(TEXT("%d is retried"), Code),
			KBVESupabaseRefreshFailure(Code) == EKBVESupabaseRefreshFailure::Transient);
	}
	for (const int32 Code : { 200, 403, 404, 422 })
	{
		TestTrue(FString::Printf(TEXT("%d keeps the session"), Code),
			KBVESupabaseRefreshFailure(Code) == EKBVESupabaseRefreshFailure::Other);
	}
	return true;
}

#endif
