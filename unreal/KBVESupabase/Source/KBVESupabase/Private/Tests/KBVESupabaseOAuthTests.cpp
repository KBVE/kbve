#if WITH_DEV_AUTOMATION_TESTS

#include "Misc/AutomationTest.h"
#include "KBVESupabaseDeepLink.h"
#include "KBVESupabaseLoopback.h"
#include "KBVESupabasePKCE.h"

IMPLEMENT_SIMPLE_AUTOMATION_TEST(
	FKBVESupabaseOAuthStateTest,
	"KBVE.Supabase.OAuth.State",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::EngineFilter)

bool FKBVESupabaseOAuthStateTest::RunTest(const FString& Parameters)
{
	const FKBVESupabaseCallbackPages Pages{ TEXT("https://game.example/done"), TEXT("<p>done</p>"), TEXT("<p>error</p>") };
	const FString State = TEXT("AbC_123");

	auto Evaluate = [&Pages](const TCHAR* Query, const FString& Expected)
	{
		TMap<FString, FString> Params;
		KBVESupabaseParseQueryString(Query, Params);
		return KBVESupabaseEvaluateOAuthCallback(Params, Expected, Pages);
	};

	const TCHAR* Refused[] = {
		TEXT("access_token=jwt&refresh_token=rt"),
		TEXT("access_token=jwt&state="),
		TEXT("access_token=jwt&state=other"),
		TEXT("access_token=jwt&state=abc_123"),
		TEXT("code=c&state=other"),
		TEXT("error=denied"),
		TEXT("error=denied&state=other"),
	};
	for (const TCHAR* Query : Refused)
	{
		const FKBVESupabaseCallbackDecision Decision = Evaluate(Query, State);
		TestFalse(FString::Printf(TEXT("%s completes nothing"), Query), Decision.bFireComplete);
		TestTrue(FString::Printf(TEXT("%s is shown the error page"), Query),
			Decision.Action == EKBVESupabaseCallbackAction::ShowHtml);
		TestTrue(FString::Printf(TEXT("%s carries no token"), Query), Decision.AccessToken.IsEmpty());
	}

	TestFalse("no flow, no state", Evaluate(TEXT("access_token=jwt"), FString()).bFireComplete);
	TestFalse("no flow, empty state", Evaluate(TEXT("access_token=jwt&state="), FString()).bFireComplete);

	const FKBVESupabaseCallbackDecision Own = Evaluate(TEXT("access_token=jwt&refresh_token=rt&state=AbC_123"), State);
	TestTrue("own token callback completes", Own.bFireComplete && Own.bOk);
	TestEqual("own token callback keeps its token", Own.AccessToken, FString(TEXT("jwt")));
	TestEqual("own token callback keeps its state", Own.State, State);

	TestTrue("a success goes to the configured page",
		Own.Action == EKBVESupabaseCallbackAction::Redirect && Own.RedirectLocation == Pages.SuccessURL);

	TMap<FString, FString> OwnParams;
	KBVESupabaseParseQueryString(TEXT("access_token=jwt&state=AbC_123"), OwnParams);
	const FKBVESupabaseCallbackDecision Shown = KBVESupabaseEvaluateOAuthCallback(
		OwnParams, State, FKBVESupabaseCallbackPages{ FString(), Pages.SuccessHtml, Pages.ErrorHtml });
	TestTrue("with no page configured a success shows the html",
		Shown.bOk && Shown.Action == EKBVESupabaseCallbackAction::ShowHtml && Shown.Body.StartsWith(Pages.SuccessHtml));
	TestTrue("which takes the tokens out of the address bar", Shown.Body.Contains(TEXT("history.replaceState")));

	const FKBVESupabaseCallbackDecision Failed = Evaluate(TEXT("error=denied&state=AbC_123"), State);
	TestTrue("own error callback completes", Failed.bFireComplete);
	TestFalse("own error callback is not ok", Failed.bOk);

	const FKBVESupabaseCallbackDecision Bounce = Evaluate(TEXT("state=AbC_123"), State);
	TestTrue("own fragment is bounced", Bounce.Action == EKBVESupabaseCallbackAction::FragmentBounce);
	TestTrue("the bounce page carries the state on", Bounce.Body.Contains(TEXT("&state=")));
	return true;
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(
	FKBVESupabaseOAuthRedirectStateTest,
	"KBVE.Supabase.OAuth.RedirectState",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::EngineFilter)

bool FKBVESupabaseOAuthRedirectStateTest::RunTest(const FString& Parameters)
{
	const FKBVESupabasePKCE Flow = FKBVESupabasePKCE::Generate();
	TestTrue("a flow accepts its own state", Flow.Accepts(Flow.State));
	TestFalse("a flow refuses no state", Flow.Accepts(FString()));
	TestFalse("a flow refuses another flow's state", Flow.Accepts(FKBVESupabasePKCE::Generate().State));
	TestFalse("no flow accepts nothing", FKBVESupabasePKCE().Accepts(FString()));

	TestEqual("state joins a bare redirect",
		KBVESupabaseRedirectWithState(TEXT("http://127.0.0.1:3450/auth/callback"), TEXT("s1")),
		FString(TEXT("http://127.0.0.1:3450/auth/callback?state=s1")));
	TestEqual("state joins a redirect with a query",
		KBVESupabaseRedirectWithState(TEXT("kbve://auth/callback?a=b"), TEXT("s1")),
		FString(TEXT("kbve://auth/callback?a=b&state=s1")));

	const FString Redirect = KBVESupabaseRedirectWithState(TEXT("kbve://auth/callback"), Flow.State);
	TMap<FString, FString> Params;
	FKBVESupabaseDeepLink::ParseURL(Redirect + TEXT("#access_token=jwt&refresh_token=rt"), Params);
	const FKBVESupabaseCallbackDecision Own = KBVESupabaseEvaluateOAuthCallback(Params, Flow.State, FKBVESupabaseCallbackPages());
	TestTrue("own deep link completes", Own.bFireComplete && Own.bOk);

	Params.Reset();
	FKBVESupabaseDeepLink::ParseURL(TEXT("kbve://auth/callback#access_token=jwt&refresh_token=rt"), Params);
	TestFalse("a foreign deep link completes nothing",
		KBVESupabaseEvaluateOAuthCallback(Params, Flow.State, FKBVESupabaseCallbackPages()).bFireComplete);
	return true;
}

#endif
