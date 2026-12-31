#if WITH_DEV_AUTOMATION_TESTS

#include "Misc/AutomationTest.h"
#include "SimgridPostcard.h"

IMPLEMENT_SIMPLE_AUTOMATION_TEST(
	FSimgridPostcardPrimitivesTest,
	"KBVE.Simgrid.Postcard.Primitives",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::EngineFilter)

bool FSimgridPostcardPrimitivesTest::RunTest(const FString& Parameters)
{
	FPostcardWriter W;
	W.VarU32(7);
	W.I8(-1);
	W.Bool(true);
	W.VarI32(-3);
	W.String(TEXT("h0ly"));
	W.U16(300);
	W.VarU64(0xC0FFEEull);

	FPostcardReader R(W.Bytes());
	TestEqual("u32", R.VarU32(), (uint32)7);
	TestEqual("i8", (int32)R.I8(), -1);
	TestTrue("bool", R.Bool());
	TestEqual("i32 zigzag", R.VarI32(), -3);
	TestEqual("string", R.String(), FString(TEXT("h0ly")));
	TestEqual("u16", (uint32)R.U16(), (uint32)300);
	TestEqual("u64", R.VarU64(), (uint64)0xC0FFEEull);
	TestTrue("consumed all", R.AtEnd());
	return true;
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(
	FSimgridPostcardZigzagTest,
	"KBVE.Simgrid.Postcard.Zigzag",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::EngineFilter)

bool FSimgridPostcardZigzagTest::RunTest(const FString& Parameters)
{
	const int32 Cases[] = { 0, -1, 1, 127, -128, 2147483647, -2147483648 };
	for (int32 V : Cases)
	{
		FPostcardWriter W;
		W.VarI32(V);
		FPostcardReader R(W.Bytes());
		TestEqual(FString::Printf(TEXT("zigzag %d"), V), R.VarI32(), V);
	}
	return true;
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(
	FSimgridPostcardHostileLengthTest,
	"KBVE.Simgrid.Postcard.HostileLength",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::EngineFilter)

bool FSimgridPostcardHostileLengthTest::RunTest(const FString& Parameters)
{
	const uint32 Hostile[] = { 4, 0x7fffffffu, 0x80000000u, 0xffffffffu };
	for (uint32 Len : Hostile)
	{
		FPostcardWriter W;
		W.VarU32(Len);
		W.U8(1);
		W.U8(2);
		W.U8(3);

		FPostcardReader Seq(W.Bytes());
		TestEqual(FString::Printf(TEXT("seq %u is empty"), Len), Seq.SeqLen(), 0);
		TestTrue(FString::Printf(TEXT("seq %u is an error"), Len), Seq.HasError());

		FPostcardReader Str(W.Bytes());
		TestTrue(FString::Printf(TEXT("string %u is empty"), Len), Str.String().IsEmpty());
		TestTrue(FString::Printf(TEXT("string %u is an error"), Len), Str.HasError());
	}
	return true;
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(
	FSimgridPostcardFittingLengthTest,
	"KBVE.Simgrid.Postcard.FittingLength",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::EngineFilter)

bool FSimgridPostcardFittingLengthTest::RunTest(const FString& Parameters)
{
	FPostcardWriter W;
	W.SeqLen(2);
	for (uint8 i = 0; i < 6; ++i)
	{
		W.U8(i);
	}

	FPostcardReader Exact(W.Bytes());
	TestEqual("fits exactly", Exact.SeqLen(3), 2);
	TestFalse("no error", Exact.HasError());

	FPostcardReader Wide(W.Bytes());
	TestEqual("elements too wide", Wide.SeqLen(4), 0);
	TestTrue("too wide is an error", Wide.HasError());

	const TArray<uint8> Zero = { 0 };
	FPostcardReader Empty(Zero);
	TestEqual("empty at the end", Empty.SeqLen(24), 0);
	TestFalse("empty is no error", Empty.HasError());
	return true;
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(
	FSimgridPostcardTruncatedLengthTest,
	"KBVE.Simgrid.Postcard.TruncatedLength",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::EngineFilter)

bool FSimgridPostcardTruncatedLengthTest::RunTest(const FString& Parameters)
{
	const TArray<uint8> Cut = { 0x83 };
	FPostcardReader R(Cut);
	TestEqual("cut varint", R.SeqLen(), 0);
	TestTrue("cut varint is an error", R.HasError());
	return true;
}

#endif
