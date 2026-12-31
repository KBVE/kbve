#if WITH_DEV_AUTOMATION_TESTS

#include "Misc/AutomationTest.h"
#include "Bridge/KBVEWebBridge.h"
#include "Widgets/KBVEWebBrowser.h"
#include "Settings/KBVEWebSurfaceSettings.h"

IMPLEMENT_SIMPLE_AUTOMATION_TEST(
	FKBVEWebBridgeQuoteTest,
	"KBVE.WebSurface.Bridge.Quote",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::EngineFilter)

bool FKBVEWebBridgeQuoteTest::RunTest(const FString& Parameters)
{
	TestEqual("plain", UKBVEWebBridge::QuoteForScript(TEXT("market.update")), FString(TEXT("\"market.update\"")));
	TestEqual("empty", UKBVEWebBridge::QuoteForScript(FString()), FString(TEXT("\"\"")));
	TestEqual("quotes", UKBVEWebBridge::QuoteForScript(TEXT("a\"b'c")), FString(TEXT("\"a\\\"b\\u0027c\"")));
	TestEqual("backslash", UKBVEWebBridge::QuoteForScript(TEXT("a\\b")), FString(TEXT("\"a\\\\b\"")));
	TestEqual("newlines", UKBVEWebBridge::QuoteForScript(TEXT("a\nb\rc\td")), FString(TEXT("\"a\\nb\\rc\\td\"")));
	TestEqual("control", UKBVEWebBridge::QuoteForScript(FString(TEXT("a")) + TCHAR(0x01)), FString(TEXT("\"a\\u0001\"")));
	TestEqual("line separators", UKBVEWebBridge::QuoteForScript(FString() + TCHAR(0x2028) + TCHAR(0x2029)), FString(TEXT("\"\\u2028\\u2029\"")));
	TestEqual("markup", UKBVEWebBridge::QuoteForScript(TEXT("</script>&")), FString(TEXT("\"\\u003c/script\\u003e\\u0026\"")));
	TestEqual("json payload stays a string", UKBVEWebBridge::QuoteForScript(TEXT("{\"orders\":3}")), FString(TEXT("\"{\\\"orders\\\":3}\"")));
	return true;
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(
	FKBVEWebBridgePushScriptTest,
	"KBVE.WebSurface.Bridge.PushScript",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::EngineFilter)

bool FKBVEWebBridgePushScriptTest::RunTest(const FString& Parameters)
{
	TestEqual("shape",
		UKBVEWebBridge::BuildPushScript(TEXT("kbveBridge"), TEXT("auth.token"), TEXT("abc")),
		FString(TEXT("(function(b){if(b&&typeof b.onPush==='function'){b.onPush(\"auth.token\",\"abc\");}})(window[\"kbveBridge\"]);")));

	const FString Hostile = UKBVEWebBridge::BuildPushScript(
		TEXT("x');alert(1);//"),
		TEXT("c',alert(2),'"),
		TEXT("\");alert(3);//"));
	TestEqual("hostile names and payload stay inside their strings", Hostile,
		FString(TEXT("(function(b){if(b&&typeof b.onPush==='function'){b.onPush(\"c\\u0027,alert(2),\\u0027\",\"\\\");alert(3);//\");}})(window[\"x\\u0027);alert(1);//\"]);")));
	return true;
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(
	FKBVEWebBrowserNavigationTest,
	"KBVE.WebSurface.Browser.Navigation",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::EngineFilter)

bool FKBVEWebBrowserNavigationTest::RunTest(const FString& Parameters)
{
	UKBVEWebSurfaceSettings* Settings = GetMutableDefault<UKBVEWebSurfaceSettings>();
	const TArray<FString> SavedHosts = Settings->AllowedHosts;
	const TArray<FString> SavedBlocked = Settings->BlockedURLPrefixes;
	Settings->AllowedHosts = { TEXT("kbve.com") };
	Settings->BlockedURLPrefixes.Reset();

	TestTrue("blank page", UKBVEWebBrowser::IsNavigationAllowed(TEXT("about:blank")));
	TestTrue("allowed host", UKBVEWebBrowser::IsNavigationAllowed(TEXT("https://kbve.com/x")));
	TestFalse("other host", UKBVEWebBrowser::IsNavigationAllowed(TEXT("https://evil.tld/")));
	TestFalse("host extension", UKBVEWebBrowser::IsNavigationAllowed(TEXT("https://kbve.com.evil.tld/")));
	TestFalse("javascript url", UKBVEWebBrowser::IsNavigationAllowed(TEXT("javascript:alert(1)")));
	TestFalse("data url", UKBVEWebBrowser::IsNavigationAllowed(TEXT("data:text/html,<script>alert(1)</script>")));
	TestFalse("other about page", UKBVEWebBrowser::IsNavigationAllowed(TEXT("about:blank#x")));

	Settings->AllowedHosts = SavedHosts;
	Settings->BlockedURLPrefixes = SavedBlocked;
	return true;
}

#endif
