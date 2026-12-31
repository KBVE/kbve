#if WITH_DEV_AUTOMATION_TESTS

#include "Misc/AutomationTest.h"
#include "SimgridUdpLink.h"
#include "Async/TaskGraphInterfaces.h"
#include "Common/UdpSocketBuilder.h"
#include "HAL/PlatformProcess.h"
#include "HAL/PlatformTime.h"
#include "IPAddress.h"
#include "Misc/ScopeExit.h"
#include "SocketSubsystem.h"
#include "Sockets.h"

static bool PumpUntil(double Seconds, TFunctionRef<bool()> Done)
{
	const double End = FPlatformTime::Seconds() + Seconds;
	while (FPlatformTime::Seconds() < End)
	{
		FTaskGraphInterface::Get().ProcessThreadUntilIdle(ENamedThreads::GameThread);
		if (Done())
		{
			return true;
		}
		FPlatformProcess::Sleep(0.005f);
	}
	return Done();
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(
	FSimgridUdpForeignSenderTest,
	"KBVE.Simgrid.Udp.ForeignSender",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::EngineFilter)

bool FSimgridUdpForeignSenderTest::RunTest(const FString& Parameters)
{
	ISocketSubsystem* Sockets = ISocketSubsystem::Get(PLATFORM_SOCKETSUBSYSTEM);
	const FIPv4Endpoint AnyLoopbackPort(FIPv4Address(127, 0, 0, 1), 0);
	const TArray<uint8> Ack = { 0x01 };
	const TArray<uint8> Snapshot = { 0x03, 0x09, 0x64, 0x00, 0x00, 0x00, 0x01 };

	// By address and by name: the two ways Start finds the server.
	for (const TCHAR* Host : { TEXT("127.0.0.1"), TEXT("localhost") })
	{
		FSocket* Server = FUdpSocketBuilder(TEXT("SimgridTestServer")).AsNonBlocking().BoundToEndpoint(AnyLoopbackPort);
		FSocket* Foreign = FUdpSocketBuilder(TEXT("SimgridTestForeign")).AsNonBlocking().BoundToEndpoint(AnyLoopbackPort);
		const TSharedRef<FSimgridUdpLink> Link = MakeShared<FSimgridUdpLink>();
		ON_SCOPE_EXIT
		{
			Link->Stop();
			for (FSocket* Socket : { Server, Foreign })
			{
				if (Socket)
				{
					Sockets->DestroySocket(Socket);
				}
			}
		};
		if (!TestNotNull(TEXT("server socket"), Server) || !TestNotNull(TEXT("foreign socket"), Foreign))
		{
			return false;
		}

		int32 Snapshots = 0;
		Link->OnSnapshot.BindLambda([&Snapshots](const FSimgridSnapshot&) { ++Snapshots; });
		const uint8 Token[16] = {};
		if (!TestTrue(TEXT("started"), Link->Start(Host, (uint16)Server->GetPortNo(), 16, Token)))
		{
			return false;
		}

		const TSharedRef<FInternetAddr> Client = Sockets->CreateInternetAddr();
		uint8 Hello[64];
		int32 Read = 0;
		if (!TestTrue(TEXT("server got the hello"), PumpUntil(5.0, [&] { return Server->RecvFrom(Hello, sizeof(Hello), Read, *Client) && Read > 0; })))
		{
			return false;
		}

		int32 Sent = 0;
		TestTrue(TEXT("foreign ack sent"), Foreign->SendTo(Ack.GetData(), Ack.Num(), Sent, *Client));
		TestTrue(TEXT("foreign snapshot sent"), Foreign->SendTo(Snapshot.GetData(), Snapshot.Num(), Sent, *Client));
		TestFalse(FString::Printf(TEXT("%s: a foreign sender is dropped"), Host), PumpUntil(0.5, [&] { return Link->IsActive() || Snapshots > 0; }));

		TestTrue(TEXT("server ack sent"), Server->SendTo(Ack.GetData(), Ack.Num(), Sent, *Client));
		TestTrue(FString::Printf(TEXT("%s: the server is heard"), Host), PumpUntil(5.0, [&] { return Link->IsActive(); }));
		TestTrue(TEXT("server snapshot sent"), Server->SendTo(Snapshot.GetData(), Snapshot.Num(), Sent, *Client));
		TestTrue(FString::Printf(TEXT("%s: its snapshot arrives"), Host), PumpUntil(5.0, [&] { return Snapshots == 1; }));
	}
	return true;
}

#endif
