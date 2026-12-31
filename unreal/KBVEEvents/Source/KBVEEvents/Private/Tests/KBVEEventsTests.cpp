#if WITH_DEV_AUTOMATION_TESTS

#include "KBVEEvents.h"
#include "Misc/AutomationTest.h"
#include "UObject/Package.h"

IMPLEMENT_SIMPLE_AUTOMATION_TEST(
	FKBVEEventsUnsubscribeTest,
	"KBVE.Events.Unsubscribe",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::EngineFilter)

bool FKBVEEventsUnsubscribeTest::RunTest(const FString& Parameters)
{
	TKBVEChannel<int32> Channel;
	FKBVEEventHandle Second;
	int32 FirstCalls = 0;
	int32 SecondCalls = 0;

	Channel.Subscribe([&](const int32&)
	{
		++FirstCalls;
		Channel.Unsubscribe(Second);
	});
	Second = Channel.Subscribe([&](const int32&) { ++SecondCalls; });

	Channel.Publish(1);
	TestEqual("the first subscriber is called", FirstCalls, 1);
	TestEqual("one unsubscribed during the same publish is not", SecondCalls, 0);
	TestEqual("and it is gone", Channel.NumSubscribers(), 1);
	return true;
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(
	FKBVEEventsSelfUnsubscribeTest,
	"KBVE.Events.SelfUnsubscribe",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::EngineFilter)

bool FKBVEEventsSelfUnsubscribeTest::RunTest(const FString& Parameters)
{
	TKBVEChannel<int32> Channel;
	FKBVEEventHandle Handle;
	int32 Last = 0;

	Handle = Channel.Subscribe([&Channel, &Handle, &Last](const int32& Value)
	{
		Channel.Unsubscribe(Handle);
		Last = Value;
	});

	Channel.Publish(7);
	Channel.Publish(8);
	TestEqual("a callback outlives its own unsubscribe and runs once", Last, 7);
	return true;
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(
	FKBVEEventsOwnerTest,
	"KBVE.Events.DeadOwner",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::EngineFilter)

bool FKBVEEventsOwnerTest::RunTest(const FString& Parameters)
{
	TKBVEChannel<int32> Channel;
	UPackage* Owner = NewObject<UPackage>(nullptr, NAME_None, RF_Transient);
	int32 Calls = 0;
	Channel.Subscribe(Owner, [&Calls](const int32&) { ++Calls; });

	Channel.Publish(1);
	Owner->MarkAsGarbage();
	Channel.Publish(2);
	TestEqual("a dead owner is not called", Calls, 1);
	return true;
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(
	FKBVEEventsQueueTest,
	"KBVE.Events.Queue",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::EngineFilter)

bool FKBVEEventsQueueTest::RunTest(const FString& Parameters)
{
	TKBVEMpscQueue<int32> Queue;
	Queue.Enqueue(1);
	Queue.Enqueue(2);

	TArray<int32> Seen;
	TestEqual("both are drained", Queue.Drain([&Seen](const int32& Value) { Seen.Add(Value); }), 2);
	TestTrue("in order", Seen == TArray<int32>({ 1, 2 }));
	TestTrue("and the queue is empty", Queue.IsEmpty());
	return true;
}

#endif
