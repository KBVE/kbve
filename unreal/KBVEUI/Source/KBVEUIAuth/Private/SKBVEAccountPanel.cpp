#include "SKBVEAccountPanel.h"

#include "IKBVEAuthProvider.h"
#include "KBVEAvatarHeader.h"

#include "HttpModule.h"
#include "ImageUtils.h"
#include "Interfaces/IHttpRequest.h"
#include "Interfaces/IHttpResponse.h"
#include "Widgets/SBoxPanel.h"
#include "Widgets/Images/SImage.h"
#include "Widgets/Layout/SBorder.h"
#include "Widgets/Layout/SBox.h"
#include "Widgets/Input/SButton.h"
#include "Widgets/Text/STextBlock.h"
#include "Styling/CoreStyle.h"
#include "KBVEUITheme.h"

#define LOCTEXT_NAMESPACE "SKBVEAccountPanel"

void SKBVEAccountPanel::Construct(const FArguments& InArgs)
{
	SetCanTick(false);
	Provider = InArgs._Provider;

	const FSlateFontInfo NickFont   = FCoreStyle::GetDefaultFontStyle("Bold", 13);
	const FSlateFontInfo ButtonFont = FCoreStyle::GetDefaultFontStyle("Regular", 10);

	AvatarBrush.DrawAs = ESlateBrushDrawType::Image;
	AvatarBrush.ImageSize = FVector2D(36.f, 36.f);
	AvatarBrush.TintColor = FSlateColor(KBVEUI::Theme::Color::PanelBg.CopyWithNewOpacity(1.f));

	SetVisibility(EVisibility::SelfHitTestInvisible);

	ChildSlot
	.HAlign(HAlign_Right)
	.VAlign(VAlign_Top)
	.Padding(FMargin(16.f, 16.f, 16.f, 0.f))
	[
		SNew(SBorder)
		.BorderImage(FCoreStyle::Get().GetBrush("WhiteBrush"))
		.BorderBackgroundColor(FSlateColor(KBVEUI::Theme::Color::PanelDeep.CopyWithNewOpacity(0.85f)))
		.Padding(FMargin(10.f, 6.f))
		[
			SNew(SHorizontalBox)
			+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center).Padding(0.f, 0.f, 10.f, 0.f)
			[
				SNew(SBox).WidthOverride(36.f).HeightOverride(36.f)
				[
					SAssignNew(AvatarImage, SImage).Image(&AvatarBrush)
				]
			]
			+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center).Padding(0.f, 0.f, 10.f, 0.f)
			[
				SAssignNew(UsernameText, STextBlock).Text(LOCTEXT("Unknown", "—")).Font(NickFont)
			]
			+ SHorizontalBox::Slot().AutoWidth().VAlign(VAlign_Center)
			[
				SNew(SButton)
				.HAlign(HAlign_Center).VAlign(VAlign_Center)
				.OnClicked(FOnClicked::CreateSP(this, &SKBVEAccountPanel::HandleSignOut))
				[
					SNew(STextBlock).Text(LOCTEXT("SignOut", "Sign Out")).Font(ButtonFont)
				]
			]
		]
	];
}

void SKBVEAccountPanel::SetUsername(const FString& InUsername)
{
	if (UsernameText.IsValid())
	{
		UsernameText->SetText(InUsername.IsEmpty() ? LOCTEXT("Guest", "Guest") : FText::FromString(InUsername));
	}
}

void SKBVEAccountPanel::SetEmail(const FString& /*InEmail*/)
{
}

void SKBVEAccountPanel::SetAvatarURL(const FString& InURL)
{
	if (InURL.IsEmpty() || InURL == LastAvatarURL) return;
	LastAvatarURL = InURL;

	TSharedRef<IHttpRequest, ESPMode::ThreadSafe> Req = FHttpModule::Get().CreateRequest();
	Req->SetURL(InURL);
	Req->SetVerb(TEXT("GET"));
	TWeakPtr<SKBVEAccountPanel> WeakSelf = SharedThis(this);
	Req->OnRequestProgress64().BindLambda(
		[](FHttpRequestPtr Request, uint64 /*BytesSent*/, uint64 BytesReceived)
		{
			if (Request.IsValid() && BytesReceived > KBVEUI::Avatar::MaxBytes) Request->CancelRequest();
		});
	Req->OnProcessRequestComplete().BindLambda(
		[WeakSelf, InURL](FHttpRequestPtr, FHttpResponsePtr Resp, bool bOk)
		{
			TSharedPtr<SKBVEAccountPanel> Self = WeakSelf.Pin();
			if (!Self.IsValid() || !bOk || !Resp.IsValid() || Resp->GetResponseCode() < 200 || Resp->GetResponseCode() >= 300) return;
			if (Self->LastAvatarURL != InURL) return;
			Self->HandleAvatarBytes(Resp->GetContent());
		});
	Req->ProcessRequest();
}

void SKBVEAccountPanel::HandleAvatarBytes(const TArray<uint8>& Bytes)
{
	if (!KBVEUI::Avatar::IsAllowed(Bytes.GetData(), static_cast<SIZE_T>(Bytes.Num()))) return;
	UTexture2D* NewTex = FImageUtils::ImportBufferAsTexture2D(Bytes);
	if (!NewTex) return;
	AvatarBrush.SetResourceObject(NewTex);
	AvatarTexture.Reset(NewTex);
	AvatarBrush.ImageSize = FVector2D(NewTex->GetSizeX(), NewTex->GetSizeY());
	AvatarBrush.TintColor = FSlateColor(FLinearColor::White);
	if (AvatarImage.IsValid())
	{
		AvatarImage->Invalidate(EInvalidateWidgetReason::Paint | EInvalidateWidgetReason::Layout);
	}
}

FReply SKBVEAccountPanel::HandleSignOut()
{
	if (Provider.IsValid())
	{
		Provider->SignOut();
	}
	return FReply::Handled();
}

#undef LOCTEXT_NAMESPACE
