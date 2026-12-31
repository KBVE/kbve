#if WITH_DEV_AUTOMATION_TESTS

#include "Misc/AutomationTest.h"
#include "HAL/FileManager.h"
#include "Misc/FileHelper.h"
#include "Misc/Paths.h"
#include "KBVESupabaseSessionSeal.h"
#include "KBVESupabaseSessionStore.h"
#include "KBVESupabaseSettings.h"
#include "KBVESupabaseTypes.h"

IMPLEMENT_SIMPLE_AUTOMATION_TEST(
	FKBVESupabaseSessionRefreshableTest,
	"KBVE.Supabase.Session.Refreshable",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::EngineFilter)

bool FKBVESupabaseSessionRefreshableTest::RunTest(const FString& Parameters)
{
	FKBVESupabaseSession Session;
	Session.AccessToken = TEXT("jwt");

	TestFalse("no refresh token", Session.HasRefreshableToken());

	Session.RefreshToken = Session.AccessToken;
	TestTrue("implicit-grant session is still valid", Session.IsValid());
	TestFalse("implicit-grant sentinel is not refreshable", Session.HasRefreshableToken());

	Session.RefreshToken = TEXT("rt");
	TestTrue("real refresh token is refreshable", Session.HasRefreshableToken());
	return true;
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(
	FKBVESupabaseSessionSealTest,
	"KBVE.Supabase.Session.Seal",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::EngineFilter)

bool FKBVESupabaseSessionSealTest::RunTest(const FString& Parameters)
{
	using namespace KBVESupabaseSessionSeal;

	const FString KeyPath = FPaths::Combine(FPaths::ProjectSavedDir(), TEXT("KBVESupabaseTest"), TEXT("session.key"));
	const FString OtherKeyPath = KeyPath + TEXT(".other");
	TArray<uint8> Key, Again, Other;
	TestFalse("no key is found before one is made", LoadKey(KeyPath, Key));
	TestTrue("a key is made", LoadOrCreateKey(KeyPath, Key));
	TestTrue("and kept", LoadOrCreateKey(KeyPath, Again) && Key == Again);
	TestTrue("another key differs", LoadOrCreateKey(OtherKeyPath, Other) && Key != Other);
	IFileManager::Get().DeleteDirectory(*FPaths::GetPath(KeyPath), false, true);

	const FString Plain = TEXT("{\"refresh_token\":\"rt-\u00e9\"}");
	TArray<uint8> Sealed, Twice;
	TestTrue("it seals", Seal(Key, TEXT("game"), Plain, Sealed) && IsSealed(Sealed));
	TestTrue("never the same way twice", Seal(Key, TEXT("game"), Plain, Twice) && Sealed != Twice);

	FString Opened;
	TestTrue("its key opens it", Open(Key, TEXT("game"), Sealed, Opened));
	TestEqual("unchanged", Opened, Plain);
	TestFalse("another key does not", Open(Other, TEXT("game"), Sealed, Opened));
	TestFalse("nor another project", Open(Key, TEXT("other"), Sealed, Opened));
	for (int32 Index = 0; Index < Sealed.Num(); ++Index)
	{
		TArray<uint8> Bent = Sealed;
		Bent[Index] ^= 1;
		if (Open(Key, TEXT("game"), Bent, Opened))
		{
			AddError(FString::Printf(TEXT("opened with byte %d altered"), Index));
		}
	}
	Sealed.SetNum(8);
	TestFalse("a cut file does not open", Open(Key, TEXT("game"), Sealed, Opened));
	return true;
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(
	FKBVESupabaseSessionStoreTest,
	"KBVE.Supabase.Session.Store",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::EngineFilter)

bool FKBVESupabaseSessionStoreTest::RunTest(const FString& Parameters)
{
	const FString Slug = TEXT("automation-test");
	const FString Path = FKBVESupabaseSessionStore::GetSessionFilePath(Slug);
	auto HoldsToken = [&Path]()
	{
		FString Raw;
		FFileHelper::LoadFileToString(Raw, *Path);
		return Raw.Contains(TEXT("secret-rt"));
	};

	FKBVESupabaseSession Session;
	Session.AccessToken = TEXT("secret-jwt");
	Session.RefreshToken = TEXT("secret-rt");
	Session.User.Email = TEXT("player@example.com");
	TestTrue("it saves", FKBVESupabaseSessionStore::Save(Slug, Session));
	TestTrue("sealed", FPaths::FileExists(Path) && !HoldsToken());

	FKBVESupabaseSession Loaded;
	TestTrue("it loads", FKBVESupabaseSessionStore::Load(Slug, Loaded));
	TestEqual("with its refresh token", Loaded.RefreshToken, Session.RefreshToken);
	TestEqual("and its user", Loaded.User.Email, Session.User.Email);

	const FString Old = TEXT("{\"access_token\":\"secret-jwt\",\"refresh_token\":\"secret-rt\"}");
	FFileHelper::SaveStringToFile(Old, *Path, FFileHelper::EEncodingOptions::ForceUTF8);
	TestTrue("a plain file from an older plugin loads",
		FKBVESupabaseSessionStore::Load(Slug, Loaded) && Loaded.RefreshToken == Session.RefreshToken);
	TestTrue("and is sealed by the reading", FPaths::FileExists(Path) && !HoldsToken());

	TestTrue("it clears", FKBVESupabaseSessionStore::Clear(Slug) && !FPaths::FileExists(Path));
	return true;
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(
	FKBVESupabaseSettingsConfiguredTest,
	"KBVE.Supabase.Settings.Configured",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::EngineFilter)

bool FKBVESupabaseSettingsConfiguredTest::RunTest(const FString& Parameters)
{
	UKBVESupabaseSettings* Settings = NewObject<UKBVESupabaseSettings>();
	Settings->ProjectURL.Reset();
	Settings->AnonKey.Reset();
	TestFalse("nothing set", Settings->IsConfigured());
	Settings->ProjectURL = TEXT("https://ref.supabase.co/");
	TestFalse("no key", Settings->IsConfigured());
	Settings->AnonKey = TEXT("anon");
	TestTrue("url and key", Settings->IsConfigured());
	TestEqual("auth base", Settings->GetAuthBase(), FString(TEXT("https://ref.supabase.co/auth/v1")));
	Settings->ProjectURL = TEXT("ref.supabase.co");
	TestFalse("a url with no scheme", Settings->IsConfigured());
	return true;
}

#endif
