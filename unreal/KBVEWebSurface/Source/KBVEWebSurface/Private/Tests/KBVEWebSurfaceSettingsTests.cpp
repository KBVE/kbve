#if WITH_DEV_AUTOMATION_TESTS

#include "Misc/AutomationTest.h"
#include "Settings/KBVEWebSurfaceSettings.h"

IMPLEMENT_SIMPLE_AUTOMATION_TEST(
	FKBVEWebSurfaceAllowlistTest,
	"KBVE.WebSurface.Settings.Allowlist",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::EngineFilter)

bool FKBVEWebSurfaceAllowlistTest::RunTest(const FString& Parameters)
{
	UKBVEWebSurfaceSettings* Settings = NewObject<UKBVEWebSurfaceSettings>();
	Settings->AllowedHosts = { TEXT("kbve.com"), TEXT("127.0.0.1") };
	Settings->BlockedURLPrefixes = { TEXT("https://kbve.com/admin") };

	TestTrue("kbve.com allowed", Settings->IsURLAllowed(TEXT("https://kbve.com/foo")));
	TestTrue("bare host allowed", Settings->IsURLAllowed(TEXT("https://kbve.com")));
	TestTrue("subdomain allowed", Settings->IsURLAllowed(TEXT("https://app.kbve.com/")));
	TestTrue("uppercase host allowed", Settings->IsURLAllowed(TEXT("HTTPS://KBVE.COM/foo")));
	TestTrue("loopback with port allowed", Settings->IsURLAllowed(TEXT("http://127.0.0.1:3000/hud")));
	TestFalse("evil.com blocked (not in allowlist)", Settings->IsURLAllowed(TEXT("https://evil.com/")));
	TestFalse("host extension blocked", Settings->IsURLAllowed(TEXT("https://kbve.com.evil.tld/")));
	TestFalse("label suffix blocked", Settings->IsURLAllowed(TEXT("https://evilkbve.com/")));
	TestFalse("host in query blocked", Settings->IsURLAllowed(TEXT("https://evil.tld/?kbve.com")));
	TestFalse("userinfo blocked", Settings->IsURLAllowed(TEXT("https://kbve.com@evil.tld/")));
	TestFalse("backslash authority blocked", Settings->IsURLAllowed(TEXT("https://evil.tld\\@kbve.com/")));
	TestFalse("non-numeric port blocked", Settings->IsURLAllowed(TEXT("https://kbve.com:evil/")));
	TestFalse("file:// blocked", Settings->IsURLAllowed(TEXT("file:///etc/passwd")));
	TestFalse("chrome:// blocked", Settings->IsURLAllowed(TEXT("chrome://settings")));
	TestFalse("javascript: blocked", Settings->IsURLAllowed(TEXT("javascript:alert(1)")));
	TestFalse("denylist wins over allowlist", Settings->IsURLAllowed(TEXT("https://kbve.com/admin/x")));
	TestFalse("denylist ignores scheme and host case", Settings->IsURLAllowed(TEXT("HTTPS://KBVE.COM/admin/x")));
	TestFalse("denylist ignores path case", Settings->IsURLAllowed(TEXT("https://kbve.com/ADMIN/x")));
	TestFalse("denylist sees through :443", Settings->IsURLAllowed(TEXT("https://kbve.com:443/admin")));
	TestFalse("denylist sees through :0443", Settings->IsURLAllowed(TEXT("https://kbve.com:0443/admin")));
	TestTrue("other port is another origin", Settings->IsURLAllowed(TEXT("https://kbve.com:8443/admin")));

	Settings->BlockedURLPrefixes = { TEXT("HTTP://KBVE.com:80/admin") };
	TestFalse("denylist entry is normalized too", Settings->IsURLAllowed(TEXT("http://kbve.com/admin")));
	TestFalse("denylist sees through :80", Settings->IsURLAllowed(TEXT("http://kbve.com:80/admin/x")));
	TestTrue("http :80 entry does not cover https", Settings->IsURLAllowed(TEXT("https://kbve.com/admin")));

	Settings->BlockedURLPrefixes = { TEXT("https://kbve.com/admin/") };
	TestFalse("dot-dot segment resolved", Settings->IsURLAllowed(TEXT("https://kbve.com/x/../admin/")));
	TestFalse("dot segment resolved", Settings->IsURLAllowed(TEXT("https://kbve.com/./admin/x")));
	TestFalse("dot-dot never climbs above root", Settings->IsURLAllowed(TEXT("https://kbve.com/../../admin/x")));
	TestFalse("duplicate slashes collapsed", Settings->IsURLAllowed(TEXT("https://kbve.com//admin//x")));
	TestFalse("backslash read as slash", Settings->IsURLAllowed(TEXT("https://kbve.com/\\admin\\x")));
	TestFalse("percent-encoded letter decoded", Settings->IsURLAllowed(TEXT("https://kbve.com/%61dmin/x")));
	TestFalse("encoded dot-dot resolved", Settings->IsURLAllowed(TEXT("https://kbve.com/x/%2e%2E/admin/x")));
	TestFalse("encoded slash decoded", Settings->IsURLAllowed(TEXT("https://kbve.com/x%2F..%2fadmin/x")));
	TestFalse("trailing dot keeps the slash", Settings->IsURLAllowed(TEXT("https://kbve.com/admin/.")));
	TestFalse("query cannot hide a blocked path", Settings->IsURLAllowed(TEXT("https://kbve.com/x/../admin/?a=/../b")));
	TestTrue("sibling path still allowed", Settings->IsURLAllowed(TEXT("https://kbve.com/administrator-docs")));
	TestTrue("bare blocked dir without slash is outside the prefix", Settings->IsURLAllowed(TEXT("https://kbve.com/admin")));
	TestTrue("dot-dot out of the blocked dir allowed", Settings->IsURLAllowed(TEXT("https://kbve.com/admin/../docs")));
	TestTrue("dots in a query left alone", Settings->IsURLAllowed(TEXT("https://kbve.com/docs?next=/admin/")));

	Settings->BlockedURLPrefixes = { TEXT("https://kbve.com/x/../%61dmin/") };
	TestFalse("denylist entry path is normalized", Settings->IsURLAllowed(TEXT("https://kbve.com/admin/x")));

	Settings->BlockedURLPrefixes = { TEXT("https://kbve") };
	TestFalse("partial host entry stays a prefix", Settings->IsURLAllowed(TEXT("https://kbve.com/x")));

	Settings->BlockedURLPrefixes = { TEXT("HTTPS://KBVE.COM") };
	TestFalse("pathless entry covers the whole host", Settings->IsURLAllowed(TEXT("https://kbve.com/anything")));
	TestTrue("pathless https entry does not cover http", Settings->IsURLAllowed(TEXT("http://kbve.com/anything")));

	Settings->BlockedURLPrefixes = { TEXT("https://kbve.com:") };
	TestFalse("trailing colon covers another port", Settings->IsURLAllowed(TEXT("https://kbve.com:8443/x")));
	TestFalse("trailing colon covers an explicit default port", Settings->IsURLAllowed(TEXT("https://kbve.com:443/x")));
	TestTrue("trailing colon leaves the bare host", Settings->IsURLAllowed(TEXT("https://kbve.com/x")));
	return true;
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(
	FKBVEWebSurfaceSameOriginTest,
	"KBVE.WebSurface.Settings.SameOrigin",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::EngineFilter)

bool FKBVEWebSurfaceSameOriginTest::RunTest(const FString& Parameters)
{
	const FString Page = TEXT("https://kbve.com/terminal?x=1");
	TestTrue("other path", UKBVEWebSurfaceSettings::IsSameOrigin(Page, TEXT("https://kbve.com/login#y")));
	TestTrue("case and default port", UKBVEWebSurfaceSettings::IsSameOrigin(Page, TEXT("HTTPS://KBVE.COM:443")));
	TestFalse("plaintext", UKBVEWebSurfaceSettings::IsSameOrigin(Page, TEXT("http://kbve.com/terminal")));
	TestFalse("subdomain", UKBVEWebSurfaceSettings::IsSameOrigin(Page, TEXT("https://app.kbve.com/terminal")));
	TestFalse("host extension", UKBVEWebSurfaceSettings::IsSameOrigin(Page, TEXT("https://kbve.com.evil.tld/terminal")));
	TestFalse("other port", UKBVEWebSurfaceSettings::IsSameOrigin(Page, TEXT("https://kbve.com:8443/terminal")));
	TestFalse("userinfo", UKBVEWebSurfaceSettings::IsSameOrigin(Page, TEXT("https://kbve.com@evil.tld/")));
	TestFalse("blank page", UKBVEWebSurfaceSettings::IsSameOrigin(Page, TEXT("about:blank")));
	TestFalse("two unparsable URLs", UKBVEWebSurfaceSettings::IsSameOrigin(FString(), FString()));
	return true;
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(
	FKBVEWebSurfaceEmptyAllowlistTest,
	"KBVE.WebSurface.Settings.EmptyAllowlist",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::EngineFilter)

bool FKBVEWebSurfaceEmptyAllowlistTest::RunTest(const FString& Parameters)
{
	UKBVEWebSurfaceSettings* Settings = NewObject<UKBVEWebSurfaceSettings>();
	Settings->AllowedURLPrefixes = { TEXT("https://example.com/") };
	AddExpectedError(TEXT("AllowedURLPrefixes is ignored"), EAutomationExpectedErrorFlags::Contains, 2);

	TestFalse("nothing allowed when allowlist empty", Settings->IsURLAllowed(TEXT("https://example.com")));
	TestFalse("legacy prefixes ignored", Settings->IsURLAllowed(TEXT("https://example.com/")));
	return true;
}

#endif
