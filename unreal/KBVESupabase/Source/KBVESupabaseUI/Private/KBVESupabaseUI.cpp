#include "KBVESupabaseUI.h"

#include "KBVESupabaseChat.h"
#include "KBVESupabaseSubsystem.h"
#include "KBVESupabaseTypes.h"
#include "Modules/ModuleManager.h"

#define LOCTEXT_NAMESPACE "KBVESupabaseUI"

namespace
{
	bool ParseOAuthProvider(FName Name, EKBVESupabaseOAuthProvider& Out)
	{
		static const TMap<FName, EKBVESupabaseOAuthProvider> Providers = {
			{ TEXT("google"),  EKBVESupabaseOAuthProvider::Google },
			{ TEXT("github"),  EKBVESupabaseOAuthProvider::GitHub },
			{ TEXT("discord"), EKBVESupabaseOAuthProvider::Discord },
			{ TEXT("twitch"),  EKBVESupabaseOAuthProvider::Twitch },
			{ TEXT("apple"),   EKBVESupabaseOAuthProvider::Apple },
			{ TEXT("azure"),   EKBVESupabaseOAuthProvider::Azure },
		};
		const EKBVESupabaseOAuthProvider* Found = Providers.Find(Name);
		if (Found) Out = *Found;
		return Found != nullptr;
	}

	class FSupabaseAuthProvider final : public IKBVEAuthProvider, public TSharedFromThis<FSupabaseAuthProvider>
	{
	public:
		void Bind(UKBVESupabaseSubsystem* InSubsystem)
		{
			Subsystem = InSubsystem;
			if (!InSubsystem) return;
			InSubsystem->OnSignedInNative.AddSP(this, &FSupabaseAuthProvider::HandleSignedIn);
			InSubsystem->OnAuthErrorNative.AddSP(this, &FSupabaseAuthProvider::HandleError);
			InSubsystem->OnSignUpUnconfirmedNative.AddSP(this, &FSupabaseAuthProvider::HandleSignUpUnconfirmed);
		}

		virtual void SignInWithPassword(const FString& Email, const FString& Password) override
		{
			if (UKBVESupabaseSubsystem* Sub = GetOrFail()) Sub->SignInWithPassword(Email, Password);
		}

		virtual void SignUpWithPassword(const FString& Email, const FString& Password) override
		{
			if (UKBVESupabaseSubsystem* Sub = GetOrFail()) Sub->SignUpWithPassword(Email, Password);
		}

		virtual void SignInAsGuest() override
		{
			if (UKBVESupabaseSubsystem* Sub = GetOrFail()) Sub->SignInAnonymously();
		}

		virtual void StartOAuthSignIn(FName Provider) override
		{
			UKBVESupabaseSubsystem* Sub = GetOrFail();
			if (!Sub) return;
			EKBVESupabaseOAuthProvider Known;
			if (!ParseOAuthProvider(Provider, Known))
			{
				OnError.Broadcast(FText::Format(LOCTEXT("UnknownProvider", "Unknown sign-in provider {0}"), FText::FromName(Provider)));
				return;
			}
			Sub->StartOAuthSignIn(Known, FString());
		}

		virtual void CancelOAuthSignIn() override
		{
			if (UKBVESupabaseSubsystem* Sub = Subsystem.Get()) Sub->CancelOAuthSignIn();
		}

		virtual void SignOut() override
		{
			if (UKBVESupabaseSubsystem* Sub = Subsystem.Get()) Sub->SignOut(/*bAlsoRevokeServerSide=*/true);
		}

	private:
		UKBVESupabaseSubsystem* GetOrFail()
		{
			UKBVESupabaseSubsystem* Sub = Subsystem.Get();
			if (!Sub) OnError.Broadcast(LOCTEXT("Gone", "Sign-in is not available"));
			return Sub;
		}

		void HandleSignedIn(const FKBVESupabaseSession& /*Session*/) { OnSignedIn.Broadcast(); }
		void HandleError(const FKBVESupabaseError& Error) { OnError.Broadcast(FText::FromString(Error.Message)); }
		void HandleSignUpUnconfirmed() { OnSignUpUnconfirmed.Broadcast(); }

		TWeakObjectPtr<UKBVESupabaseSubsystem> Subsystem;
	};

	class FSupabaseChatClient final : public IKBVEChatClient
	{
	public:
		explicit FSupabaseChatClient(UKBVESupabaseSubsystem* InSubsystem) : Subsystem(InSubsystem) {}

		virtual void Connect() override
		{
			if (UKBVESupabaseChat* Chat = GetChat()) Chat->Connect();
		}

		virtual void Disconnect() override
		{
			if (UKBVESupabaseChat* Chat = GetChat()) Chat->Disconnect();
		}

		virtual bool JoinChannel(const FString& Channel) override
		{
			UKBVESupabaseChat* Chat = GetChat();
			return Chat && Chat->JoinChannel(Channel);
		}

		virtual bool PartChannel(const FString& Channel, const FString& Reason) override
		{
			UKBVESupabaseChat* Chat = GetChat();
			return Chat && Chat->PartChannel(Channel, Reason);
		}

		virtual bool SendPrivMsg(const FString& Target, const FString& Body) override
		{
			UKBVESupabaseChat* Chat = GetChat();
			return Chat && Chat->SendPrivMsg(Target, Body);
		}

		virtual bool SendRawLine(const FString& Line) override
		{
			UKBVESupabaseChat* Chat = GetChat();
			return Chat && Chat->SendRawLine(Line);
		}

		virtual FString GetDisplayName() const override
		{
			const UKBVESupabaseSubsystem* Sub = Subsystem.Get();
			if (!Sub) return FString();
			const FKBVESupabaseUser& User = Sub->GetUser();
			return User.KbveUsername.IsEmpty() ? User.Email : User.KbveUsername;
		}

	private:
		UKBVESupabaseChat* GetChat() const
		{
			const UKBVESupabaseSubsystem* Sub = Subsystem.Get();
			return Sub ? Sub->GetChat() : nullptr;
		}

		TWeakObjectPtr<UKBVESupabaseSubsystem> Subsystem;
	};
}

TSharedRef<IKBVEAuthProvider> KBVESupabaseUI::MakeAuthProvider(UKBVESupabaseSubsystem* Subsystem)
{
	TSharedRef<FSupabaseAuthProvider> Provider = MakeShared<FSupabaseAuthProvider>();
	Provider->Bind(Subsystem);
	return Provider;
}

TSharedRef<IKBVEChatClient> KBVESupabaseUI::MakeChatClient(UKBVESupabaseSubsystem* Subsystem)
{
	return MakeShared<FSupabaseChatClient>(Subsystem);
}

#undef LOCTEXT_NAMESPACE

IMPLEMENT_MODULE(FDefaultModuleImpl, KBVESupabaseUI)
