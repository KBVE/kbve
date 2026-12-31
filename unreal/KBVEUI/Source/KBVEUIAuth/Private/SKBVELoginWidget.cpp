#include "SKBVELoginWidget.h"

#include "IKBVEAuthProvider.h"

#include "Widgets/SBoxPanel.h"
#include "Widgets/SOverlay.h"
#include "Widgets/Layout/SBox.h"
#include "Widgets/Layout/SBorder.h"
#include "Widgets/Input/SButton.h"
#include "Widgets/Input/SEditableTextBox.h"
#include "Widgets/Text/STextBlock.h"
#include "Styling/CoreStyle.h"
#include "KBVEUITheme.h"

#define LOCTEXT_NAMESPACE "SKBVELoginWidget"

namespace
{
	const TCHAR* OAuthLabels[] = { TEXT("Discord"), TEXT("GitHub"), TEXT("Google") };
	const TCHAR* OAuthProviders[] = { TEXT("discord"), TEXT("github"), TEXT("google") };

	TSharedRef<SWidget> MakeFieldRow(const FText& Label, TSharedRef<SEditableTextBox> Box, const FSlateFontInfo& Font)
	{
		return SNew(SVerticalBox)
			+ SVerticalBox::Slot().AutoHeight().Padding(0.f, 4.f, 0.f, 2.f)
			[
				SNew(STextBlock).Text(Label).Font(Font).ColorAndOpacity(FSlateColor(FLinearColor(0.78f, 0.85f, 0.95f)))
			]
			+ SVerticalBox::Slot().AutoHeight().Padding(0.f, 0.f, 0.f, 6.f)
			[
				Box
			];
	}
}

void SKBVELoginWidget::Construct(const FArguments& InArgs)
{
	SetCanTick(false);
	Provider = InArgs._Provider;
	if (Provider.IsValid())
	{
		Provider->OnSignedIn.AddSP(this, &SKBVELoginWidget::HandleSignedIn);
		Provider->OnError.AddSP(this, &SKBVELoginWidget::HandleAuthError);
		Provider->OnSignUpUnconfirmed.AddSP(this, &SKBVELoginWidget::HandleSignUpUnconfirmed);
	}

	const FSlateFontInfo TitleFont = FCoreStyle::GetDefaultFontStyle("Bold", 22);
	const FSlateFontInfo LabelFont = FCoreStyle::GetDefaultFontStyle("Regular", 11);
	const FSlateFontInfo ButtonFont = FCoreStyle::GetDefaultFontStyle("Bold", 12);
	const FSlateFontInfo StatusFont = FCoreStyle::GetDefaultFontStyle("Regular", 10);

	EmailBox = SNew(SEditableTextBox).HintText(LOCTEXT("EmailHint", "you@example.com"));
	PasswordBox = SNew(SEditableTextBox).IsPassword(true).HintText(LOCTEXT("PasswordHint", "password"));

	TSharedRef<SHorizontalBox> OAuthRow = SNew(SHorizontalBox);
	for (int32 i = 0; i < UE_ARRAY_COUNT(OAuthLabels); ++i)
	{
		const int32 Idx = i;
		OAuthRow->AddSlot().FillWidth(1.f).Padding(4.f, 0.f)
		[
			SNew(SButton)
			.HAlign(HAlign_Center).VAlign(VAlign_Center)
			.OnClicked(FOnClicked::CreateSP(this, &SKBVELoginWidget::HandleOAuth, Idx))
			[
				SNew(STextBlock).Text(FText::FromString(OAuthLabels[Idx])).Font(ButtonFont)
			]
		];
	}

	ChildSlot
	[
		SNew(SOverlay)
		+ SOverlay::Slot().HAlign(HAlign_Center).VAlign(VAlign_Center)
		[
			SNew(SBorder)
			.BorderImage(FCoreStyle::Get().GetBrush("WhiteBrush"))
			.BorderBackgroundColor(FSlateColor(KBVEUI::Theme::Color::PanelDeep.CopyWithNewOpacity(0.96f)))
			.Padding(FMargin(24.f))
			[
				SNew(SBox).WidthOverride(420.f)
				[
					SNew(SVerticalBox)
					+ SVerticalBox::Slot().AutoHeight().HAlign(HAlign_Center).Padding(0.f, 0.f, 0.f, 12.f)
					[
						SNew(STextBlock).Text(InArgs._Title).Font(TitleFont)
					]
					+ SVerticalBox::Slot().AutoHeight()
					[
						MakeFieldRow(LOCTEXT("EmailLabel", "Email"), EmailBox.ToSharedRef(), LabelFont)
					]
					+ SVerticalBox::Slot().AutoHeight()
					[
						MakeFieldRow(LOCTEXT("PasswordLabel", "Password"), PasswordBox.ToSharedRef(), LabelFont)
					]
					+ SVerticalBox::Slot().AutoHeight().Padding(0.f, 8.f, 0.f, 4.f)
					[
						SNew(SHorizontalBox)
						+ SHorizontalBox::Slot().FillWidth(1.f).Padding(0.f, 0.f, 4.f, 0.f)
						[
							SNew(SButton)
							.HAlign(HAlign_Center).VAlign(VAlign_Center)
							.OnClicked(FOnClicked::CreateSP(this, &SKBVELoginWidget::HandleSignIn))
							[
								SNew(STextBlock).Text(LOCTEXT("SignIn", "Sign In")).Font(ButtonFont)
							]
						]
						+ SHorizontalBox::Slot().FillWidth(1.f).Padding(4.f, 0.f, 0.f, 0.f)
						[
							SNew(SButton)
							.HAlign(HAlign_Center).VAlign(VAlign_Center)
							.OnClicked(FOnClicked::CreateSP(this, &SKBVELoginWidget::HandleSignUp))
							[
								SNew(STextBlock).Text(LOCTEXT("SignUp", "Sign Up")).Font(ButtonFont)
							]
						]
					]
					+ SVerticalBox::Slot().AutoHeight().Padding(0.f, 12.f, 0.f, 4.f)
					[
						SNew(STextBlock)
						.Text(LOCTEXT("OAuth", "or continue with"))
						.Font(LabelFont)
						.ColorAndOpacity(FSlateColor(KBVEUI::Theme::Color::TextDisabled))
						.Justification(ETextJustify::Center)
					]
					+ SVerticalBox::Slot().AutoHeight().Padding(0.f, 0.f, 0.f, 8.f)
					[
						OAuthRow
					]
					+ SVerticalBox::Slot().AutoHeight().HAlign(HAlign_Center).Padding(0.f, 0.f, 0.f, 4.f)
					[
						SNew(SButton)
						.HAlign(HAlign_Center).VAlign(VAlign_Center)
						.OnClicked(FOnClicked::CreateSP(this, &SKBVELoginWidget::HandleAnonymous))
						[
							SNew(STextBlock).Text(LOCTEXT("Anon", "Play as Guest")).Font(LabelFont)
						]
					]
					+ SVerticalBox::Slot().AutoHeight().HAlign(HAlign_Center).Padding(0.f, 6.f, 0.f, 0.f)
					[
						SAssignNew(StatusText, STextBlock)
						.Text(FText::GetEmpty())
						.Font(StatusFont)
						.ColorAndOpacity(FSlateColor(KBVEUI::Theme::Color::TextPrimary))
					]
				]
			]
		]
	];
}

void SKBVELoginWidget::SetStatusText(const FText& InText, const FLinearColor& InColor)
{
	if (StatusText.IsValid())
	{
		StatusText->SetText(InText);
		StatusText->SetColorAndOpacity(FSlateColor(InColor));
	}
}

void SKBVELoginWidget::SetBusy(bool bInBusy)
{
	bBusy = bInBusy;
	SetEnabled(!bInBusy);
}

bool SKBVELoginWidget::TakeCredentials(FString& OutEmail, FString& OutPassword)
{
	OutEmail = EmailBox->GetText().ToString();
	OutPassword = PasswordBox->GetText().ToString();
	if (OutEmail.IsEmpty() || OutPassword.IsEmpty())
	{
		SetStatusText(LOCTEXT("MissingFields", "Email and password required"), KBVEUI::Theme::Color::Warning);
		return false;
	}
	PasswordBox->SetText(FText::GetEmpty());
	return true;
}

void SKBVELoginWidget::BeginRequest(const FText& Status)
{
	SetStatusText(Status, KBVEUI::Theme::Color::TextPrimary);
	bAwaitingResult = true;
	SetBusy(true);
}

void SKBVELoginWidget::EndRequest(const FText& Status, const FLinearColor& Color)
{
	bAwaitingResult = false;
	SetBusy(false);
	SetStatusText(Status, Color);
}

void SKBVELoginWidget::HandleSignedIn()
{
	PasswordBox->SetText(FText::GetEmpty());
	EndRequest(FText::GetEmpty(), KBVEUI::Theme::Color::TextPrimary);
}

void SKBVELoginWidget::HandleAuthError(const FText& Message)
{
	// A provider also reports failures the user did not start, such as a refresh.
	if (!bAwaitingResult) return;
	EndRequest(Message, KBVEUI::Theme::Color::Danger);
}

void SKBVELoginWidget::HandleSignUpUnconfirmed()
{
	if (!bAwaitingResult) return;
	EndRequest(LOCTEXT("ConfirmEmail", "Check your email to confirm the account"), KBVEUI::Theme::Color::TextPrimary);
}

FReply SKBVELoginWidget::HandleSignIn()
{
	if (bBusy || !Provider.IsValid()) return FReply::Handled();
	FString Email, Password;
	if (!TakeCredentials(Email, Password)) return FReply::Handled();
	Provider->CancelOAuthSignIn();
	BeginRequest(LOCTEXT("SigningIn", "Signing in..."));
	Provider->SignInWithPassword(Email, Password);
	return FReply::Handled();
}

FReply SKBVELoginWidget::HandleSignUp()
{
	if (bBusy || !Provider.IsValid()) return FReply::Handled();
	FString Email, Password;
	if (!TakeCredentials(Email, Password)) return FReply::Handled();
	Provider->CancelOAuthSignIn();
	BeginRequest(LOCTEXT("SigningUp", "Creating account..."));
	Provider->SignUpWithPassword(Email, Password);
	return FReply::Handled();
}

FReply SKBVELoginWidget::HandleOAuth(int32 ProviderIndex)
{
	if (bBusy || !Provider.IsValid()) return FReply::Handled();
	if (ProviderIndex < 0 || ProviderIndex >= static_cast<int32>(UE_ARRAY_COUNT(OAuthProviders)))
	{
		return FReply::Handled();
	}
	// Not busy: a closed browser tab never reports back, so the form stays usable.
	SetStatusText(LOCTEXT("OpeningBrowser", "Finish signing in in your browser"), KBVEUI::Theme::Color::TextPrimary);
	bAwaitingResult = true;
	Provider->StartOAuthSignIn(OAuthProviders[ProviderIndex]);
	return FReply::Handled();
}

FReply SKBVELoginWidget::HandleAnonymous()
{
	if (bBusy || !Provider.IsValid()) return FReply::Handled();
	Provider->CancelOAuthSignIn();
	BeginRequest(LOCTEXT("Anonymous", "Creating guest session..."));
	Provider->SignInAsGuest();
	return FReply::Handled();
}

#undef LOCTEXT_NAMESPACE
