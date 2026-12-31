#if WITH_DEV_AUTOMATION_TESTS

#include "Misc/AutomationTest.h"
#include "SimgridProto.h"
#include "SimgridCobs.h"

static TArray<uint8> HexToBytes2(const FString& Hex)
{
	TArray<uint8> Out;
	for (int32 i = 0; i + 1 < Hex.Len(); i += 2)
	{
		Out.Add((uint8)((FParse::HexDigit(Hex[i]) << 4) | FParse::HexDigit(Hex[i + 1])));
	}
	return Out;
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(
	FSimgridWelcomeDecodeTest,
	"KBVE.Simgrid.Wire.WelcomeDecode",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::EngineFilter)

bool FSimgridWelcomeDecodeTest::RunTest(const FString& Parameters)
{
	const TArray<uint8> Frame = HexToBytes2(TEXT("01160f03eeff830601010b77797665726e5f666972650100"));
	const FServerDecoded D = FProtoCodec::DecodeServerEvent(Frame);
	TestTrue("decoded ok", D.bOk);
	TestTrue("is welcome", D.Type == EServerEventType::Welcome);
	TestEqual("protocol", D.Welcome.Protocol, (uint32)15);
	TestEqual("your_slot", (uint32)D.Welcome.YourSlot, (uint32)3);
	TestEqual("seed", D.Welcome.Seed, (uint64)0xC0FFEEull);
	TestEqual("registry count", D.Welcome.Registry.Num(), 1);
	TestEqual("kind", (uint32)D.Welcome.Registry[0].Kind, (uint32)1);
	TestEqual("ref", D.Welcome.Registry[0].RefId, FString(TEXT("wyvern_fire")));
	TestEqual("cat", (uint32)D.Welcome.Registry[0].Cat, (uint32)1);
	return true;
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(
	FSimgridSnapshotDecodeTest,
	"KBVE.Simgrid.Wire.SnapshotDecode",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::EngineFilter)

bool FSimgridSnapshotDecodeTest::RunTest(const FString& Parameters)
{
	const TArray<uint8> Frame = HexToBytes2(TEXT("040109640109010207ffff030a050881c002bf01180d033c5005010103050818280e1264780100"));
	const FServerDecoded D = FProtoCodec::DecodeServerEvent(Frame);
	TestTrue("decoded ok", D.bOk);
	TestTrue("is snapshot", D.Type == EServerEventType::Snapshot);
	TestEqual("tick", D.Snapshot.Tick, (uint32)9);
	TestEqual("server_time_ms", D.Snapshot.ServerTimeMs, (uint32)100);
	TestEqual("input_ack", D.Snapshot.InputAck, (uint32)0);
	TestEqual("entity count", D.Snapshot.Entities.Num(), 1);
	TestTrue("keyframe", D.Snapshot.bKeyframe);
	if (D.Snapshot.Entities.Num() > 0)
	{
		const FSimgridEntityDelta& E = D.Snapshot.Entities[0];
		TestEqual("eid", E.Eid, (uint32)2);
		TestEqual("kind", (uint32)E.Kind, (uint32)7);
		TestEqual("owner", (uint32)E.Owner, (uint32)65535);
		TestEqual("tile x", E.Tile.X, (int32)5);
		TestEqual("tile y", E.Tile.Y, (int32)-3);
		TestEqual("sub", (uint32)E.Sub, (uint32)0x81);
		TestEqual("qx", E.Qx, (int32)160);
		TestEqual("qy", E.Qy, (int32)-96);
		TestEqual("qvx", (int32)E.Qvx, (int32)12);
		TestEqual("qvy", (int32)E.Qvy, (int32)-7);
		TestEqual("input_ack entity", E.InputAck, (uint32)0);
		TestEqual("hp", E.Hp, (int32)30);
		TestEqual("max_hp", E.MaxHp, (int32)40);
		TestFalse("destroyed", E.bDestroyed);
		TestEqual("z", E.Z, (int32)-1);
		TestEqual("piloting", E.Piloting, (uint32)0);
		TestEqual("mp", E.Mp, (int32)12);
		TestEqual("max_mp", E.MaxMp, (int32)20);
		TestEqual("energy", E.Energy, (int32)7);
		TestEqual("max_energy", E.MaxEnergy, (int32)9);
		TestEqual("stamina", E.Stamina, (int32)50);
		TestEqual("max_stamina", E.MaxStamina, (int32)60);
		TestEqual("effects num", E.Effects.Num(), 1);
		if (E.Effects.Num() > 0)
		{
			TestEqual("effects[0].remaining", (uint32)E.Effects[0].Remaining, (uint32)5);
		}
	}
	return true;
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(
	FSimgridHostileLengthDecodeTest,
	"KBVE.Simgrid.Wire.HostileLength",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::EngineFilter)

bool FSimgridHostileLengthDecodeTest::RunTest(const FString& Parameters)
{
	const TCHAR* const Lengths[] = { TEXT("ffffffff07"), TEXT("ffffffff0f"), TEXT("8080808008"), TEXT("7f") };
	for (const TCHAR* Len : Lengths)
	{
		const FServerDecoded Welcome = FProtoCodec::DecodeServerEventRaw(HexToBytes2(FString(TEXT("000f0301")) + Len + TEXT("010000010000")));
		TestFalse(FString::Printf(TEXT("registry %s"), Len), Welcome.bOk);
		TestEqual("no registry", Welcome.Welcome.Registry.Num(), 0);

		const FServerDecoded Players = FProtoCodec::DecodeServerEventRaw(HexToBytes2(FString(TEXT("01010101")) + Len + TEXT("010001010001")));
		TestFalse(FString::Printf(TEXT("players %s"), Len), Players.bOk);
		TestEqual("no players", Players.Snapshot.Players.Num(), 0);

		const FServerDecoded Entities = FProtoCodec::DecodeServerEventRaw(HexToBytes2(FString(TEXT("0101010100")) + Len + FString::ChrN(96, TEXT('0'))));
		TestFalse(FString::Printf(TEXT("entities %s"), Len), Entities.bOk);
		TestEqual("no entities", Entities.Snapshot.Entities.Num(), 0);

		const FServerDecoded Effects = FProtoCodec::DecodeServerEventRaw(HexToBytes2(FString(TEXT("010101010001")) + FString::ChrN(32, TEXT('0')) + Len + FString::ChrN(16, TEXT('0'))));
		TestFalse(FString::Printf(TEXT("effects %s"), Len), Effects.bOk);
		TestEqual("one entity, no more", Effects.Snapshot.Entities.Num(), 1);
		if (Effects.Snapshot.Entities.Num() > 0)
		{
			TestEqual("no effects", Effects.Snapshot.Entities[0].Effects.Num(), 0);
		}

		const FServerDecoded Payload = FProtoCodec::DecodeServerEventRaw(HexToBytes2(FString(TEXT("021403")) + Len + TEXT("0102")));
		TestFalse(FString::Printf(TEXT("payload %s"), Len), Payload.bOk);
		TestEqual("no payload", Payload.EphemeralPayload.Num(), 0);
	}
	return true;
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(
	FSimgridTruncatedDecodeTest,
	"KBVE.Simgrid.Wire.Truncated",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::EngineFilter)

bool FSimgridTruncatedDecodeTest::RunTest(const FString& Parameters)
{
	TArray<uint8> Body;
	FSimgridCobs::Decode(HexToBytes2(TEXT("040109640109010207ffff030a050881c002bf01180d033c5005010103050818280e1264780100")), Body);
	TestTrue("whole", FProtoCodec::DecodeServerEventRaw(Body).bOk);
	for (int32 Len = 0; Len < Body.Num(); ++Len)
	{
		const TArray<uint8> Cut(Body.GetData(), Len);
		TestFalse(FString::Printf(TEXT("cut at %d"), Len), FProtoCodec::DecodeServerEventRaw(Cut).bOk);
	}
	return true;
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(
	FSimgridSmallestEntityTest,
	"KBVE.Simgrid.Wire.SmallestElements",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::EngineFilter)

bool FSimgridSmallestEntityTest::RunTest(const FString& Parameters)
{
	const FString Entity = FString::ChrN(48, TEXT('0'));
	const FServerDecoded D = FProtoCodec::DecodeServerEventRaw(HexToBytes2(FString(TEXT("0101010102000000000000")) + TEXT("02") + Entity + Entity + TEXT("01")));
	TestTrue("ok", D.bOk);
	TestEqual("players", D.Snapshot.Players.Num(), 2);
	TestEqual("entities", D.Snapshot.Entities.Num(), 2);
	TestTrue("keyframe", D.Snapshot.bKeyframe);

	const FServerDecoded W = FProtoCodec::DecodeServerEventRaw(HexToBytes2(TEXT("000f030102000000000000")));
	TestTrue("welcome ok", W.bOk);
	TestEqual("registry", W.Welcome.Registry.Num(), 2);
	return true;
}

#endif
