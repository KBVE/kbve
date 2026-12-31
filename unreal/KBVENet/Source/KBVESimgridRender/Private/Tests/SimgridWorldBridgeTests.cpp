#if WITH_DEV_AUTOMATION_TESTS

#include "Misc/AutomationTest.h"
#include "SimgridWorldBridge.h"

IMPLEMENT_SIMPLE_AUTOMATION_TEST(
	FSimgridWorldBridgeDeterminismTest,
	"KBVE.SimgridRender.World.Determinism",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::EngineFilter)

bool FSimgridWorldBridgeDeterminismTest::RunTest(const FString& Parameters)
{
	USimgridWorldBridge* A = NewObject<USimgridWorldBridge>();
	USimgridWorldBridge* B = NewObject<USimgridWorldBridge>();
	USimgridWorldBridge* C = NewObject<USimgridWorldBridge>();
	A->Init(0xC0FFEE);
	B->Init(0xC0FFEE);
	C->Init(0xBADD1E);

	const FVector2f Points[] = {
		{ 1234.0f, -567.0f },
		{ 0.0f, 0.0f },
		{ 10050.0f, -20025.0f },
		{ -30000.0f, 1200.0f },
		{ 102400.0f, 102400.0f },
	};
	for (const FVector2f& P : Points)
	{
		const float Ha = A->SampleHeight(P.X, P.Y);
		TestTrue(FString::Printf(TEXT("same seed same height at %s"), *P.ToString()),
			Ha == B->SampleHeight(P.X, P.Y));
		TestTrue(FString::Printf(TEXT("different seed differs at %s"), *P.ToString()),
			Ha != C->SampleHeight(P.X, P.Y));
	}

	return true;
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(
	FSimgridWorldBridgeServerHeightTest,
	"KBVE.SimgridRender.World.MatchesServer",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::EngineFilter)

// Bits are PINNED_BITS of crates/simgrid/src/heightfield.rs, at the same tiles in world units.
bool FSimgridWorldBridgeServerHeightTest::RunTest(const FString& Parameters)
{
	struct FCase
	{
		int64 Seed;
		float Wx;
		float Wy;
		uint32 Bits;
	};
	const FCase Cases[] = {
		{ 0, 0.0f, 0.0f, 0xC392E1EFu },
		{ 0, 10050.0f, -20025.0f, 0xC27037BFu },
		{ 0xC1A55E5ALL, 6400.0f, 6400.0f, 0xC241D19Au },
		{ 0xC1A55E5ALL, -30000.0f, 1200.0f, 0xC395DAFBu },
		{ 1, 50.0f, 50.0f, 0xC3960000u },
		{ -1, 102400.0f, -102400.0f, 0xC32810B8u },
		{ 123456789, 325.0f, -775.0f, 0xC32E173Fu },
	};
	for (const FCase& Case : Cases)
	{
		USimgridWorldBridge* Bridge = NewObject<USimgridWorldBridge>();
		Bridge->Init(Case.Seed);
		const float Height = Bridge->SampleHeight(Case.Wx, Case.Wy);
		uint32 Bits;
		FMemory::Memcpy(&Bits, &Height, sizeof(Bits));
		TestEqual(FString::Printf(TEXT("height bits, seed %lld at (%f, %f)"), Case.Seed, Case.Wx, Case.Wy),
			Bits, Case.Bits);
	}

	return true;
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(
	FSimgridWorldBridgeSamplerTest,
	"KBVE.SimgridRender.World.SamplerOverrides",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::EngineFilter)

bool FSimgridWorldBridgeSamplerTest::RunTest(const FString& Parameters)
{
	USimgridWorldBridge* Bridge = NewObject<USimgridWorldBridge>();
	Bridge->Init(0xC0FFEE);
	Bridge->SetHeightSampler([](float Wx, float Wy) { return Wx - Wy; });
	TestEqual("the game's sampler wins", Bridge->SampleHeight(1234.0f, -567.0f), 1801.0f);
	return true;
}

#endif
