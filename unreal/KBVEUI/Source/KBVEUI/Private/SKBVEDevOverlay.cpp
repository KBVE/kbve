#include "SKBVEDevOverlay.h"

#include "KBVEUIRenderer.h"
#include "KBVEUITheme.h"
#include "HAL/PlatformTime.h"
#include "Styling/CoreStyle.h"

namespace
{
	constexpr float SamplePeriodSeconds = 0.25f;
}

void SKBVEDevOverlay::Construct(const FArguments& InArgs)
{
	EntityCountProvider = InArgs._EntityCountProvider;
	PingProvider = InArgs._PingProvider;
	SetCanTick(false);

	LastSampleSeconds = FPlatformTime::Seconds();
	LastSampleFrame   = GFrameCounter;
	RegisterActiveTimer(SamplePeriodSeconds, FWidgetActiveTimerDelegate::CreateSP(this, &SKBVEDevOverlay::Sample));
}

EActiveTimerReturnType SKBVEDevOverlay::Sample(double InCurrentTime, float InDeltaTime)
{
	const double Now     = FPlatformTime::Seconds();
	const double Elapsed = Now - LastSampleSeconds;
	const uint64 Frames  = GFrameCounter - LastSampleFrame;
	if (Elapsed > 0.0 && Frames > 0)
	{
		AverageFPS = static_cast<float>(Frames / Elapsed);
		AverageMS  = static_cast<float>(Elapsed * 1000.0 / Frames);
		LastSampleSeconds = Now;
		LastSampleFrame   = GFrameCounter;
	}

	if (EntityCountProvider.IsBound())
	{
		EntityCount = EntityCountProvider.Execute();
	}

	if (PingProvider.IsBound())
	{
		PingMs = PingProvider.Execute();
	}

	Invalidate(EInvalidateWidgetReason::Paint);
	return EActiveTimerReturnType::Continue;
}

int32 SKBVEDevOverlay::OnPaint(
	const FPaintArgs& Args,
	const FGeometry& AllottedGeometry,
	const FSlateRect& MyCullingRect,
	FSlateWindowElementList& OutDrawElements,
	int32 LayerId,
	const FWidgetStyle& InWidgetStyle,
	bool bParentEnabled) const
{
	const FSlateFontInfo Font = FCoreStyle::GetDefaultFontStyle("Mono", 10);
	const FVector2D Size = AllottedGeometry.GetLocalSize();

	const FVector2D PanelSize(220.f, 88.f);
	const FVector2D PanelPos(Size.X - PanelSize.X - 16.f, 16.f);

	FSlateDrawElement::MakeBox(
		OutDrawElements,
		LayerId,
		AllottedGeometry.ToPaintGeometry(PanelSize, FSlateLayoutTransform(PanelPos)),
		FCoreStyle::Get().GetBrush("WhiteBrush"),
		ESlateDrawEffect::None,
		KBVEUI::Theme::Color::Shadow.CopyWithNewOpacity(0.55f));

	const FLinearColor TextColor = KBVEUI::Theme::Color::TextBright;
	const float LineH = Font.Size + 4.f;
	const FVector2D TextOrigin = PanelPos + FVector2D(10.f, 6.f);

	KBVEUI::DrawText(OutDrawElements, AllottedGeometry, LayerId + 1,
		TextOrigin + FVector2D(0.f, LineH * 0.f),
		FString::Printf(TEXT("FPS    %.1f"), AverageFPS),
		Font, TextColor);

	KBVEUI::DrawText(OutDrawElements, AllottedGeometry, LayerId + 1,
		TextOrigin + FVector2D(0.f, LineH * 1.f),
		FString::Printf(TEXT("ms     %.2f"), AverageMS),
		Font, TextColor);

	KBVEUI::DrawText(OutDrawElements, AllottedGeometry, LayerId + 1,
		TextOrigin + FVector2D(0.f, LineH * 2.f),
		FString::Printf(TEXT("entities  %d"), EntityCount),
		Font, TextColor);

	KBVEUI::DrawText(OutDrawElements, AllottedGeometry, LayerId + 1,
		TextOrigin + FVector2D(0.f, LineH * 3.f),
		FString::Printf(TEXT("ping   %d ms"), PingMs),
		Font, TextColor);

	return LayerId + 2;
}
