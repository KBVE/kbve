#pragma once

#include "CoreMinimal.h"
#include "Widgets/SCompoundWidget.h"
#include "Widgets/DeclarativeSyntaxSupport.h"
#include "Input/Reply.h"
#include "Widgets/Input/SEditableTextBox.h"
#include "Widgets/Text/STextBlock.h"

class IKBVEAuthProvider;
class SEditableTextBox;
class STextBlock;

class KBVEUIAUTH_API SKBVELoginWidget : public SCompoundWidget
{
public:
	SLATE_BEGIN_ARGS(SKBVELoginWidget)
		: _Title(NSLOCTEXT("SKBVELoginWidget", "DefaultTitle", "Sign In"))
	{}
		SLATE_ARGUMENT(TSharedPtr<IKBVEAuthProvider>, Provider)
		SLATE_ARGUMENT(FText, Title)
	SLATE_END_ARGS()

	void Construct(const FArguments& InArgs);

	void SetStatusText(const FText& InText, const FLinearColor& InColor);
	void SetBusy(bool bBusy);

private:
	bool TakeCredentials(FString& OutEmail, FString& OutPassword);
	void BeginRequest(const FText& Status);
	void EndRequest(const FText& Status, const FLinearColor& Color);

	void HandleSignedIn();
	void HandleAuthError(const FText& Message);
	void HandleSignUpUnconfirmed();

	FReply HandleSignIn();
	FReply HandleSignUp();
	FReply HandleOAuth(int32 ProviderIndex);
	FReply HandleAnonymous();

	TSharedPtr<IKBVEAuthProvider> Provider;
	TSharedPtr<SEditableTextBox> EmailBox;
	TSharedPtr<SEditableTextBox> PasswordBox;
	TSharedPtr<STextBlock>       StatusText;
	bool bBusy = false;
	bool bAwaitingResult = false;
};
